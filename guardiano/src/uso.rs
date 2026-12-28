//! Uso del PC: un livello decide insieme contesto, permanenza in memoria e quanto delegare.
//! I valori scritti dall'utente restano nella configurazione e valgono con Personalizzato.
use crate::config::Config;
use crate::{motore, taratura};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Uso {
    /// Sceglie uno dei tre livelli prima di ogni compito.
    Auto,
    Leggero,
    Bilanciato,
    Massimo,
    Personalizzato,
}

impl Uso {
    pub fn nome(self) -> &'static str {
        match self {
            Uso::Auto => "automatico",
            Uso::Leggero => "leggero",
            Uso::Bilanciato => "bilanciato",
            Uso::Massimo => "massimo",
            Uso::Personalizzato => "personalizzato",
        }
    }
}

/// Oltre, la lettura della richiesta dura minuti e la memoria video non basta.
const CONTESTO_PIENO: u32 = 32_768;
const CONTESTO_LEGGERO: u32 = 8192;

/// La configurazione con cui eseguire un compito con questo modello.
/// Un server avviato da altri ha già il suo contesto: lì il livello non cambia i limiti.
pub fn applica(c: &Config, uso: Uso, modello: &str) -> Config {
    if !motore::gestito(c) {
        return c.clone();
    }
    valori(c, uso, taratura::risultato(modello).map(|r| r.contesto_massimo))
}

/// Senza una prova del modello non si supera il contesto scelto dall'utente.
fn valori(c: &Config, uso: Uso, provato: Option<u32>) -> Config {
    let (contesto, spegni_dopo_min) = match uso {
        Uso::Personalizzato => return c.clone(),
        Uso::Leggero => (CONTESTO_LEGGERO, 2),
        Uso::Bilanciato | Uso::Auto => (CONTESTO_PIENO, 10),
        Uso::Massimo => (CONTESTO_PIENO, 30),
    };
    let contesto = contesto.min(provato.unwrap_or(c.contesto));
    Config { contesto, max_token: risposta(contesto), spegni_dopo_min, ..c.clone() }
}

/// Un ottavo del contesto, almeno 2000 token se ci stanno.
pub fn risposta(contesto: u32) -> u32 {
    (contesto / 8).max(2000).min(contesto / 4)
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn valori_dei_livelli() {
        let c = Config { contesto: 16384, max_token: 1234, spegni_dopo_min: 7, ..Config::default() };
        let v = |uso, provato| {
            let v = valori(&c, uso, provato);
            v.verifica().unwrap();
            (v.contesto, v.max_token, v.spegni_dopo_min)
        };
        assert_eq!(v(Uso::Personalizzato, Some(32768)), (16384, 1234, 7));
        assert_eq!(v(Uso::Leggero, Some(32768)), (8192, 2000, 2));
        assert_eq!(v(Uso::Bilanciato, Some(32768)), (32768, 4096, 10));
        assert_eq!(v(Uso::Massimo, Some(32768)), (32768, 4096, 30));
        // Mai oltre il contesto provato o, senza prova, oltre quello scelto dall'utente.
        assert_eq!(v(Uso::Massimo, Some(4096)), (4096, 1024, 30));
        assert_eq!(v(Uso::Bilanciato, None), (16384, 2048, 10));
    }
}
