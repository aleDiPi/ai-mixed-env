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
    let f = file();
    if fs::metadata(&f).is_ok_and(|m| m.len() > MASSIMO) {
        let _ = fs::rename(&f, f.with_extension("vecchio.jsonl"));
    }
    let riga = json!({"ora": limiti::adesso(), "strumento": strumento, "esito": esito, "token": token, "secondi": (secondi * 10.0).round() / 10.0, "token_s": token_s});
    if let Ok(mut f) = fs::File::options().create(true).append(true).open(f) {
        let _ = writeln!(f, "{riga}");
    }
}

pub fn ultimi(n: usize) -> Vec<Value> {
    let t = fs::read_to_string(file()).unwrap_or_default();
    t.lines().rev().take(n).filter_map(|l| serde_json::from_str(l).ok()).collect()
}
