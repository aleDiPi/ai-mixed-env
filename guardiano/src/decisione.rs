//! Sceglie tra cloud e locale in base a hardware e limiti del piano.
use crate::config::{Config, Preferenza, QuandoGrafica, SeEntrambi};
use crate::hardware::Letture;
use crate::limiti::Limiti;
use crate::uso::Uso;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scelta {
    /// Regole normali: ogni compito va a chi è più adatto.
    Equilibrio,
    Locale,
    Cloud,
    Aspetta,
}

/// Quale dei due modelli locali usare.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Livello {
    Normale,
    Leggero,
}

#[derive(Clone, Debug, Serialize)]
pub struct Decisione {
    pub livello: Livello,
    /// Il livello di uso del PC per questo momento: mai Auto.
    pub uso: Uso,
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

/// C'è un modello leggero da usare al posto di quello grande?
pub fn usa_leggero(c: &Config) -> bool {
    c.quando_grafica == QuandoGrafica::Leggero && crate::motore::gestito(c) && !c.modello_leggero.is_empty()
}

/// Segnali di un gioco o di un programma grafico. Valgono solo a modello fermo:
/// quello che si misura viene allora dagli altri programmi.
pub fn grafica(c: &Config, l: &Letture) -> Vec<String> {
    let mut m = vec![];
    if c.schermo_intero && l.gioco_a_schermo_intero {
        m.push("Gioco o programma grafico a schermo intero".to_string());
    }
    for (nome, valore, max, unita) in [
        ("GPU occupata da altri programmi al", l.gpu_carico, c.gpu_carico_max, "%"),
        ("Memoria video usata da altri programmi:", l.vram_altri_mb, c.vram_altri_max_mb, " MB"),
    ] {
        if max > 0 && let Some(v) = valore && v >= max {
            m.push(format!("{nome} {v}{unita}, soglia {max}"));
        }
    }
    m
}

/// Prima di un lavoro si controlla anche il carico degli altri programmi.
pub fn sofferenza(c: &Config, l: &Letture) -> Vec<String> {
    let mut m = pericoli(c, l, c.margine_ripresa);
    if c.cpu_carico_max > 0 && let Some(v) = l.cpu_carico && v >= c.cpu_carico_max {
        m.push(format!("CPU occupata al {v}%, soglia {}", c.cpu_carico_max));
    }
    m
}

/// `in_uso`: il modello locale sta già lavorando, quindi il carico non conta.
pub fn decidi(c: &Config, l: &Letture, lim: &Limiti, in_uso: bool) -> Decisione {
    let mut hardware = if in_uso { pericoli(c, l, 0) } else { sofferenza(c, l) };
    let grafica = if in_uso { vec![] } else { grafica(c, l) };
    // Con un gioco aperto si passa al modello leggero, oppure al cloud se manca o se l'utente vuole così.
    let mut livello = Livello::Normale;
    let mut leggero = vec![];
    if !grafica.is_empty() {
        if usa_leggero(c) {
            livello = Livello::Leggero;
            leggero = grafica;
        } else {
            hardware.extend(grafica);
        }
    }
    if c.uso_pc == Uso::Leggero && crate::motore::gestito(c) && !c.modello_leggero.is_empty() {
        livello = Livello::Leggero;
    }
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
    let uso = match c.uso_pc {
        Uso::Personalizzato => Uso::Personalizzato,
        _ if livello == Livello::Leggero => Uso::Leggero,
        Uso::Auto if t => Uso::Massimo,
        Uso::Auto => Uso::Bilanciato,
        fisso => fisso,
    };
    let scelta = match (c.preferenza, h, t) {
        (Preferenza::Cloud, ..) => Scelta::Cloud,
        (Preferenza::Locale, false, _) | (_, false, true) => Scelta::Locale,
        (_, false, false) => Scelta::Equilibrio,
        // Il PC sotto sforzo ferma il locale anche quando l'utente lo preferisce.
        (_, true, false) => Scelta::Cloud,
        (_, true, true) => match c.se_entrambi {
            SeEntrambi::Cloud if !esauriti => Scelta::Cloud,
            _ => Scelta::Aspetta,
        },
    };
    let mut motivi = hardware;
    motivi.extend(leggero);
    motivi.extend(token);
    // Se il PC costringe a cambiare strada, il motivo non è la scelta dell'utente.
    if matches!((c.preferenza, scelta), (Preferenza::Cloud, _) | (Preferenza::Locale, Scelta::Locale)) {
        motivi.insert(0, "Scelta manuale nella plancia".into());
    }
    Decisione { livello, uso, scelta, motivi, esauriti }
}

#[cfg(test)]
mod prove {
    use super::*;
    use crate::limiti::Finestra;

