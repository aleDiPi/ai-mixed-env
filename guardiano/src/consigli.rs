//! Valori consigliati per questo PC. La plancia li calcola una volta, quando si avvia,
//! e di nuovo solo se una taratura aggiunge misure.
use crate::config::Config;
use crate::elenco::{Modello, Tipo};
use crate::hardware::{self, Letture};
use crate::taratura::{self, Risultato};
use crate::{modello, motore, registro};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Consiglio {
    pub valore: Value,
    /// Da dove viene il valore. Se manca, è solo il valore predefinito.
    pub motivo: Option<String>,
}

pub type Consigli = BTreeMap<String, Consiglio>;

/// Il tetto di RAM di ogni modello di testo: misurato, se è già stato provato.
pub fn tetti(c: &Config) -> Consigli {
    c.del_tipo(Tipo::Testo).map(|m| (m.file.clone(), tetto(taratura::risultato(&m.file)))).collect()
}

fn tetto(r: Option<Risultato>) -> Consiglio {
    let Some(r) = r else {
        return Consiglio { valore: Modello::nuovo("", Tipo::Testo).ram_gb.into(), motivo: Some("stima: modello non ancora provato".into()) };
    };
    let letture = r.letture_mb.map_or(String::new(), |l| format!(" e {l:.0} MB letti dall'SSD ogni 1000 token"));
    let libera = r.ram_libera_gb.map_or(String::new(), |l| format!(", con {l:.0} GB di RAM libera"));
    Consiglio { valore: r.ram_gb.into(), motivo: Some(format!("misurato: {:.0} token/s{letture}{libera}", r.token_s)) }
}

pub fn per_questo_pc(c: &Config) -> Consigli {
    type Chiave = (Option<SystemTime>, String);
    static CONSIGLI: Mutex<Option<(Chiave, Consigli)>> = Mutex::new(None);
    let misure = std::fs::metadata(taratura::file_risultati()).and_then(|m| m.modified()).ok();
    let chiave = (misure, c.modello_normale.clone());
    let mut fatti = CONSIGLI.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, v)) = &*fatti
        && *k == chiave
    {
        return v.clone();
    }
    let contesto = modello::pronto(c).ok().and_then(|(_, n)| n);
    let provato = taratura::risultato(&c.modello_normale).map(|r| r.contesto_massimo);
    let v = calcola(&hardware::leggi(), contesto, provato, velocita(&registro::ultimi(50)), motore::vram_normale());
    *fatti = Some((chiave, v.clone()));
    v
}

/// Token al secondo nei compiti riusciti, se ce ne sono abbastanza da fare una media.
fn velocita(registro: &[Value]) -> Option<f64> {
    let (token, secondi) = registro
        .iter()
        .filter(|r| r["esito"] == "riuscito" && r["strumento"] != "immagine")
        .filter_map(|r| Some((r["token"].as_f64()?, r["secondi"].as_f64()?)))
        .fold((0.0, 0.0), |(t, s), (a, b)| (t + a, s + b));
    (token >= 500.0 && secondi > 0.0).then(|| token / secondi)
}

fn calcola(
    l: &Letture,
    contesto_server: Option<u64>,
    contesto_provato: Option<u32>,
    velocita: Option<f64>,
    vram_modello: Option<u32>,
) -> Consigli {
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
    // Con più contesto il modello locale può ricevere file interi del progetto: si consiglia
    // il massimo misurato. Senza una prova non si va oltre il predefinito.
    if let Some(n) = contesto_provato {
        c.contesto = n;
        c.max_token = c.max_token.max(n / 8).min(n / 4);
        motivi.insert("contesto", "il massimo misurato con il modello principale".into());
        motivi.insert("max_token", "un ottavo del contesto, almeno 2000".into());
    } else if let Some(n) = contesto_server.and_then(|n| u32::try_from(n).ok()).filter(|&n| n >= 512) {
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
        let c = calcola(&Letture::default(), None, None, None, None);
        assert!(c.values().all(|c| c.motivo.is_none()));
        assert_eq!(json!(config(&c)), json!(Config::default()));
    }

    #[test]
    fn si_adattano_al_pc_e_sono_sempre_validi() {
        let l = Letture { ram_totale_gb: Some(31.9), vram_totale_mb: Some(16368), ..Letture::default() };
        let c = config(&calcola(&l, Some(16384), None, Some(47.0), Some(12000)));
        assert_eq!((c.ram_libera_min_gb, c.vram_altri_max_mb), (3.0, 3856));
        assert_eq!((c.contesto, c.max_token, c.secondi_massimi), (8192, 2000, 270));
        // La prova dei limiti conta più del contesto con cui il server è acceso.
        let c = config(&calcola(&l, Some(8192), Some(32768), Some(47.0), Some(12000)));
        assert_eq!((c.contesto, c.max_token, c.secondi_massimi), (32768, 4096, 1050));
        let c = config(&calcola(&l, None, Some(8192), None, None));
        assert_eq!((c.contesto, c.max_token), (8192, 2000));
        for (ram, n, v) in [(4.0, 512, 0.01), (1024.0, 1_000_000, 9999.0)] {
            let l = Letture { ram_totale_gb: Some(ram), ..Letture::default() };
            config(&calcola(&l, Some(n), None, Some(v), Some(99_999))).verifica().unwrap();
        }
    }

    #[test]
    fn i_tetti_vengono_dalle_misure() {
        let r = json!({"ram_gb": 3.0, "contesto_massimo": 16384, "token_s": 47.2, "letture_mb": 61.0, "vram_mb": 12500, "quando": 1, "byte": 1, "prove": []});
        let c = tetto(serde_json::from_value(r).ok());
        assert_eq!(c.valore, json!(3.0));
        assert!(c.motivo.unwrap().starts_with("misurato: 47 token/s e 61 MB"));
        let c = tetto(None);
        assert_eq!(c.valore, json!(4.0));
        assert!(c.motivo.unwrap().contains("non ancora provato"));
    }

    #[test]
    fn velocita_solo_dai_compiti_riusciti() {
        let r = |e: &str, t: u64| json!({"esito": e, "token": t, "secondi": 10.0});
        assert_eq!(velocita(&[r("riuscito", 600), r("loop", 9000)]), Some(60.0));
        assert_eq!(velocita(&[r("riuscito", 100)]), None);
    }
}
