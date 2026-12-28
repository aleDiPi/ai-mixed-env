//! Sceglie tra cloud e locale in base a hardware e limiti del piano.
use crate::config::{Config, Preferenza, SeEntrambi};
use crate::hardware::Letture;
use crate::limiti::Limiti;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scelta {
    /// Regole normali: ogni compito va a chi è più adatto.
    Equilibrio,
    Locale,
    Cloud,
    Aspetta,
}

#[derive(Clone, Debug, Serialize)]
pub struct Decisione {
    pub scelta: Scelta,
    pub motivi: Vec<String>,
    /// Il piano Claude è praticamente finito.
    pub esauriti: bool,
}

impl Decisione {
    /// Il modello locale non risponde: resta il cloud, o l'attesa se il piano è finito.
    pub fn senza_modello(&mut self, errore: &str) {
        if self.permette_locale() {
            self.scelta = if self.esauriti { Scelta::Aspetta } else { Scelta::Cloud };
            self.motivi.push(errore.trim_end_matches('.').to_string());
        }
    }

    pub fn permette_locale(&self) -> bool {
        matches!(self.scelta, Scelta::Equilibrio | Scelta::Locale)
    }
}

/// Limiti che valgono anche durante un lavoro: calore e memoria.
pub fn pericoli(c: &Config, l: &Letture, margine: u32) -> Vec<String> {
    let mut m = vec![];
    for (nome, valore, max) in [
        ("GPU", l.gpu_temp, c.gpu_temp_max),
        ("Punto più caldo della GPU", l.gpu_hotspot, c.gpu_hotspot_max),
    ] {
        let soglia = max.saturating_sub(margine);
        if max > 0 && let Some(v) = valore && v >= soglia {
            m.push(format!("{nome} a {v} °C, soglia {soglia}"));
        }
    }
    if c.ram_libera_min_gb > 0.0 && let Some(v) = l.ram_libera_gb && v < c.ram_libera_min_gb {
        m.push(format!("RAM libera {v} GB, minimo {}", c.ram_libera_min_gb));
    }
    m
}

/// Prima di un lavoro si controlla anche il carico: il modello locale è fermo,
/// quindi quello che si misura viene da altri programmi, per esempio un gioco.
fn sofferenza(c: &Config, l: &Letture) -> Vec<String> {
    let mut m = pericoli(c, l, c.margine_ripresa);
    for (nome, valore, max, unita) in [
        ("GPU occupata al", l.gpu_carico, c.gpu_carico_max, "%"),
        ("CPU occupata al", l.cpu_carico, c.cpu_carico_max, "%"),
        ("VRAM usata", l.vram_usata_mb, c.vram_usata_max_mb, " MB"),
    ] {
        if max > 0 && let Some(v) = valore && v >= max {
            m.push(format!("{nome} {v}{unita}, soglia {max}"));
        }
    }
    m
}

/// `in_uso`: il modello locale sta già lavorando, quindi il carico non conta.
pub fn decidi(c: &Config, l: &Letture, lim: &Limiti, in_uso: bool) -> Decisione {
    let hardware = if in_uso { pericoli(c, l, 0) } else { sofferenza(c, l) };
    let mut token = vec![];
    let mut esauriti = false;
    for (nome, f, max) in [
        ("5 ore", &lim.cinque_ore, c.token_5_ore_max),
        ("settimana", &lim.settimana, c.token_settimana_max),
    ] {
        let Some(f) = f else { continue };
        if max > 0 && f.percento >= max.into() {
            token.push(format!("Limite Claude ({nome}) al {:.0}%, soglia {max}%", f.percento));
        }
        esauriti |= c.token_esauriti > 0 && f.percento >= c.token_esauriti.into();
    }
    let (h, t) = (!hardware.is_empty(), !token.is_empty() || esauriti);
    let scelta = match c.preferenza {
        Preferenza::Cloud => Scelta::Cloud,
        // Il calore ferma il locale anche quando l'utente lo preferisce.
        Preferenza::Locale if h => Scelta::Aspetta,
        Preferenza::Locale => Scelta::Locale,
        Preferenza::Automatico => match (h, t) {
            (false, false) => Scelta::Equilibrio,
            (false, true) => Scelta::Locale,
            (true, false) => Scelta::Cloud,
            (true, true) => match c.se_entrambi {
                SeEntrambi::Cloud if !esauriti => Scelta::Cloud,
                _ => Scelta::Aspetta,
            },
        },
    };
    let mut motivi = hardware;
    motivi.extend(token);
    if c.preferenza != Preferenza::Automatico {
        motivi.insert(0, "Scelta manuale nella plancia".into());
    }
    Decisione { scelta, motivi, esauriti }
}

