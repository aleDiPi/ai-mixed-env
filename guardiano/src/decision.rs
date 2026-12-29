//! Sceglie tra cloud e locale in base a hardware e limiti del piano.
use crate::config::{Config, Preference, WhenGraphics, IfBoth};
use crate::hardware::Readings;
use crate::limits::Limits;
use crate::usage_level::Usage;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    /// Regole normali: ogni compito va a chi è più adatto.
    #[serde(rename = "equilibrio")]
    Balance,
    #[serde(rename = "locale")]
    Local,
    Cloud,
    #[serde(rename = "aspetta")]
    Wait,
}

/// Quale dei due modelli locali usare.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[serde(rename = "normale")]
    Standard,
    #[serde(rename = "leggero")]
    Light,
}

#[derive(Clone, Debug, Serialize)]
pub struct Decision {
    #[serde(rename = "livello")]
    pub level: Level,
    /// Il livello di uso del PC per questo momento: mai Auto.
    #[serde(rename = "uso")]
    pub usage_level: Usage,
    #[serde(rename = "scelta")]
    pub choice: Choice,
    #[serde(rename = "motivi")]
    pub reasons: Vec<String>,
    /// Il piano Claude è praticamente finito.
    #[serde(rename = "esauriti")]
    pub exhausted: bool,
}

impl Decision {
    /// Il modello locale non risponde: resta il cloud, o l'attesa se il piano è finito.
    pub fn without_model(&mut self, error: &str) {
        if self.allows_local() {
            self.choice = if self.exhausted { Choice::Wait } else { Choice::Cloud };
            self.reasons.push(error.trim_end_matches('.').to_string());
        }
    }

    pub fn allows_local(&self) -> bool {
        matches!(self.choice, Choice::Balance | Choice::Local)
    }
}

/// Limiti che valgono anche durante un lavoro: calore e memoria.
pub fn dangers(c: &Config, l: &Readings, margin: u32) -> Vec<String> {
    let mut m = vec![];
    for (name, setting, max) in [
        ("GPU", l.gpu_temp, c.gpu_temp_max),
        ("Punto più caldo della GPU", l.gpu_hotspot, c.gpu_hotspot_max),
    ] {
        let threshold = max.saturating_sub(margin);
        if max > 0 && let Some(v) = setting && v >= threshold {
            m.push(format!("{name} a {v} °C, soglia {threshold}"));
        }
    }
    if c.min_free_ram_gb > 0.0 && let Some(v) = l.free_ram_gb && v < c.min_free_ram_gb {
        m.push(format!("RAM libera {v} GB, minimo {}", c.min_free_ram_gb));
    }
    m
}

/// C'è un modello leggero da usare al posto di quello grande?
pub fn use_light(c: &Config) -> bool {
    c.when_graphics == WhenGraphics::Light && crate::engine::managed(c) && !c.light_model.is_empty()
}

/// Segnali di un gioco o di un programma grafico. Valgono solo a modello fermo:
/// quello che si misura viene allora dagli altri programmi.
pub fn graphics(c: &Config, l: &Readings) -> Vec<String> {
    let mut m = vec![];
    if c.fullscreen && l.fullscreen_game {
        m.push("Gioco o programma grafico a schermo intero".to_string());
    }
    for (name, setting, max, unit) in [
        ("GPU occupata da altri programmi al", l.gpu_load, c.gpu_load_max, "%"),
        ("Memoria video usata da altri programmi:", l.others_vram_mb, c.others_vram_max_mb, " MB"),
    ] {
        if max > 0 && let Some(v) = setting && v >= max {
            m.push(format!("{name} {v}{unit}, soglia {max}"));
        }
    }
    m
}

/// Prima di un lavoro si controlla anche il carico degli altri programmi.
pub fn strain(c: &Config, l: &Readings) -> Vec<String> {
    let mut m = dangers(c, l, c.resume_margin);
    if c.cpu_load_max > 0 && let Some(v) = l.cpu_load && v >= c.cpu_load_max {
        m.push(format!("CPU occupata al {v}%, soglia {}", c.cpu_load_max));
    }
    m
}

