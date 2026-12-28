//! Consumo del piano Claude. Arriva dalla barra di stato di Claude Code
//! (campo rate_limits) oppure dalla plancia, scritto a mano dall'utente.
use crate::config;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finestra {
    pub percento: f64,
    /// Secondi Unix in cui il conteggio riparte.
    pub azzeramento: u64,
    pub letto: u64,
    pub fonte: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Limiti {
    pub cinque_ore: Option<Finestra>,
    pub settimana: Option<Finestra>,
}

pub fn adesso() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Limiti {
    /// Dopo l'azzeramento il vecchio valore non vale più.
    pub fn validi(mut self, ora: u64) -> Self {
        for f in [&mut self.cinque_ore, &mut self.settimana] {
            if f.as_ref().is_some_and(|f| f.azzeramento <= ora) {
                *f = None;
            }
        }
        self
    }

    /// Aggiorna solo le finestre presenti: ognuna può mancare.
    pub fn da_barra(&mut self, dati: &Value, ora: u64) -> bool {
        let mut cambiato = false;
        for (nome, dove) in [("five_hour", &mut self.cinque_ore), ("seven_day", &mut self.settimana)] {
            let f = &dati["rate_limits"][nome];
            if let (Some(percento), Some(azzeramento)) = (f["used_percentage"].as_f64(), f["resets_at"].as_u64()) {
                *dove = Some(Finestra { percento, azzeramento, letto: ora, fonte: "Claude Code".into() });
                cambiato = true;
            }
        }
        cambiato
    }
}

fn file() -> std::path::PathBuf {
    config::cartella().join("limiti.json")
}

pub fn leggi() -> Limiti {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str::<Limiti>(&t).ok())
        .unwrap_or_default()
        .validi(adesso())
}

pub fn scrivi(l: &Limiti) -> Result<(), String> {
    let t = serde_json::to_string(l).map_err(|e| e.to_string())?;
    config::scrivi_intero(&file(), &t).map_err(|e| e.to_string())
}
