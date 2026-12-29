//! Diario dei compiti: esito, durata e token. Mai il contenuto.
use crate::{config, limits};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;

const MAX_LENGTH: u64 = 1_000_000;

fn file() -> std::path::PathBuf {
    config::folder().join("registro.jsonl")
}

pub fn note_down(tool: &str, outcome: &str, token: u64, seconds: f64, tokens_per_s: Option<f64>) {
    write_current(&json!({"ora": limits::unix_now(), "strumento": tool, "esito": outcome, "token": token, "secondi": round_value(seconds), "token_s": tokens_per_s}));
}

/// Un'immagine non usa token: al loro posto resta la misura.
pub fn note_image(succeeded: bool, seconds: f64, measure: &str) {
    let outcome = if succeeded { "riuscito" } else { "fermato" };
    write_current(&json!({"ora": limits::unix_now(), "strumento": "immagine", "esito": outcome, "token": 0, "secondi": round_value(seconds), "token_s": null, "misura": measure}));
}

fn round_value(seconds: f64) -> f64 {
    (seconds * 10.0).round() / 10.0
}

fn write_current(line_text: &Value) {
    let f = file();
    if fs::metadata(&f).is_ok_and(|m| m.len() > MAX_LENGTH) {
        let _ = fs::rename(&f, f.with_extension("vecchio.jsonl"));
    }
    if let Ok(mut f) = fs::File::options().create(true).append(true).open(f) {
        let _ = writeln!(f, "{line_text}");
    }
}

pub fn last_ones(n: usize) -> Vec<Value> {
    let t = fs::read_to_string(file()).unwrap_or_default();
    t.lines().rev().take(n).filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Quanto dura di solito un'immagine di questa misura: la mediana delle ultime.
pub fn image_duration(measure: &str) -> Option<f64> {
    median(&fs::read_to_string(file()).unwrap_or_default(), measure)
}

fn median(journal: &str, measure: &str) -> Option<f64> {
    let rows = journal.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let mut v: Vec<f64> = rows
        .filter(|r| r["strumento"] == "immagine" && r["esito"] == "riuscito" && r["misura"] == measure)
        .filter_map(|r| r["secondi"].as_f64())
        .take(15)
        .collect();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied()
}

/// Quante immagini riuscite e in quanti secondi, dall'inizio di ogni periodo.
pub fn images(today: u64, week: u64) -> Value {
    let f = file();
    let t = fs::read_to_string(f.with_extension("vecchio.jsonl")).unwrap_or_default() + &fs::read_to_string(f).unwrap_or_default();
    add_all(&t, today, week)
}

fn add_all(journal: &str, today: u64, week: u64) -> Value {
    let rows: Vec<(u64, f64)> = journal
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|r| r["strumento"] == "immagine" && r["esito"] == "riuscito")
        .filter_map(|r| Some((r["ora"].as_u64()?, r["secondi"].as_f64()?)))
        .collect();
    // Senza righe la somma vale -0: aggiungere 0 toglie il segno.
    let from_pos = |started: u64| {
        let v: Vec<f64> = rows.iter().filter(|r| r.0 >= started).map(|r| r.1).collect();
        json!({"create": v.len(), "secondi": v.iter().sum::<f64>().round() + 0.0})
    };
    json!({"oggi": from_pos(today), "settimana": from_pos(week), "totale": from_pos(0), "dal": rows.iter().map(|r| r.0).min()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typical_duration() {
        let line_text = |seconds: f64, measure: &str| json!({"strumento": "immagine", "esito": "riuscito", "secondi": seconds, "misura": measure}).to_string() + "\n";
        let t = [line_text(60.0, "a"), line_text(9.0, "b"), line_text(300.0, "a"), line_text(62.0, "a")].concat();
        assert_eq!(median(&t, "a"), Some(62.0));
        assert_eq!(median(&t, "c"), None);
    }

    #[test]
    fn counts_successful_images() {
        let line_text = |time_now: u64, tool: &str, outcome: &str| json!({"ora": time_now, "strumento": tool, "esito": outcome, "secondi": 60.4}).to_string() + "\n";
        let t = [line_text(100, "immagine", "riuscito"), line_text(200, "chat", "riuscito"), line_text(300, "immagine", "fermato"), line_text(400, "immagine", "riuscito"), "rotta".into()].concat();
        let s = add_all(&t, 400, 50);
        assert_eq!(s["oggi"], json!({"create": 1, "secondi": 60.0}));
        assert_eq!(s["settimana"], json!({"create": 2, "secondi": 121.0}));
        assert_eq!(s["dal"], 100);
        assert_eq!(add_all("", 0, 0)["totale"].to_string(), r#"{"create":0,"secondi":0.0}"#);
    }
}