    fn lim(p: f64) -> Limiti {
        Limiti {
            cinque_ore: Some(Finestra { percento: p, azzeramento: 100, letto: 0, fonte: String::new() }),
            ..Limiti::default()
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
    fn giochi_e_programmi_grafici() {
        let c = Config {
            llama_server: "s".into(),
            modello_normale: "n".into(),
            modello_leggero: "l".into(),
            ..Config::default()
        };
        let d = |c: &Config, l: &Letture| {
            let d = decidi(c, l, &lim(0.0), false);
            (d.scelta, d.livello)
        };
        let gioco = Letture { gioco_a_schermo_intero: true, gpu_carico: Some(97), ..caldo(60) };
        assert_eq!(d(&c, &caldo(60)), (Scelta::Equilibrio, Livello::Normale));
        assert_eq!(d(&c, &gioco), (Scelta::Equilibrio, Livello::Leggero));
        assert_eq!(d(&c, &Letture { vram_altri_mb: Some(5000), ..caldo(60) }).1, Livello::Leggero);
        assert_eq!(d(&c, &Letture { gpu_temp: Some(90), ..gioco.clone() }).0, Scelta::Cloud);
        let solo_cloud = Config { quando_grafica: QuandoGrafica::Cloud, ..c.clone() };
        assert_eq!(d(&solo_cloud, &gioco).0, Scelta::Cloud);
        assert_eq!(d(&Config { modello_leggero: String::new(), ..c.clone() }, &gioco).0, Scelta::Cloud);
        // Durante un compito il carico è del modello stesso.
        assert_eq!(decidi(&c, &gioco, &lim(0.0), true).livello, Livello::Normale);
    }

    #[test]
    fn livelli_di_uso() {
        let c = Config {
            llama_server: "s".into(),
            modello_normale: "n".into(),
            modello_leggero: "l".into(),
            ..Config::default()
        };
        let d = |uso_pc, l: &Letture, p| {
            let d = decidi(&Config { uso_pc, ..c.clone() }, l, &lim(p), false);
            (d.uso, d.livello)
        };
        let gioco = Letture { gioco_a_schermo_intero: true, ..caldo(60) };
        assert_eq!(d(Uso::Auto, &caldo(60), 0.0), (Uso::Bilanciato, Livello::Normale));
        assert_eq!(d(Uso::Auto, &caldo(60), 85.0), (Uso::Massimo, Livello::Normale));
        assert_eq!(d(Uso::Auto, &gioco, 85.0), (Uso::Leggero, Livello::Leggero));
        assert_eq!(d(Uso::Leggero, &caldo(60), 85.0), (Uso::Leggero, Livello::Leggero));
        assert_eq!(d(Uso::Massimo, &caldo(60), 0.0), (Uso::Massimo, Livello::Normale));
        // Un gioco conta più di un livello fisso.
        assert_eq!(d(Uso::Massimo, &gioco, 0.0), (Uso::Leggero, Livello::Leggero));
        assert_eq!(d(Uso::Personalizzato, &gioco, 0.0), (Uso::Personalizzato, Livello::Leggero));
        // Senza un modello leggero resta il principale, con meno contesto.
        let senza = Config { uso_pc: Uso::Leggero, modello_leggero: String::new(), ..c.clone() };
        let s = decidi(&senza, &caldo(60), &lim(0.0), false);
        assert_eq!((s.uso, s.livello), (Uso::Leggero, Livello::Normale));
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
        assert_eq!(s(&c, &caldo(50), 99.0), Scelta::Locale);
        // PC sotto sforzo: cloud finché il piano ha margine, poi si aspetta.
        assert_eq!(s(&c, &caldo(90), 0.0), Scelta::Cloud);
        assert_eq!(s(&c, &caldo(90), 85.0), Scelta::Aspetta);
        assert_eq!(decidi(&c, &caldo(50), &lim(0.0), false).motivi, ["Scelta manuale nella plancia"]);
        assert!(decidi(&c, &caldo(90), &lim(0.0), false).motivi.iter().all(|m| !m.contains("manuale")));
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
