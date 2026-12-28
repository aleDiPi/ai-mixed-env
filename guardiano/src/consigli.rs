//! Valori consigliati per questo PC. La plancia li calcola una volta, quando si avvia.
use crate::config::Config;
use crate::hardware::{self, Letture};
use crate::{modello, motore, registro};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Consiglio {
    pub valore: Value,
    /// Da dove viene il valore. Se manca, è solo il valore predefinito.
    pub motivo: Option<String>,
}

pub type Consigli = BTreeMap<String, Consiglio>;

pub fn all_avvio(c: &Config) -> &'static Consigli {
    static CONSIGLI: OnceLock<Consigli> = OnceLock::new();
    CONSIGLI.get_or_init(|| {
        let contesto = modello::pronto(c).ok().and_then(|(_, n)| n);
        calcola(&hardware::leggi(), contesto, velocita(&registro::ultimi(50)), motore::vram_normale())
    })
}

/// Token al secondo nei compiti riusciti, se ce ne sono abbastanza da fare una media.
fn velocita(registro: &[Value]) -> Option<f64> {
    let (token, secondi) = registro
        .iter()
        .filter(|r| r["esito"] == "riuscito")
        .filter_map(|r| Some((r["token"].as_f64()?, r["secondi"].as_f64()?)))
        .fold((0.0, 0.0), |(t, s), (a, b)| (t + a, s + b));
    (token >= 500.0 && secondi > 0.0).then(|| token / secondi)
}

fn calcola(l: &Letture, contesto_server: Option<u64>, velocita: Option<f64>, vram_modello: Option<u32>) -> Consigli {
    let mut c = Config::default();
    let mut motivi: BTreeMap<&str, String> = BTreeMap::new();
    if let Some(gb) = l.ram_totale_gb {
        c.ram_libera_min_gb = (gb / 10.0).round().clamp(2.0, 8.0);
        motivi.insert("ram_libera_min_gb", format!("un decimo di {gb:.0} GB"));
    }
    if let Some((totale, modello)) = l.vram_totale_mb.zip(vram_modello).filter(|(t, m)| *t > m + 1512) {
        c.vram_altri_max_mb = totale - modello - 512;
        motivi.insert("vram_altri_max_mb", format!("il modello ne usa {modello} su {totale}"));
    }
    // Contesto minimo: anche se il modello ne regge di più, bastano 8192 token.
    if let Some(n) = contesto_server.and_then(|n| u32::try_from(n).ok()).filter(|&n| n >= 512) {
        c.contesto = n.min(c.contesto);
        c.max_token = c.max_token.min(c.contesto / 4);
        motivi.insert("contesto", format!("il modello attivo ne regge {n}"));
        motivi.insert("max_token", "al massimo un quarto del contesto".into());
    }
    if let Some(v) = velocita {
        // Con il ragionamento una risposta può riempire tutto il contesto.
        let tempo = f64::from(c.contesto) / v * 1.5;
        c.secondi_massimi = ((tempo / 30.0).ceil() * 30.0).clamp(60.0, 1800.0) as u64;
        motivi.insert("secondi_massimi", format!("basta per l'intero contesto a {v:.0} token/s"));
    }
    let Ok(Value::Object(valori)) = serde_json::to_value(c) else { return Consigli::new() };
    valori
        .into_iter()
        .map(|(nome, valore)| {
            let motivo = motivi.remove(nome.as_str());
            (nome, Consiglio { valore, motivo })
        })
        .collect()
}

#[cfg(test)]
mod prove {
    use super::*;
    use serde_json::json;

    fn config(c: &Consigli) -> Config {
        let v: serde_json::Map<_, _> = c.iter().map(|(n, c)| (n.clone(), c.valore.clone())).collect();
        serde_json::from_value(v.into()).unwrap()
    }

    #[test]
    fn senza_dati_restano_i_predefiniti() {
        let c = calcola(&Letture::default(), None, None, None);
        assert!(c.values().all(|c| c.motivo.is_none()));
        assert_eq!(json!(config(&c)), json!(Config::default()));
    }

    #[test]
    fn si_adattano_al_pc_e_sono_sempre_validi() {
        let l = Letture { ram_totale_gb: Some(31.9), vram_totale_mb: Some(16368), ..Letture::default() };
        let c = config(&calcola(&l, Some(16384), Some(47.0), Some(12000)));
        assert_eq!((c.ram_libera_min_gb, c.vram_altri_max_mb), (3.0, 3856));
        assert_eq!((c.contesto, c.max_token, c.secondi_massimi), (8192, 2000, 270));
        for (ram, n, v) in [(4.0, 512, 0.01), (1024.0, 1_000_000, 9999.0)] {
            let l = Letture { ram_totale_gb: Some(ram), ..Letture::default() };
            config(&calcola(&l, Some(n), Some(v), Some(99_999))).verifica().unwrap();
        }
    }

    #[test]
    fn velocita_solo_dai_compiti_riusciti() {
        let r = |e: &str, t: u64| json!({"esito": e, "token": t, "secondi": 10.0});
        assert_eq!(velocita(&[r("riuscito", 600), r("loop", 9000)]), Some(60.0));
        assert_eq!(velocita(&[r("riuscito", 100)]), None);
    }
}
