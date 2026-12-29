//! Le istruzioni date ai modelli quando si usa la plancia, modificabili dall'utente.
//! Valgono per una sola versione del Guardiano: con quella dopo tornano le predefinite.
use crate::{config, diretto, storia, versione};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MASSIMO: usize = 8000;

#[derive(Clone, Copy)]
pub enum Quale {
    Storia,
    Traduzione,
}

/// Nome, testo predefinito e regole che restano sempre in fondo.
const TUTTE: [(Quale, &str, &str, &str); 2] =
    [(Quale::Storia, "storia", storia::RUOLO, storia::REGOLE), (Quale::Traduzione, "traduzione", diretto::TRADUTTORE, "")];

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Salvate {
    versione: String,
    testi: BTreeMap<String, String>,
}

fn file() -> std::path::PathBuf {
    config::cartella().join("istruzioni.json")
}

fn valide(testo: &str) -> BTreeMap<String, String> {
    let s: Salvate = serde_json::from_str(testo).unwrap_or_default();
    if s.versione == versione::QUESTA { s.testi } else { BTreeMap::new() }
}

fn leggi() -> BTreeMap<String, String> {
    valide(&std::fs::read_to_string(file()).unwrap_or_default())
}

/// Le istruzioni da mandare al modello, regole comprese.
pub fn per(quale: Quale) -> String {
    let (_, nome, predefinite, regole) = TUTTE[quale as usize];
    let testo = leggi().remove(nome).unwrap_or_else(|| predefinite.into());
    format!("{testo}\n\n{regole}").trim_end().into()
}

pub fn elenco() -> Value {
    let mie = leggi();
    let una = |(_, nome, predefinite, regole): (Quale, &str, &str, &str)| {
        (nome.to_string(), json!({"testo": mie.get(nome).map_or(predefinite, |t| t), "predefinite": predefinite, "regole": regole}))
    };
    Value::Object(TUTTE.into_iter().map(una).collect())
}

/// Un testo vuoto o uguale al predefinito toglie la modifica.
pub fn salva(v: Value) -> Result<Value, String> {
    #[derive(Deserialize)]
    struct Modifica {
        nome: String,
        testo: String,
    }
    let a: Modifica = serde_json::from_value(v).map_err(|e| format!("Dati non validi: {e}"))?;
    let (_, nome, predefinite, _) = TUTTE.into_iter().find(|t| t.1 == a.nome).ok_or("Istruzioni sconosciute.")?;
    let testo = a.testo.trim();
    if testo.len() > MASSIMO {
        return Err(format!("Istruzioni troppo lunghe: al massimo {MASSIMO} caratteri."));
    }
    let mut testi = leggi();
    if testo.is_empty() || testo == predefinite {
        testi.remove(nome);
    } else {
        testi.insert(nome.into(), testo.into());
    }
    let s = serde_json::to_string(&Salvate { versione: versione::QUESTA.into(), testi }).map_err(|e| e.to_string())?;
    config::scrivi_intero(&file(), &s).map_err(|e| format!("Non riesco a salvare le istruzioni: {e}"))?;
    Ok(elenco())
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn valgono_solo_per_questa_versione() {
        let con = |v: &str| valide(&json!({"versione": v, "testi": {"storia": "mie"}}).to_string());
        assert_eq!(con(versione::QUESTA)["storia"], "mie");
        assert!(con("0.0.1").is_empty() && valide("").is_empty() && valide("rotto").is_empty());
    }

    #[test]
    fn ogni_nome_al_suo_posto() {
        for (i, t) in TUTTE.into_iter().enumerate() {
            assert_eq!(t.0 as usize, i);
        }
    }
}
