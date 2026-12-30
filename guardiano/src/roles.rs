//! Modello di Claude scelto dall'utente per ogni ruolo del team.
use crate::config::{self, ClaudeModel, Config, Preference};
use crate::decision::{self, Level};
use crate::{engine, hardware, limits, model, queue};
use serde_json::{Value, json};
use std::io::Read;

fn name(m: ClaudeModel) -> Option<&'static str> {
    match m {
        ClaudeModel::Automatic => None,
        ClaudeModel::Haiku => Some("haiku"),
        ClaudeModel::Sonnet => Some("sonnet"),
        ClaudeModel::Opus => Some("opus"),
        ClaudeModel::Fable => Some("fable"),
    }
}

/// Claude Code chiama questo comando prima di avviare un agente. La risposta
/// sostituisce gli argomenti: si cambia solo il modello, e solo per il nostro team.
fn with_model(c: &Config, call: &Value) -> Option<Value> {
    let arguments = call["tool_input"].as_object()?;
    let role = match arguments.get("subagent_type")?.as_str()? {
        "team-ai:sviluppatore" => c.developer_role,
        "team-ai:revisore" => c.reviewer_role,
        _ => return None,
    };
    let mut new_ones = arguments.clone();
    new_ones.insert("model".into(), name(role)?.into());
    Some(json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "updatedInput": new_ones}}))
}

/// Uno sviluppatore, o un altro agente chiesto apposta su Sonnet. Il revisore resta: serve un occhio diverso.
fn does_local_work(call: &Value) -> bool {
    let a = &call["tool_input"];
    match a["subagent_type"].as_str().unwrap_or("") {
        "team-ai:sviluppatore" => true,
        "team-ai:revisore" => false,
        _ => a["model"].as_str().is_some_and(|m| m.to_lowercase().contains("sonnet")),
    }
}

/// Il modello locale potrebbe cominciare subito un compito? Con quello leggero no: regge solo
/// lavori semplici, e di solito c'è un gioco aperto.
fn local_is_free(c: &Config) -> bool {
    if !matches!(model::take_turn(), Ok(Some(_))) || queue::has_work() || engine::no_generator().is_err() {
        return false;
    }
    let is_on = model::ready(c).is_ok();
    if !is_on && !engine::managed(c) {
        return false;
    }
    let mut l = hardware::read_average();
    engine::complete(&mut l, is_on);
    let d = decision::decide(c, &l, &limits::read_current(), false);
    d.allows_local() && engine::next_level(c, &d).0 == Level::Standard
}

fn refusal() -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "L'utente ha scelto Preferisci locale e il modello locale è libero: niente agenti Sonnet. Affida il lavoro al modello locale con metti_in_coda o genera_su_file, dividendolo in parti di un solo file con l'interfaccia già scritta. Ciò che non si può dividere fallo tu. Gli sviluppatori tornano disponibili per le parti indipendenti mentre il modello locale lavora."}})
}

pub fn apply() {
    let mut t = String::new();
    let _ = std::io::stdin().read_to_string(&mut t);
    let (Ok(c), Ok(v)) = (config::read_current(), serde_json::from_str(&t)) else { return };
    let refused = c.preference == Preference::Local && does_local_work(&v) && local_is_free(&c);
    if let Some(r) = if refused { Some(refusal()) } else { with_model(&c, &v) } {
        println!("{r}");
    }
}

/// Riga per il Regista: il suo modello lo può cambiare solo l'utente.
pub fn recap(c: &Config) -> String {
    let choice = |m| name(m).unwrap_or("a tua scelta");
    let director = name(c.director_role).map_or(String::new(), |m| {
        format!(" L'utente vuole il Regista su {m}: se sei un altro modello, digli una volta di usare /model {m}.")
    });
    format!(
        "Modelli: sviluppatori {}, revisore {}.{director}",
        choice(c.developer_role),
        choice(c.reviewer_role)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_model_replaces_only_sonnet() {
        let call = |a: &str, m: &str| does_local_work(&json!({"tool_input": {"subagent_type": a, "model": m}}));
        assert!(call("team-ai:sviluppatore", "haiku") && call("general-purpose", "sonnet") && call("", "claude-sonnet-x"));
        assert!(!call("team-ai:revisore", "sonnet") && !call("Explore", "haiku") && !does_local_work(&json!({})));
    }

    #[test]
    fn changes_only_the_team_model() {
        let c = Config {
            developer_role: ClaudeModel::Opus,
            ..Config::default()
        };
        let call =
            |a: &str| json!({"tool_input": {"subagent_type": a, "prompt": "x", "model": "haiku"}});
        let r = with_model(&c, &call("team-ai:sviluppatore")).unwrap();
        assert_eq!(
            r["hookSpecificOutput"]["updatedInput"],
            json!({"subagent_type": "team-ai:sviluppatore", "prompt": "x", "model": "opus"})
        );
        // Automatico e agenti di altri: nessun intervento.
        assert!(with_model(&c, &call("team-ai:revisore")).is_none());
        assert!(with_model(&c, &call("Explore")).is_none());
        assert!(with_model(&c, &json!({})).is_none());
    }
}
