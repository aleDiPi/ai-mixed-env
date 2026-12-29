//! Modello di Claude scelto dall'utente per ogni ruolo del team.
use crate::config::{self, Config, ClaudeModel};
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

pub fn apply() {
    let mut t = String::new();
    let _ = std::io::stdin().read_to_string(&mut t);
    if let (Ok(c), Ok(v)) = (config::read_current(), serde_json::from_str(&t))
        && let Some(r) = with_model(&c, &v)
    {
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
