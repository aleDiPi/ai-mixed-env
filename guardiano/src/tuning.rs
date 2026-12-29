//! Prova un modello con tetti di RAM sempre più bassi e contesti sempre più grandi,
//! e ricava i valori da consigliare. Parte solo dalla plancia o dal comando `taratura`.
use crate::config::{self, Config, Preference};
use crate::decision;
use crate::catalog::{Model, Category};
use crate::model::{self, Outcome, TaskRequest};
use crate::{hardware, limits, engine};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use std::{fs, thread};

const CAPS_GB: [f64; 6] = [10.0, 8.0, 6.0, 4.0, 3.0, 2.0];
const CONTEXT_SIZES: [u32; 3] = [8192, 16384, 32768];
const TRIAL_TOKENS: u32 = 300;
/// Sotto questa quota della velocità migliore il modello è rallentato.
const MIN_SPEED: f64 = 0.95;
/// Letture dall'SSD accettate, in MB ogni 1000 token.
const MAX_READS: f64 = 500.0;
/// Quota del contesto occupata dal testo di prova.
const FILLER: f64 = 0.6;
/// Memoria video da lasciare libera, in MB.
const RESERVE_VRAM: u32 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    pub ram_gb: f64,
    #[serde(rename = "contesto")]
    pub context: u32,
    #[serde(rename = "token_s")]
    pub tokens_per_s: f64,
    /// MB letti dal disco del modello ogni 1000 token.
    #[serde(rename = "letture_mb")]
    pub reads_mb: Option<f64>,
    pub vram_mb: Option<u32>,
    pub gpu_temp: Option<u32>,
    /// Secondi per leggere la richiesta, prima di cominciare a scrivere.
    #[serde(rename = "attesa_s")]
    pub wait_s: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrialResult {
    pub ram_gb: f64,
    #[serde(rename = "contesto_massimo")]
    pub max_context: u32,
    #[serde(rename = "token_s")]
    pub tokens_per_s: f64,
    #[serde(rename = "letture_mb")]
    pub reads_mb: Option<f64>,
    pub vram_mb: Option<u32>,
    #[serde(rename = "quando")]
    pub when: u64,
    /// All'inizio della prova. Con molta RAM libera Windows vi tiene una copia del modello.
    #[serde(rename = "ram_libera_gb")]
    pub free_ram_gb: Option<f64>,
    /// Dimensione del file: se cambia, il modello non è più quello provato.
    byte: u64,
    #[serde(rename = "prove")]
    tests: Vec<Measurement>,
}

fn state_file() -> PathBuf {
    config::folder().join("taratura.json")
}

fn stop_file() -> PathBuf {
    config::folder().join("taratura.ferma")
}

pub fn results_file() -> PathBuf {
    config::folder().join("modelli-provati.json")
}

