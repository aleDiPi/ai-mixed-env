//! Le istruzioni date ai modelli quando si usa la plancia, modificabili dall'utente.
//! Valgono per una sola versione del Guardiano: con quella dopo tornano le predefinite.
use crate::{config, direct, story, version};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MAX_LENGTH: usize = 8000;

#[derive(Clone, Copy)]
pub enum Which {
    Story,
    Translation,
}

/// Nome, testo predefinito e regole che restano sempre in fondo.
const ALL_INSTRUCTIONS: [(Which, &str, &str, &str); 2] =
    [(Which::Story, "storia", story::ROLE, story::RULES), (Which::Translation, "traduzione", direct::TRANSLATOR, "")];

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    #[serde(rename = "versione")]
    version: String,
    #[serde(rename = "testi")]
    texts: BTreeMap<String, String>,
}

fn file() -> std::path::PathBuf {
    config::folder().join("istruzioni.json")
}

fn valid_ones(text: &str) -> BTreeMap<String, String> {
    let s: Saved = serde_json::from_str(text).unwrap_or_default();
    if s.version == version::CURRENT { s.texts } else { BTreeMap::new() }
}

fn read_current() -> BTreeMap<String, String> {
    valid_ones(&std::fs::read_to_string(file()).unwrap_or_default())
}

/// Le istruzioni da mandare al modello, regole comprese.
pub fn per(which: Which) -> String {
    let (_, name, defaults, rules) = ALL_INSTRUCTIONS[which as usize];
    let text = read_current().remove(name).unwrap_or_else(|| defaults.into());
    format!("{text}\n\n{rules}").trim_end().into()
}

pub fn catalog() -> Value {
    let mine = read_current();
    let one_of = |(_, name, defaults, rules): (Which, &str, &str, &str)| {
        (name.to_string(), json!({"testo": mine.get(name).map_or(defaults, |t| t), "predefinite": defaults, "regole": rules}))
    };
    Value::Object(ALL_INSTRUCTIONS.into_iter().map(one_of).collect())
}

/// Un testo vuoto o uguale al predefinito toglie la modifica.
pub fn save(v: Value) -> Result<Value, String> {
    #[derive(Deserialize)]
    struct Change {
        #[serde(rename = "nome")]
    name: String,
        #[serde(rename = "testo")]
    text: String,
    }
    let a: Change = serde_json::from_value(v).map_err(|e| format!("Dati non validi: {e}"))?;
    let (_, name, defaults, _) = ALL_INSTRUCTIONS.into_iter().find(|t| t.1 == a.name).ok_or("Istruzioni sconosciute.")?;
    let text = a.text.trim();
    if text.len() > MAX_LENGTH {
        return Err(format!("Istruzioni troppo lunghe: al massimo {MAX_LENGTH} caratteri."));
    }
    let mut texts = read_current();
    if text.is_empty() || text == defaults {
        texts.remove(name);
    } else {
        texts.insert(name.into(), text.into());
    }
    let s = serde_json::to_string(&Saved { version: version::CURRENT.into(), texts }).map_err(|e| e.to_string())?;
    config::write_whole(&file(), &s).map_err(|e| format!("Non riesco a salvare le istruzioni: {e}"))?;
    Ok(catalog())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_only_for_this_version() {
        let with_ref = |v: &str| valid_ones(&json!({"versione": v, "testi": {"storia": "mie"}}).to_string());
        assert_eq!(with_ref(version::CURRENT)["storia"], "mie");
        assert!(with_ref("0.0.1").is_empty() && valid_ones("").is_empty() && valid_ones("rotto").is_empty());
    }

    #[test]
    fn every_name_in_its_place() {
        for (i, t) in ALL_INSTRUCTIONS.into_iter().enumerate() {
            assert_eq!(t.0 as usize, i);
        }
    }
}
