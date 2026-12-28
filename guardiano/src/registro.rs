//! Diario dei compiti: esito, durata e token. Mai il contenuto.
use crate::{config, limiti};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;

const MASSIMO: u64 = 1_000_000;

fn file() -> std::path::PathBuf {
    config::cartella().join("registro.jsonl")
}

pub fn annota(strumento: &str, esito: &str, token: u64, secondi: f64, token_s: Option<f64>) {
    scrivi(&json!({"ora": limiti::adesso(), "strumento": strumento, "esito": esito, "token": token, "secondi": arrotonda(secondi), "token_s": token_s}));
}

/// Un'immagine non usa token: al loro posto resta la misura.
pub fn annota_immagine(riuscita: bool, secondi: f64, misura: &str) {
    let esito = if riuscita { "riuscito" } else { "fermato" };
    scrivi(&json!({"ora": limiti::adesso(), "strumento": "immagine", "esito": esito, "token": 0, "secondi": arrotonda(secondi), "token_s": null, "misura": misura}));
}

fn arrotonda(secondi: f64) -> f64 {
    (secondi * 10.0).round() / 10.0
}

fn scrivi(riga: &Value) {
    let f = file();
    if fs::metadata(&f).is_ok_and(|m| m.len() > MASSIMO) {
        let _ = fs::rename(&f, f.with_extension("vecchio.jsonl"));
    }
    if let Ok(mut f) = fs::File::options().create(true).append(true).open(f) {
        let _ = writeln!(f, "{riga}");
    }
}

pub fn ultimi(n: usize) -> Vec<Value> {
    let t = fs::read_to_string(file()).unwrap_or_default();
    t.lines().rev().take(n).filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Quanto dura di solito un'immagine di questa misura: la mediana delle ultime.
pub fn durata_immagine(misura: &str) -> Option<f64> {
    mediana(&fs::read_to_string(file()).unwrap_or_default(), misura)
}

fn mediana(diario: &str, misura: &str) -> Option<f64> {
    let righe = diario.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let mut v: Vec<f64> = righe
        .filter(|r| r["strumento"] == "immagine" && r["esito"] == "riuscito" && r["misura"] == misura)
        .filter_map(|r| r["secondi"].as_f64())
        .take(15)
        .collect();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied()
}

/// Quante immagini riuscite e in quanti secondi, dall'inizio di ogni periodo.
pub fn immagini(oggi: u64, settimana: u64) -> Value {
    let f = file();
    let t = fs::read_to_string(f.with_extension("vecchio.jsonl")).unwrap_or_default() + &fs::read_to_string(f).unwrap_or_default();
    somma(&t, oggi, settimana)
}

fn somma(diario: &str, oggi: u64, settimana: u64) -> Value {
    let righe: Vec<(u64, f64)> = diario
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|r| r["strumento"] == "immagine" && r["esito"] == "riuscito")
        .filter_map(|r| Some((r["ora"].as_u64()?, r["secondi"].as_f64()?)))
        .collect();
    // Senza righe la somma vale -0: aggiungere 0 toglie il segno.
    let da = |inizio: u64| {
        let v: Vec<f64> = righe.iter().filter(|r| r.0 >= inizio).map(|r| r.1).collect();
        json!({"create": v.len(), "secondi": v.iter().sum::<f64>().round() + 0.0})
    };
    json!({"oggi": da(oggi), "settimana": da(settimana), "totale": da(0), "dal": righe.iter().map(|r| r.0).min()})
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn durata_tipica() {
        let riga = |secondi: f64, misura: &str| json!({"strumento": "immagine", "esito": "riuscito", "secondi": secondi, "misura": misura}).to_string() + "\n";
        let t = [riga(60.0, "a"), riga(9.0, "b"), riga(300.0, "a"), riga(62.0, "a")].concat();
        assert_eq!(mediana(&t, "a"), Some(62.0));
        assert_eq!(mediana(&t, "c"), None);
    }

    #[test]
    fn conta_le_immagini_riuscite() {
        let riga = |ora: u64, strumento: &str, esito: &str| json!({"ora": ora, "strumento": strumento, "esito": esito, "secondi": 60.4}).to_string() + "\n";
        let t = [riga(100, "immagine", "riuscito"), riga(200, "chat", "riuscito"), riga(300, "immagine", "fermato"), riga(400, "immagine", "riuscito"), "rotta".into()].concat();
        let s = somma(&t, 400, 50);
        assert_eq!(s["oggi"], json!({"create": 1, "secondi": 60.0}));
        assert_eq!(s["settimana"], json!({"create": 2, "secondi": 121.0}));
        assert_eq!(s["dal"], 100);
        assert_eq!(somma("", 0, 0)["totale"].to_string(), r#"{"create":0,"secondi":0.0}"#);
    }
}