fn results() -> BTreeMap<String, TrialResult> {
    fs::read_to_string(results_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn weight(model: &str) -> u64 {
    fs::metadata(model).map_or(0, |m| m.len())
}

pub fn trial_result(model: &str) -> Option<TrialResult> {
    results().remove(model).filter(|r| r.byte == weight(model))
}

fn mark_now(v: Value) {
    let _ = config::write_whole(&state_file(), &v.to_string());
}

/// `in_use` dice se qualcuno ha il turno: senza, una prova rimasta "in corso" è morta a metà.
pub fn state(c: &Config, in_use: bool) -> Value {
    let mut v: Value =
        fs::read_to_string(state_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
    let stop = |v: &Value| limits::unix_now().saturating_sub(v["ora"].as_u64().unwrap_or(0)) > 5;
    if v["in_corso"] == true && !in_use && stop(&v) {
        v = json!({"errore": "La prova si è interrotta."});
    }
    v["risultati"] = c.of_category(Category::Text).filter_map(|m| Some((m.file.clone(), json!(trial_result(&m.file)?)))).collect::<serde_json::Map<_, _>>().into();
    v
}

pub fn stop() -> Result<(), String> {
    fs::write(stop_file(), "").map_err(|e| e.to_string())
}

/// Byte letti dal disco che contiene il modello, da tutti i programmi: Windows non
/// attribuisce al processo le letture dei file mappati in memoria.
fn read_items(model: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    disks
        .iter()
        .filter(|d| model.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.usage().total_read_bytes)
}

fn holds(m: &Measurement, best: f64) -> bool {
    m.tokens_per_s >= best * MIN_SPEED && m.reads_mb.is_none_or(|l| l <= MAX_READS)
}

/// Il tetto più basso, scendendo dal più alto, prima del primo che rallenta.
fn advised_cap(tests: &[Measurement]) -> Option<Measurement> {
    let best = tests.iter().map(|m| m.tokens_per_s).fold(0.0, f64::max);
    tests.iter().take_while(|m| holds(m, best)).last().copied()
}

fn request(context: u32, fill_up: bool) -> TaskRequest {
    // Le cifre valgono un token ciascuna, quindi circa 13 a riga: si riempie il 60% del contesto.
    let rows = if fill_up { context / 22 } else { 0 };
    let context = (0..rows).map(|i| format!("Voce {i}: {}\n", i * 7919 % 9973)).collect();
    TaskRequest {
        task: "Scrivi un racconto lungo e vario su un viaggio in montagna, senza ripeterti.".into(),
        context,
        max_token: Some(TRIAL_TOKENS),
        temperature: Some(0.0),
        ..TaskRequest::default()
    }
}

struct Trial<'a> {
    c: Config,
    model: Model,
    cancel: &'a AtomicBool,
}

impl Trial<'_> {
    fn generate(&self, c: &Config, fill_up: bool) -> Result<Outcome, String> {
        let e = model::generate(c, &request(c.context, fill_up), self.cancel, |_, _| ())?;
        match &e.stopped {
            // La risposta è tagliata di proposito; un testo ripetitivo dà comunque la velocità.
            Some(f) if !["tagliato", "loop", "vuoto"].contains(&f.category) => Err(format!("Prova fermata: {}.", f.text)),
            _ => Ok(e),
        }
    }

    /// Velocità, letture dal disco in MB ogni 1000 token e secondi di attesa.
    fn stopwatch(&self, c: &Config, fill_up: bool) -> Result<(f64, Option<f64>, f64), String> {
        let before = read_items(Path::new(&self.model.file));
        let e = self.generate(c, fill_up)?;
        let after = read_items(Path::new(&self.model.file));
        let tokens_per_s = e.tokens_per_s.filter(|v| *v > 0.0).ok_or("La velocità non è misurabile: risposta troppo breve.")?;
        let token = e.token.max(1) as f64;
        let readings = before.zip(after).map(|(a, b)| b.saturating_sub(a) as f64 / 1_048_576.0 / token * 1000.0);
        Ok((tokens_per_s, readings, (e.seconds - token / tokens_per_s).max(0.0)))
    }

    /// Nessuna misura se il modello non parte con questo contesto.
    fn measure(&self, ram_gb: f64, context: u32) -> Result<Option<Measurement>, String> {
        engine::turn_off();
        thread::sleep(Duration::from_secs(1));
        let mut l = hardware::read_average();
        engine::complete(&mut l, false);
        let mut busy = decision::strain(&self.c, &l);
        busy.extend(decision::graphics(&self.c, &l));
        if !busy.is_empty() {
            return Err(format!("Il PC è in uso, riprova più tardi. {}.", busy.join("; ")));
        }
        let c = Config { context, ..self.c.clone() };
        let model = Model { ram_gb, ..self.model.clone() };
        let fill_up = context > CONTEXT_SIZES[0];
        let vram_mb = match engine::turn_on_for_trial(&c, &model, self.cancel) {
            Err(_) if fill_up && !self.cancel.load(Ordering::Relaxed) => return Ok(None),
            v => v?,
        };
        // La prima risposta carica il modello: si misura la seconda.
        self.generate(&c, false)?;
        let (mut tokens_per_s, mut reads_mb, wait_s) = self.stopwatch(&c, fill_up)?;
        // Le letture possono essere di un altro programma: contano solo se si ripetono.
        if reads_mb.is_some_and(|l| l > MAX_READS) {
            let (v, l, _) = self.stopwatch(&c, fill_up)?;
            tokens_per_s = tokens_per_s.max(v);
            reads_mb = l.zip(reads_mb).map(|(a, b)| a.min(b));
        }
        Ok(Some(Measurement {
            ram_gb,
            context,
            tokens_per_s,
            reads_mb,
            vram_mb,
            gpu_temp: hardware::read_current().gpu_temp,
            wait_s,
        }))
    }

    fn execute(&self) -> Result<TrialResult, String> {
        let free_ram_gb = hardware::read_current().free_ram_gb;
        let free_amount = free_ram_gb.unwrap_or(f64::MAX) - self.c.min_free_ram_gb;
        let caps: Vec<f64> = CAPS_GB.into_iter().filter(|t| *t <= free_amount).collect();
        let total = caps.len() + CONTEXT_SIZES.len() - 1;
        let step = |n: usize, text: String| {
            mark_now(json!({"in_corso": true, "modello": self.model.file, "passo": n, "totale": total, "testo": text, "ora": limits::unix_now()}));
        };
        if caps.is_empty() {
            return Err("Non c'è abbastanza RAM libera per la prova.".into());
        }
        let mut tests = vec![];
        for (i, ram) in caps.iter().enumerate() {
            step(i + 1, format!("tetto di {ram} GB"));
            tests.extend(self.measure(*ram, CONTEXT_SIZES[0])?);
            // Se questo tetto rallenta, quelli più bassi non servono.
            let best = tests.iter().map(|m| m.tokens_per_s).fold(0.0, f64::max);
            if !holds(&tests[i], best) {
                break;
            }
        }
        let chosen = advised_cap(&tests).ok_or_else(|| {
            let readings = tests.first().and_then(|m| m.reads_mb).unwrap_or(0.0);
            format!("Troppe letture dall'SSD: {readings:.0} MB ogni 1000 token. Chiudi i programmi che usano il disco e riprova.")
        })?;
        let mut max_context = CONTEXT_SIZES[0];
        for (i, context) in CONTEXT_SIZES.into_iter().enumerate().skip(1) {
            step(caps.len() + i, format!("contesto di {context} token"));
            let Some(m) = self.measure(chosen.ram_gb, context)? else { break };
            let l = hardware::read_current();
            let fits = l.used_vram_mb.zip(l.total_vram_mb).is_none_or(|(u, t)| u + RESERVE_VRAM <= t);
            tests.push(m);
            // Con il contesto pieno l'attesa cresce: oltre il silenzio massimo il compito verrebbe fermato.
            let in_time = m.wait_s / FILLER < self.c.seconds_without_reply as f64;
            if !fits || !in_time || m.reads_mb.is_some_and(|l| l > MAX_READS) {
                break;
            }
            max_context = context;
        }
        if self.cancel.load(Ordering::Relaxed) {
            return Err("Prova annullata.".into());
        }
        engine::mark_vram(self.model.file == self.c.normal_model, chosen.vram_mb);
        Ok(TrialResult {
            ram_gb: chosen.ram_gb,
            max_context,
            tokens_per_s: chosen.tokens_per_s,
            reads_mb: chosen.reads_mb,
            vram_mb: chosen.vram_mb,
            when: limits::unix_now(),
            free_ram_gb,
            byte: weight(&self.model.file),
            tests,
        })
    }
}

fn trial(which: &str) -> Result<TrialResult, String> {
    let c = config::read_current()?;
    let model = c.choose(which, Category::Text)?.clone();
    if c.llama_server.is_empty() {
        return Err("Prima indica llama-server nella casella Modelli.".into());
    }
    if c.preference == Preference::Cloud {
        return Err("Hai scelto Solo cloud: passa ad Automatico per fare la prova.".into());
    }
    let Some(_turn) = model::wait_for_turn()? else {
        return Err("Un modello locale sta lavorando: riprova quando ha finito.".into());
    };
    if engine::loaded().is_none() && model::ready(&c).is_ok() {
        return Err("È acceso un modello avviato da un altro programma: fermalo e riprova.".into());
    }
    mark_now(json!({"in_corso": true, "testo": "preparazione", "ora": limits::unix_now()}));
    let _ = fs::remove_file(stop_file());
    let cancel = Arc::new(AtomicBool::new(false));
    let a = cancel.clone();
    thread::spawn(move || {
        while !stop_file().exists() {
            thread::sleep(Duration::from_millis(300));
        }
        a.store(true, Ordering::Relaxed);
    });
    let p = Trial { c, model, cancel: &cancel };
    let r = p.execute();
    engine::turn_off();
    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_file(stop_file());
        return Err("Prova annullata.".into());
    }
    let r = r?;
    let mut all_items = results();
    all_items.insert(p.model.file.clone(), r.clone());
    let text = serde_json::to_string_pretty(&all_items).map_err(|e| e.to_string())?;
    config::write_whole(&results_file(), &text).map_err(|e| e.to_string())?;
    Ok(r)
}