#[cfg(test)]
mod prove {
    use super::*;
    use crate::limiti::Finestra;

    fn lim(p: f64) -> Limiti {
        Limiti {
            cinque_ore: Some(Finestra { percento: p, azzeramento: 100, letto: 0, fonte: String::new() }),
            settimana: None,
        }
    }
    fn caldo(t: u32) -> Letture {
        Letture { gpu_temp: Some(t), ..Letture::default() }
    }
    fn s(c: &Config, l: &Letture, p: f64) -> Scelta {
        decidi(c, l, &lim(p), false).scelta
    }

    #[test]
    fn tabella_delle_scelte() {
        let c = Config { se_entrambi: SeEntrambi::Cloud, ..Config::default() };
        assert_eq!(s(&c, &caldo(50), 10.0), Scelta::Equilibrio);
        assert_eq!(s(&c, &caldo(90), 10.0), Scelta::Cloud);
        assert_eq!(s(&c, &caldo(50), 85.0), Scelta::Locale);
        assert_eq!(s(&c, &caldo(90), 85.0), Scelta::Cloud);
        assert_eq!(s(&c, &caldo(90), 99.0), Scelta::Aspetta);
        let c = Config { se_entrambi: SeEntrambi::Aspetta, ..c };
        assert_eq!(s(&c, &caldo(90), 85.0), Scelta::Aspetta);
    }

    #[test]
    fn modello_spento() {
        let d = |p| {
            let mut d = decidi(&Config::default(), &caldo(50), &lim(p), false);
            d.senza_modello("spento.");
            d
        };
        assert_eq!(d(85.0).scelta, Scelta::Cloud);
        assert_eq!(d(99.0).scelta, Scelta::Aspetta);
        assert_eq!(d(0.0).motivi, ["spento"]);
    }

    #[test]
    fn preferenza_manuale() {
        let c = Config { preferenza: Preferenza::Cloud, ..Config::default() };
        assert_eq!(s(&c, &caldo(50), 99.0), Scelta::Cloud);
        let c = Config { preferenza: Preferenza::Locale, ..c };
        assert_eq!(s(&c, &caldo(50), 0.0), Scelta::Locale);
        assert_eq!(s(&c, &caldo(90), 0.0), Scelta::Aspetta);
    }

    #[test]
    fn margine_carico_e_sensori_assenti() {
        let c = Config::default();
        assert_eq!(s(&c, &caldo(78), 0.0), Scelta::Cloud); // 85 meno il margine di 8
        assert_eq!(decidi(&c, &caldo(78), &lim(0.0), true).scelta, Scelta::Equilibrio);
        let gioco = Letture { gpu_carico: Some(95), ..Letture::default() };
        assert_eq!(s(&c, &gioco, 0.0), Scelta::Cloud);
        assert_eq!(decidi(&c, &gioco, &lim(0.0), true).scelta, Scelta::Equilibrio);
        assert_eq!(s(&c, &Letture::default(), 0.0), Scelta::Equilibrio);
        let spento = Config { gpu_temp_max: 0, ..c };
        assert_eq!(s(&spento, &caldo(99), 0.0), Scelta::Equilibrio);
    }

    #[test]
    fn limiti_scaduti_e_barra() {
        assert!(lim(99.0).validi(100).cinque_ore.is_none());
        assert!(lim(99.0).validi(99).cinque_ore.is_some());
        let mut l = lim(10.0);
        let v = serde_json::json!({"rate_limits": {"seven_day": {"used_percentage": 41.2, "resets_at": 500}}});
        assert!(l.da_barra(&v, 1));
        assert_eq!(l.cinque_ore.unwrap().percento, 10.0);
        assert_eq!(l.settimana.unwrap().percento, 41.2);
        assert!(!Limiti::default().da_barra(&serde_json::json!({}), 1));
    }
}
