//! Aggiornamenti del plugin. Li scarica Claude Code: il Guardiano gli chiede solo di controllare,
//! con lo stesso comando che userebbe l'utente, e non si collega a internet.
//! Lo fa da solo se in Claude Code sono accesi gli aggiornamenti automatici di questo marketplace.
use crate::{config, limits, version};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const EVERY_SECONDS: u64 = 6 * 3600;
/// Dopo un errore, per esempio senza rete, si riprova prima.
const AFTER_ERROR: u64 = 30 * 60;
static IN_PROGRESS: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Check {
    /// Ultima richiesta, in secondi Unix, e perché non è riuscita.
    #[serde(rename = "chiesto")]
    asked_at: u64,
    #[serde(rename = "errore")]
    error: Option<String>,
}

fn file() -> std::path::PathBuf {
    config::folder().join("aggiornamenti.json")
}

fn read_current() -> Check {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_current(c: &Check) {
    if let Ok(t) = serde_json::to_string(c) {
        let _ = config::write_whole(&file(), &t);
    }
}

pub fn state() -> Value {
    let c = read_current();
    json!({
        "possibili": version::plugin_name().is_some(), "automatici": version::automatic_updates(),
        "in_corso": IN_PROGRESS.load(Ordering::Relaxed), "chiesto": c.asked_at, "errore": c.error,
    })
}

/// L'esito del comando `claude plugin update --json`.
fn outcome(text: &str) -> Result<(), String> {
    let v = text.lines().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).rfind(|v| v["outcome"].is_string());
    match v {
        Some(v) if v["outcome"] == "ok" => Ok(()),
        Some(v) => Err(format!("Aggiornamento non riuscito: {}", v["message"].as_str().unwrap_or("motivo non indicato"))),
        None => Err("Claude Code non ha detto se l'aggiornamento è riuscito".into()),
    }
}

fn check_now() {
    let Some(name) = version::plugin_name() else { return };
    if IN_PROGRESS.swap(true, Ordering::Relaxed) {
        return;
    }
    // Prima di chiedere: così gli altri programmi aperti non ripetono la richiesta.
    let time_now = limits::unix_now();
    write_current(&Check { asked_at: time_now, error: None });
    let r = limits::execute_claude(&["plugin", "update", "--json", &name], 300).and_then(|t| outcome(&t));
    write_current(&Check { asked_at: time_now, error: r.err() });
    IN_PROGRESS.store(false, Ordering::Relaxed);
}

/// Dalla plancia, quando lo chiede l'utente.
pub fn run() -> Result<(), String> {
    version::plugin_name().ok_or("Questo programma non è installato come plugin: Claude Code non può aggiornarlo.")?;
    std::thread::spawn(check_now);
    Ok(())
}

/// Finché il programma è aperto. Più programmi guardano la stessa data e chiede uno solo.
pub fn follow() {
    loop {
        let c = read_current();
        let waiting = if c.error.is_some() { AFTER_ERROR } else { EVERY_SECONDS };
        if version::automatic_updates() && c.asked_at + waiting <= limits::unix_now() {
            check_now();
        }
        std::thread::sleep(Duration::from_secs(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_outcome() {
        assert_eq!(outcome("{\"outcome\":\"ok\",\"updateOutcome\":\"up_to_date\"}\n"), Ok(()));
        assert!(outcome("avviso\n{\"outcome\":\"failed\",\"message\":\"rete assente\"}").unwrap_err().contains("rete assente"));
        assert!(outcome("Not logged in").is_err());
        assert!(outcome("").is_err());
    }
}
