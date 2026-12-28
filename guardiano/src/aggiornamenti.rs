//! Aggiornamenti del plugin. Li scarica Claude Code: il Guardiano gli chiede solo di controllare,
//! con lo stesso comando che userebbe l'utente, e non si collega a internet.
//! Lo fa da solo se in Claude Code sono accesi gli aggiornamenti automatici di questo marketplace.
use crate::{config, limiti, versione};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const OGNI_SECONDI: u64 = 6 * 3600;
/// Dopo un errore, per esempio senza rete, si riprova prima.
const DOPO_UN_ERRORE: u64 = 30 * 60;
static IN_CORSO: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Controllo {
    /// Ultima richiesta, in secondi Unix, e perché non è riuscita.
    chiesto: u64,
    errore: Option<String>,
}

fn file() -> std::path::PathBuf {
    config::cartella().join("aggiornamenti.json")
}

fn leggi() -> Controllo {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn scrivi(c: &Controllo) {
    if let Ok(t) = serde_json::to_string(c) {
        let _ = config::scrivi_intero(&file(), &t);
    }
}

pub fn stato() -> Value {
    let c = leggi();
    json!({
        "possibili": versione::nome_del_plugin().is_some(), "automatici": versione::automatici(),
        "in_corso": IN_CORSO.load(Ordering::Relaxed), "chiesto": c.chiesto, "errore": c.errore,
    })
}

/// L'esito del comando `claude plugin update --json`.
fn esito(testo: &str) -> Result<(), String> {
    let v = testo.lines().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).rfind(|v| v["outcome"].is_string());
    match v {
        Some(v) if v["outcome"] == "ok" => Ok(()),
        Some(v) => Err(format!("Aggiornamento non riuscito: {}", v["message"].as_str().unwrap_or("motivo non indicato"))),
        None => Err("Claude Code non ha detto se l'aggiornamento è riuscito".into()),
    }
}

fn controlla() {
    let Some(nome) = versione::nome_del_plugin() else { return };
    if IN_CORSO.swap(true, Ordering::Relaxed) {
        return;
    }
    // Prima di chiedere: così gli altri programmi aperti non ripetono la richiesta.
    let ora = limiti::adesso();
    scrivi(&Controllo { chiesto: ora, errore: None });
    let r = limiti::esegui_claude(&["plugin", "update", "--json", &nome], 300).and_then(|t| esito(&t));
    scrivi(&Controllo { chiesto: ora, errore: r.err() });
    IN_CORSO.store(false, Ordering::Relaxed);
}

/// Dalla plancia, quando lo chiede l'utente.
pub fn avvia() -> Result<(), String> {
    versione::nome_del_plugin().ok_or("Questo programma non è installato come plugin: Claude Code non può aggiornarlo.")?;
    std::thread::spawn(controlla);
    Ok(())
}

/// Finché il programma è aperto. Più programmi guardano la stessa data e chiede uno solo.
pub fn segui() {
    loop {
        let c = leggi();
        let attesa = if c.errore.is_some() { DOPO_UN_ERRORE } else { OGNI_SECONDI };
        if versione::automatici() && c.chiesto + attesa <= limiti::adesso() {
            controlla();
        }
        std::thread::sleep(Duration::from_secs(60));
    }
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn legge_l_esito() {
        assert_eq!(esito("{\"outcome\":\"ok\",\"updateOutcome\":\"up_to_date\"}\n"), Ok(()));
        assert!(esito("avviso\n{\"outcome\":\"failed\",\"message\":\"rete assente\"}").unwrap_err().contains("rete assente"));
        assert!(esito("Not logged in").is_err());
        assert!(esito("").is_err());
    }
}
