//! I punteggi di un modello di immagini: quanto è veloce, quanto sa modificare, che qualità ha.
//! Stanno accanto al suo file, in `nome-del-modello.punteggi.json`, insieme alle prove da cui nascono.
//! Sono facoltativi: un file assente, rovinato o incompleto vuol dire "non so", mai un errore.
use crate::catalog::name_from_file;
use serde::Serialize;
use serde_json::Value;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 1_000_000;

/// Da 0 a 5. Nelle modifiche 0 vuol dire che non le sa fare.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Scores {
    #[serde(rename = "velocita")]
    pub speed: Option<u8>,
    #[serde(rename = "modifica")]
    pub editing: Option<u8>,
    #[serde(rename = "qualita")]
    pub quality: Option<u8>,
}

fn path(model: &str) -> PathBuf {
    Path::new(model).with_file_name(format!("{}.punteggi.json", name_from_file(model)))
}

pub fn read(model: &str) -> Option<Scores> {
    let mut text = String::new();
    File::open(path(model)).ok()?.take(MAX_BYTES).read_to_string(&mut text).ok()?;
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let score = |k: &str| v[k].as_u64().filter(|n| *n <= 5).map(|n| n as u8);
    let s = Scores { speed: score("velocita"), editing: score("modifica"), quality: score("qualita") };
    (s != Scores::default()).then_some(s)
}

/// Senza punteggio si può provare.
pub fn can_edit(model: &str) -> bool {
    read(model).and_then(|s| s.editing) != Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn missing_or_damaged_scores_are_unknown() {
        let d = std::env::temp_dir().join(format!("punteggi-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let model = d.join("a.v2-Q8.gguf").display().to_string();
        assert_eq!((read(&model), can_edit(&model)), (None, true));
        let with = |t: &str| {
            fs::write(d.join("a.v2-Q8.punteggi.json"), t).unwrap();
            (read(&model), can_edit(&model))
        };
        for bad in ["", "non json", "[]", "3", "{}", r#"{"modifica": "0"}"#, r#"{"velocita": 9, "modifica": -1}"#] {
            assert_eq!(with(bad), (None, true), "{bad}");
        }
        assert_eq!(with(r#"{"velocita": 5, "modifica": 0, "prove": [{"altro": true}]}"#), (Some(Scores { speed: Some(5), editing: Some(0), quality: None }), false));
        assert_eq!(with("\u{feff}{\"modifica\": 4}"), (Some(Scores { editing: Some(4), ..Scores::default() }), true));
        fs::remove_dir_all(d).unwrap();
    }
}
