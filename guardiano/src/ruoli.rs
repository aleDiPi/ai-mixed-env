//! Modello di Claude scelto dall'utente per ogni ruolo del team.
use crate::config::{self, Config, ModelloClaude};
use serde_json::{Value, json};
use std::io::Read;

fn nome(m: ModelloClaude) -> Option<&'static str> {
    match m {
        ModelloClaude::Automatico => None,
        ModelloClaude::Haiku => Some("haiku"),
        ModelloClaude::Sonnet => Some("sonnet"),
        ModelloClaude::Opus => Some("opus"),
        ModelloClaude::Fable => Some("fable"),
    }
}

/// Claude Code chiama questo comando prima di avviare un agente. La risposta
/// sostituisce gli argomenti: si cambia solo il modello, e solo per il nostro team.
fn con_modello(c: &Config, chiamata: &Value) -> Option<Value> {
    let argomenti = chiamata["tool_input"].as_object()?;
    let ruolo = match argomenti.get("subagent_type")?.as_str()? {
        "team-ai:sviluppatore" => c.ruolo_sviluppatore,
        "team-ai:revisore" => c.ruolo_revisore,
        _ => return None,
    };
    let mut nuovi = argomenti.clone();
    nuovi.insert("model".into(), nome(ruolo)?.into());
    Some(json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "updatedInput": nuovi}}))
}

pub fn applica() {
    let mut t = String::new();
    let _ = std::io::stdin().read_to_string(&mut t);
    if let (Ok(c), Ok(v)) = (config::leggi(), serde_json::from_str(&t))
        && let Some(r) = con_modello(&c, &v)
    {
        println!("{r}");
    }
}

/// Riga per il Regista: il suo modello lo può cambiare solo l'utente.
pub fn riepilogo(c: &Config) -> String {
    let scelta = |m| nome(m).unwrap_or("a tua scelta");
    let regista = nome(c.ruolo_regista).map_or(String::new(), |m| {
        format!(" L'utente vuole il Regista su {m}: se sei un altro modello, digli una volta di usare /model {m}.")
    });
    format!(
        "Modelli: sviluppatori {}, revisore {}.{regista}",
        scelta(c.ruolo_sviluppatore),
        scelta(c.ruolo_revisore)
    )
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn cambia_solo_il_modello_del_team() {
        let c = Config {
            ruolo_sviluppatore: ModelloClaude::Opus,
            ..Config::default()
        };
        let chiamata =
            |a: &str| json!({"tool_input": {"subagent_type": a, "prompt": "x", "model": "haiku"}});
        let r = con_modello(&c, &chiamata("team-ai:sviluppatore")).unwrap();
        assert_eq!(
            r["hookSpecificOutput"]["updatedInput"],
            json!({"subagent_type": "team-ai:sviluppatore", "prompt": "x", "model": "opus"})
        );
        // Automatico e agenti di altri: nessun intervento.
        assert!(con_modello(&c, &chiamata("team-ai:revisore")).is_none());
        assert!(con_modello(&c, &chiamata("Explore")).is_none());
        assert!(con_modello(&c, &json!({})).is_none());
    }
}
