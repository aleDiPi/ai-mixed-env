//! Valori consigliati per questo PC. La plancia li calcola una volta, quando si avvia,
//! e di nuovo solo se una taratura aggiunge misure.
use crate::config::Config;
use crate::catalog::{Model, Category};
use crate::hardware::{self, Readings};
use crate::tuning::{self, TrialResult};
use crate::{model, engine, log_store, usage_level};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Advice {
    #[serde(rename = "valore")]
    pub setting: Value,
    /// Da dove viene il valore. Se manca, è solo il valore predefinito.
    #[serde(rename = "motivo")]
    pub reason: Option<String>,
}

pub type AdviceMap = BTreeMap<String, Advice>;

/// Il tetto di RAM di ogni modello di testo: misurato, se è già stato provato.
pub fn caps(c: &Config) -> AdviceMap {
    c.of_category(Category::Text).map(|m| (m.file.clone(), cap(tuning::trial_result(&m.file)))).collect()
}

fn cap(r: Option<TrialResult>) -> Advice {
    let Some(r) = r else {
        return Advice { setting: Model::new_one("", Category::Text).ram_gb.into(), reason: Some("stima: modello non ancora provato".into()) };
    };
    let readings = r.reads_mb.map_or(String::new(), |l| format!(" e {l:.0} MB letti dall'SSD ogni 1000 token"));
    let free_amount = r.free_ram_gb.map_or(String::new(), |l| format!(", con {l:.0} GB di RAM libera"));
    Advice { setting: r.ram_gb.into(), reason: Some(format!("misurato: {:.0} token/s{readings}{free_amount}", r.tokens_per_s)) }
}

pub fn for_this_pc(c: &Config) -> AdviceMap {
    type Key = (Option<SystemTime>, String);
    static ADVICE_CACHE: Mutex<Option<(Key, AdviceMap)>> = Mutex::new(None);
    let measures = std::fs::metadata(tuning::results_file()).and_then(|m| m.modified()).ok();
    let key = (measures, c.normal_model.clone());
    let mut done_ones = ADVICE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, v)) = &*done_ones
        && *k == key
    {
        return v.clone();
    }
    let context = model::ready(c).ok().and_then(|(_, n)| n);
    let tried = tuning::trial_result(&c.normal_model).map(|r| r.max_context);
    let v = compute(&hardware::read_current(), context, tried, speed(&log_store::last_ones(50)), engine::normal_vram());
    *done_ones = Some((key, v.clone()));
    v
}

/// Token al secondo nei compiti riusciti, se ce ne sono abbastanza da fare una media.
fn speed(log_store: &[Value]) -> Option<f64> {
    let (token, seconds) = log_store
        .iter()
        .filter(|r| r["esito"] == "riuscito" && r["strumento"] != "immagine")
        .filter_map(|r| Some((r["token"].as_f64()?, r["secondi"].as_f64()?)))
        .fold((0.0, 0.0), |(t, s), (a, b)| (t + a, s + b));
    (token >= 500.0 && seconds > 0.0).then_some(token / seconds)
}