/// `in_use`: il modello locale sta già lavorando, quindi il carico non conta.
pub fn decide(c: &Config, l: &Readings, lim: &Limits, in_use: bool) -> Decision {
    let mut hardware = if in_use { dangers(c, l, 0) } else { strain(c, l) };
    let graphics = if in_use { vec![] } else { graphics(c, l) };
    // Con un gioco aperto si passa al modello leggero, oppure al cloud se manca o se l'utente vuole così.
    let mut level = Level::Standard;
    let mut light = vec![];
    if !graphics.is_empty() {
        if use_light(c) {
            level = Level::Light;
            light = graphics;
        } else {
            hardware.extend(graphics);
        }
    }
    if c.pc_usage == Usage::Light && crate::engine::managed(c) && !c.light_model.is_empty() {
        level = Level::Light;
    }
    let mut token = vec![];
    let mut exhausted = false;
    for (name, f, max) in [
        ("5 ore", &lim.five_hours, c.tokens_5_hours_max),
        ("settimana", &lim.week, c.tokens_week_max),
    ] {
        let Some(f) = f else { continue };
        if max > 0 && f.percent >= max.into() {
            token.push(format!("Limite Claude ({name}) al {:.0}%, soglia {max}%", f.percent));
        }
        exhausted |= c.tokens_exhausted > 0 && f.percent >= c.tokens_exhausted.into();
    }
    let (h, t) = (!hardware.is_empty(), !token.is_empty() || exhausted);
    let usage_level = match c.pc_usage {
        Usage::Custom => Usage::Custom,
        _ if level == Level::Light => Usage::Light,
        Usage::Auto if t => Usage::Maximum,
        Usage::Auto => Usage::Balanced,
        fixed => fixed,
    };
    let choice = match (c.preference, h, t) {
        (Preference::Cloud, ..) => Choice::Cloud,
        (Preference::Local, false, _) | (_, false, true) => Choice::Local,
        (_, false, false) => Choice::Balance,
        // Il PC sotto sforzo ferma il locale anche quando l'utente lo preferisce.
        (_, true, false) => Choice::Cloud,
        (_, true, true) => match c.if_both {
            IfBoth::Cloud if !exhausted => Choice::Cloud,
            _ => Choice::Wait,
        },
    };
    let mut reasons = hardware;
    reasons.extend(light);
    reasons.extend(token);
    // Se il PC costringe a cambiare strada, il motivo non è la scelta dell'utente.
    if matches!((c.preference, choice), (Preference::Cloud, _) | (Preference::Local, Choice::Local)) {
        reasons.insert(0, "Scelta manuale nella plancia".into());
    }
    Decision { level, usage_level, choice, reasons, exhausted }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::Window;

    fn lim(p: f64) -> Limits {
        Limits {
            five_hours: Some(Window { percent: p, reset_at: 100, read_at: 0, source: String::new() }),
            ..Limits::default()
        }
    }
    fn hot(t: u32) -> Readings {
        Readings { gpu_temp: Some(t), ..Readings::default() }
    }
    fn s(c: &Config, l: &Readings, p: f64) -> Choice {
        decide(c, l, &lim(p), false).choice
    }

    #[test]
    fn choices_table() {
        let c = Config { if_both: IfBoth::Cloud, ..Config::default() };
        assert_eq!(s(&c, &hot(50), 10.0), Choice::Balance);
        assert_eq!(s(&c, &hot(90), 10.0), Choice::Cloud);
        assert_eq!(s(&c, &hot(50), 85.0), Choice::Local);
        assert_eq!(s(&c, &hot(90), 85.0), Choice::Cloud);
        assert_eq!(s(&c, &hot(90), 99.0), Choice::Wait);
        let c = Config { if_both: IfBoth::Wait, ..c };
        assert_eq!(s(&c, &hot(90), 85.0), Choice::Wait);
    }

    #[test]
    fn games_and_graphics_programs() {
        let c = Config {
            llama_server: "s".into(),
            normal_model: "n".into(),
            light_model: "l".into(),
            ..Config::default()
        };
        let d = |c: &Config, l: &Readings| {
            let d = decide(c, l, &lim(0.0), false);
            (d.choice, d.level)
        };
        let game = Readings { fullscreen_game: true, gpu_load: Some(97), ..hot(60) };
        assert_eq!(d(&c, &hot(60)), (Choice::Balance, Level::Standard));
        assert_eq!(d(&c, &game), (Choice::Balance, Level::Light));
        assert_eq!(d(&c, &Readings { others_vram_mb: Some(5000), ..hot(60) }).1, Level::Light);
        assert_eq!(d(&c, &Readings { gpu_temp: Some(90), ..game.clone() }).0, Choice::Cloud);
        let cloud_only = Config { when_graphics: WhenGraphics::Cloud, ..c.clone() };
        assert_eq!(d(&cloud_only, &game).0, Choice::Cloud);
        assert_eq!(d(&Config { light_model: String::new(), ..c.clone() }, &game).0, Choice::Cloud);
        // Durante un compito il carico è del modello stesso.
        assert_eq!(decide(&c, &game, &lim(0.0), true).level, Level::Standard);
    }

    #[test]
    fn usage_levels() {
        let c = Config {
            llama_server: "s".into(),
            normal_model: "n".into(),
            light_model: "l".into(),
            ..Config::default()
        };
        let d = |pc_usage, l: &Readings, p| {
            let d = decide(&Config { pc_usage, ..c.clone() }, l, &lim(p), false);
            (d.usage_level, d.level)
        };
        let game = Readings { fullscreen_game: true, ..hot(60) };
        assert_eq!(d(Usage::Auto, &hot(60), 0.0), (Usage::Balanced, Level::Standard));
        assert_eq!(d(Usage::Auto, &hot(60), 85.0), (Usage::Maximum, Level::Standard));
        assert_eq!(d(Usage::Auto, &game, 85.0), (Usage::Light, Level::Light));
        assert_eq!(d(Usage::Light, &hot(60), 85.0), (Usage::Light, Level::Light));
        assert_eq!(d(Usage::Maximum, &hot(60), 0.0), (Usage::Maximum, Level::Standard));
        // Un gioco conta più di un livello fisso.
        assert_eq!(d(Usage::Maximum, &game, 0.0), (Usage::Light, Level::Light));
        assert_eq!(d(Usage::Custom, &game, 0.0), (Usage::Custom, Level::Light));
        // Senza un modello leggero resta il principale, con meno contesto.
        let without = Config { pc_usage: Usage::Light, light_model: String::new(), ..c.clone() };
        let s = decide(&without, &hot(60), &lim(0.0), false);
        assert_eq!((s.usage_level, s.level), (Usage::Light, Level::Standard));
    }

    #[test]
    fn model_off() {
        let d = |p| {
            let mut d = decide(&Config::default(), &hot(50), &lim(p), false);
            d.without_model("spento.");
            d
        };
        assert_eq!(d(85.0).choice, Choice::Cloud);
        assert_eq!(d(99.0).choice, Choice::Wait);
        assert_eq!(d(0.0).reasons, ["spento"]);
    }

    #[test]
    fn manual_preference() {
        let c = Config { preference: Preference::Cloud, ..Config::default() };
        assert_eq!(s(&c, &hot(50), 99.0), Choice::Cloud);
        let c = Config { preference: Preference::Local, ..c };
        assert_eq!(s(&c, &hot(50), 0.0), Choice::Local);
        assert_eq!(s(&c, &hot(50), 99.0), Choice::Local);
        // PC sotto sforzo: cloud finché il piano ha margine, poi si aspetta.
        assert_eq!(s(&c, &hot(90), 0.0), Choice::Cloud);
        assert_eq!(s(&c, &hot(90), 85.0), Choice::Wait);
        assert_eq!(decide(&c, &hot(50), &lim(0.0), false).reasons, ["Scelta manuale nella plancia"]);
        assert!(decide(&c, &hot(90), &lim(0.0), false).reasons.iter().all(|m| !m.contains("manuale")));
    }

    #[test]
    fn load_margin_and_missing_sensors() {
        let c = Config::default();
        assert_eq!(s(&c, &hot(78), 0.0), Choice::Cloud); // 85 meno il margine di 8
        assert_eq!(decide(&c, &hot(78), &lim(0.0), true).choice, Choice::Balance);
        let game = Readings { gpu_load: Some(95), ..Readings::default() };
        assert_eq!(s(&c, &game, 0.0), Choice::Cloud);
        assert_eq!(decide(&c, &game, &lim(0.0), true).choice, Choice::Balance);
        assert_eq!(s(&c, &Readings::default(), 0.0), Choice::Balance);
        let is_off = Config { gpu_temp_max: 0, ..c };
        assert_eq!(s(&is_off, &hot(99), 0.0), Choice::Balance);
    }

    #[test]
    fn expired_limits_and_status_bar() {
        assert!(lim(99.0).valid_items(100).five_hours.is_none());
        assert!(lim(99.0).valid_items(99).five_hours.is_some());
        let mut l = lim(10.0);
        let v = serde_json::json!({"rate_limits": {"seven_day": {"used_percentage": 41.2, "resets_at": 500}}});
        assert!(l.absorb_status_bar(&v, 1));
        assert_eq!(l.five_hours.unwrap().percent, 10.0);
        assert_eq!(l.week.unwrap().percent, 41.2);
        assert!(!Limits::default().absorb_status_bar(&serde_json::json!({}), 1));
    }
}
