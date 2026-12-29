//! Uso del PC: un livello decide insieme contesto, permanenza in memoria e quanto delegare.
//! I valori scritti dall'utente restano nella configurazione e valgono con Personalizzato.
use crate::config::Config;
use crate::{engine, tuning};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Usage {
    /// Sceglie uno dei tre livelli prima di ogni compito.
    Auto,
    #[serde(rename = "leggero")]
    Light,
    #[serde(rename = "bilanciato")]
    Balanced,
    #[serde(rename = "massimo")]
    Maximum,
    #[serde(rename = "personalizzato")]
    Custom,
}

impl Usage {
    pub fn name(self) -> &'static str {
        match self {
            Usage::Auto => "automatico",
            Usage::Light => "leggero",
            Usage::Balanced => "bilanciato",
            Usage::Maximum => "massimo",
            Usage::Custom => "personalizzato",
        }
    }
}

/// Oltre, la lettura della richiesta dura minuti e la memoria video non basta.
const FULL_CONTEXT: u32 = 32_768;
const LIGHT_CONTEXT: u32 = 8192;

/// La configurazione con cui eseguire un compito con questo modello.
/// Un server avviato da altri ha già il suo contesto: lì il livello non cambia i limiti.
pub fn apply(c: &Config, usage_level: Usage, model: &str) -> Config {
    if !engine::managed(c) {
        return c.clone();
    }
    settings(c, usage_level, tuning::trial_result(model).map(|r| r.max_context))
}

/// Senza una prova del modello non si supera il contesto scelto dall'utente.
fn settings(c: &Config, usage_level: Usage, tried: Option<u32>) -> Config {
    let (context, turn_off_after_min) = match usage_level {
        Usage::Custom => return c.clone(),
        Usage::Light => (LIGHT_CONTEXT, 2),
        Usage::Balanced | Usage::Auto => (FULL_CONTEXT, 10),
        Usage::Maximum => (FULL_CONTEXT, 30),
    };
    let context = context.min(tried.unwrap_or(c.context));
    Config { context, max_token: reply(context), turn_off_after_min, ..c.clone() }
}

/// Un ottavo del contesto, almeno 2000 token se ci stanno.
pub fn reply(context: u32) -> u32 {
    (context / 8).max(2000).min(context / 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_values() {
        let c = Config { context: 16384, max_token: 1234, turn_off_after_min: 7, ..Config::default() };
        let v = |usage_level, tried| {
            let v = settings(&c, usage_level, tried);
            v.verify().unwrap();
            (v.context, v.max_token, v.turn_off_after_min)
        };
        assert_eq!(v(Usage::Custom, Some(32768)), (16384, 1234, 7));
        assert_eq!(v(Usage::Light, Some(32768)), (8192, 2000, 2));
        assert_eq!(v(Usage::Balanced, Some(32768)), (32768, 4096, 10));
        assert_eq!(v(Usage::Maximum, Some(32768)), (32768, 4096, 30));
        // Mai oltre il contesto provato o, senza prova, oltre quello scelto dall'utente.
        assert_eq!(v(Usage::Maximum, Some(4096)), (4096, 1024, 30));
        assert_eq!(v(Usage::Balanced, None), (16384, 2048, 10));
    }
}