fn compute(
    l: &Readings,
    server_context: Option<u64>,
    tried_context: Option<u32>,
    speed: Option<f64>,
    model_vram: Option<u32>,
) -> AdviceMap {
    let mut c = Config::default();
    let mut reasons: BTreeMap<&str, String> = BTreeMap::new();
    if let Some(gb) = l.total_ram_gb {
        c.min_free_ram_gb = (gb / 10.0).round().clamp(2.0, 8.0);
        reasons.insert("ram_libera_min_gb", format!("un decimo di {gb:.0} GB"));
    }
    if let Some((total, model)) = l.total_vram_mb.zip(model_vram).filter(|(t, m)| *t > m + 1512) {
        c.others_vram_max_mb = total - model - 512;
        reasons.insert("vram_altri_max_mb", format!("il modello ne usa {model} su {total}"));
    }
    // Con più contesto il modello locale può ricevere file interi del progetto: si consiglia
    // il massimo misurato. Senza una prova non si va oltre il predefinito.
    if let Some(n) = tried_context {
        c.context = n;
        c.max_token = usage_level::reply(n);
        reasons.insert("contesto", "il massimo misurato con il modello principale".into());
        reasons.insert("max_token", "un ottavo del contesto, almeno 2000".into());
    } else if let Some(n) = server_context.and_then(|n| u32::try_from(n).ok()).filter(|&n| n >= 512) {
        c.context = n.min(c.context);
        c.max_token = c.max_token.min(c.context / 4);
        reasons.insert("contesto", format!("il modello attivo ne regge {n}"));
        reasons.insert("max_token", "al massimo un quarto del contesto".into());
    }
    if let Some(v) = speed {
        // Con il ragionamento una risposta può riempire tutto il contesto.
        let time_limit = f64::from(c.context) / v * 1.5;
        c.max_seconds = ((time_limit / 30.0).ceil() * 30.0).clamp(60.0, 1800.0) as u64;
        reasons.insert("secondi_massimi", format!("basta per l'intero contesto a {v:.0} token/s"));
    }
    let Ok(Value::Object(settings)) = serde_json::to_value(c) else { return AdviceMap::new() };
    settings
        .into_iter()
        .map(|(name, setting)| {
            let reason = reasons.remove(name.as_str());
            (name, Advice { setting, reason })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config(c: &AdviceMap) -> Config {
        let v: serde_json::Map<_, _> = c.iter().map(|(n, c)| (n.clone(), c.setting.clone())).collect();
        serde_json::from_value(v.into()).unwrap()
    }

    #[test]
    fn without_data_defaults_remain() {
        let c = compute(&Readings::default(), None, None, None, None);
        assert!(c.values().all(|c| c.reason.is_none()));
        assert_eq!(json!(config(&c)), json!(Config::default()));
    }

    #[test]
    fn they_adapt_to_the_pc_and_are_always_valid() {
        let l = Readings { total_ram_gb: Some(31.9), total_vram_mb: Some(16368), ..Readings::default() };
        let c = config(&compute(&l, Some(16384), None, Some(47.0), Some(12000)));
        assert_eq!((c.min_free_ram_gb, c.others_vram_max_mb), (3.0, 3856));
        assert_eq!((c.context, c.max_token, c.max_seconds), (8192, 2000, 270));
        // La prova dei limiti conta più del contesto con cui il server è acceso.
        let c = config(&compute(&l, Some(8192), Some(32768), Some(47.0), Some(12000)));
        assert_eq!((c.context, c.max_token, c.max_seconds), (32768, 4096, 1050));
        let c = config(&compute(&l, None, Some(8192), None, None));
        assert_eq!((c.context, c.max_token), (8192, 2000));
        for (ram, n, v) in [(4.0, 512, 0.01), (1024.0, 1_000_000, 9999.0)] {
            let l = Readings { total_ram_gb: Some(ram), ..Readings::default() };
            config(&compute(&l, Some(n), None, Some(v), Some(99_999))).verify().unwrap();
        }
    }

    #[test]
    fn caps_come_from_measurements() {
        let r = json!({"ram_gb": 3.0, "contesto_massimo": 16384, "token_s": 47.2, "letture_mb": 61.0, "vram_mb": 12500, "quando": 1, "byte": 1, "prove": []});
        let c = cap(serde_json::from_value(r).ok());
        assert_eq!(c.setting, json!(3.0));
        assert!(c.reason.unwrap().starts_with("misurato: 47 token/s e 61 MB"));
        let c = cap(None);
        assert_eq!(c.setting, json!(4.0));
        assert!(c.reason.unwrap().contains("non ancora provato"));
    }

    #[test]
    fn speed_only_from_successful_tasks() {
        let r = |e: &str, t: u64| json!({"esito": e, "token": t, "secondi": 10.0});
        assert_eq!(speed(&[r("riuscito", 600), r("loop", 9000)]), Some(60.0));
        assert_eq!(speed(&[r("riuscito", 100)]), None);
    }
}