pub fn run(which: &str) -> Result<TrialResult, String> {
    let r = trial(which);
    mark_now(match &r {
        Ok(_) => json!({}),
        Err(e) => json!({"errore": e}),
    });
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(ram_gb: f64, tokens_per_s: f64, readings: f64) -> Measurement {
        Measurement { ram_gb, context: 8192, tokens_per_s, reads_mb: Some(readings), vram_mb: None, gpu_temp: None, wait_s: 0.0 }
    }

    #[test]
    fn chooses_the_lowest_cap_that_does_not_slow_down() {
        let t = |p: &[Measurement]| advised_cap(p).map(|m| m.ram_gb);
        assert_eq!(t(&[m(10.0, 47.0, 0.0), m(4.0, 46.5, 70.0), m(2.0, 30.0, 90.0)]), Some(4.0));
        // Troppe letture dall'SSD contano come un rallentamento.
        assert_eq!(t(&[m(10.0, 47.0, 0.0), m(4.0, 47.0, 2000.0), m(2.0, 47.0, 0.0)]), Some(10.0));
        assert_eq!(t(&[m(10.0, 47.0, 0.0), m(2.0, 47.0, 60.0)]), Some(2.0));
        assert_eq!(t(&[]), None);
    }

    #[test]
    fn the_request_fits_in_the_context() {
        for c in CONTEXT_SIZES {
            let r = request(c, true);
            // 13,1 token a riga, misurati con Qwen 4 e Qwen3.5.
            let token = r.context.lines().count() as f64 * 13.1 + f64::from(TRIAL_TOKENS);
            assert!((0.5..0.8).contains(&(token / f64::from(c))), "{c}: {token}");
        }
    }
}
