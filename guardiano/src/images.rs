//! Genera un'immagine con sd-cli di stable-diffusion.cpp: un comando per ogni immagine,
//! senza porte di rete. Non convive con il modello di testo nella memoria video, quindi prima lo spegne.
use crate::config::{self, Config, Preference};
use crate::catalog::{Model, Category};
use crate::measures::{Measures, Meter};
use crate::{decision, drafts, hardware, model, model_files, engine, paths, log_store, scores};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Su una RX 6800 un'immagine 1024x1024 richiede circa un minuto, una 1536x1536 almeno cinque.
const MAX_DURATION: Duration = Duration::from_secs(1800);
const SIDE: std::ops::RangeInclusive<u32> = 256..=2048;
/// Oltre, la memoria per il calcolo supera quella di una scheda da 16 GB: cresce con il quadrato dei pixel.
const MAX_PIXELS: u32 = 1536 * 1536;
/// Fin qui il calcolo sta intero nella memoria video. Chi modifica un'immagine si ferma qui,
/// perché anche quella di partenza occupa posto.
const NORMAL_PIXELS: u32 = 1024 * 1024;

#[derive(Debug, Deserialize)]
pub struct TaskRequest {
    #[serde(rename = "compito")]
    pub task: String,
    pub file: String,
    #[serde(rename = "larghezza")]
    #[serde(default = "side")]
    pub width: u32,
    #[serde(rename = "altezza")]
    #[serde(default = "side")]
    pub height: u32,
    #[serde(rename = "seme")]
    pub seed: Option<u32>,
    #[serde(rename = "sovrascrivi")]
    #[serde(default)]
    pub overwrite: bool,
    /// Nome o file, se l'elenco ne ha più di uno.
    #[serde(rename = "modello")]
    #[serde(default)]
    pub model: String,
    /// L'immagine da modificare, o quelle a cui somigliare. Senza, si parte solo dalla descrizione.
    #[serde(skip)]
    pub starting_images: Vec<Vec<u8>>,
}

fn side() -> u32 {
    1024
}

impl TaskRequest {
    pub fn verify(&self) -> Result<(), String> {
        if !self.file.to_lowercase().ends_with(".png") {
            return Err("Le immagini si salvano in un file .png.".into());
        }
        if [self.width, self.height].iter().any(|l| !SIDE.contains(l) || l % 16 != 0) {
            return Err("Larghezza e altezza vanno da 256 a 2048 e sono multipli di 16.".into());
        }
        if self.pixel() > MAX_PIXELS {
            return Err("Immagine troppo grande: al massimo i pixel di una 1536x1536.".into());
        }
        if !self.starting_images.is_empty() && self.pixel() > NORMAL_PIXELS {
            return Err("Per modificare un'immagine scegli una risoluzione fino a 1024x1024: di più non sta nella memoria video.".into());
        }
        Ok(())
    }

    fn pixel(&self) -> u32 {
        self.width * self.height
    }
}

/// Che cosa riceve davvero il modello, da mostrare a chi ha chiesto l'immagine.
#[derive(Clone, Serialize)]
pub struct Sent {
    #[serde(rename = "modello")]
    pub model: String,
    #[serde(rename = "testo")]
    pub text: String,
}

fn model_for<'a>(c: &'a Config, a: &TaskRequest) -> Result<&'a Model, String> {
    let default_value = c.for_images().ok_or("Nessun modello per le immagini installato.")?;
    if a.model.is_empty() { Ok(default_value) } else { c.choose(&a.model, Category::Images) }
}

pub fn sent(c: &Config, a: &TaskRequest) -> Result<Sent, String> {
    model_for(c, a).map(|m| Sent { model: m.name.clone(), text: m.prompt(&a.task, !a.starting_images.is_empty()) })
}

/// Chi nelle prove ha zero nelle modifiche non le riceve: rovinerebbe l'immagine.
pub fn check_editor(m: &Model) -> Result<(), String> {
    if scores::can_edit(&m.file) { Ok(()) } else { Err(format!("{} non sa modificare le immagini: scegline un altro.", m.name)) }
}

pub fn installed(c: &Config) -> bool {
    c.for_images().is_some()
}

/// Perché adesso non si può generare. Serve quasi tutta la scheda video, quindi con un
/// gioco aperto l'immagine aspetta anche se i testi possono usare il modello leggero.
pub fn ready(c: &Config) -> Result<(), String> {
    if c.preference == Preference::Cloud {
        return Err("hai scelto Solo cloud".into());
    }
    engine::no_generator()?;
    let is_on = model::ready(c).is_ok();
    if is_on && engine::loaded().is_none() {
        return Err("è acceso un modello avviato da un altro programma".into());
    }
    let mut l = hardware::read_average();
    engine::complete(&mut l, is_on);
    let mut m = decision::strain(c, &l);
    m.extend(decision::graphics(c, &l));
    if m.is_empty() { Ok(()) } else { Err(m.join("; ")) }
}

static STEP: Mutex<String> = Mutex::new(String::new());
/// Quando è finito ogni passo dell'immagine in corso, e quanti sono in tutto.
static TIMELINE: Mutex<(u32, Vec<(u32, Instant)>)> = Mutex::new((0, vec![]));

fn with_timeline<T>(f: impl FnOnce(&mut (u32, Vec<(u32, Instant)>)) -> T) -> T {
    f(&mut TIMELINE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Conta solo la prima barra: dopo ne possono arrivare altre, per esempio quella del vae a riquadri.
fn mark_step(n: u32, m: u32) {
    with_timeline(|t| {
        if t.1.is_empty() {
            t.0 = m;
        }
        if n > 0 && t.0 == m && t.1.last().is_none_or(|x| x.0 < n) {
            t.1.push((n, Instant::now()));
        }
    });
}

/// Per la plancia, durante la generazione.
pub fn progress() -> String {
    STEP.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn mark_now(t: String) {
    *STEP.lock().unwrap_or_else(|e| e.into_inner()) = t;
}

/// La barra dei passi, per esempio "|===>   |  3/16 - 3.92s/it". Quella del caricamento
/// ha la stessa forma, ma misura i GB al secondo.
fn step(text: &str) -> Option<(u32, u32)> {
    let line_text = text.rsplit(['\r', '\n']).find(|r| r.contains("s/it") || r.contains("it/s"))?;
    let (n, m) = line_text.rsplit('|').next()?.split('-').next()?.trim().split_once('/')?;
    Some((n.trim().parse().ok()?, m.trim().parse().ok()?))
}

/// Legge man mano, senza aspettare la fine della riga: la barra non va mai a capo.
fn listen(mut from_pos: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let (mut queue, mut b) = (String::new(), [0; 4096]);
        while let Ok(n) = from_pos.read(&mut b) {
            if n == 0 {
                break;
            }
            queue += &String::from_utf8_lossy(&b[..n]);
            if let Some((n, m)) = step(&queue) {
                mark_step(n, m);
                mark_now(format!("passo {n} di {m}"));
            }
            // Bastano le ultime righe.
            if queue.len() > 8000 {
                let from_pos = (queue.len() - 4000..queue.len()).find(|i| queue.is_char_boundary(*i)).unwrap_or(0);
                queue.drain(..from_pos);
            }
        }
        queue
    })
}

/// A turno già preso. Salva l'immagine nel file richiesto.
pub fn generate(c: &Config, a: &TaskRequest, cancel: &AtomicBool) -> Result<String, String> {
    a.verify()?;
    let final_path = paths::verify(&a.file, &c.for_writing(), "la scrittura")?;
    if final_path.exists() && !a.overwrite {
        return Err(format!("Il file esiste già: {}", paths::show(&final_path)));
    }
    let seed = seed(a);
    let seconds = noted(a, || {
        let payload = create_new_item(c, a, seed, cancel)?.0;
        // Ricontrolla: durante la generazione le cartelle possono essere cambiate.
        let final_path = paths::verify(&a.file, &c.for_writing(), "la scrittura")?;
        if let Some(p) = final_path.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        fs::write(&final_path, &payload).map_err(|e| format!("Non riesco a scrivere {}: {e}", paths::show(&final_path)))?;
        drafts::record(c, &final_path, &payload, true);
        Ok(())
    })?
    .1;
    Ok(format!(
        "Salvata {}: {}x{}, seme {seed}, {seconds:.0} s. Guardala prima di usarla.",
        paths::show(&final_path),
        a.width,
        a.height
    ))
}

/// A turno già preso. L'immagine resta in memoria: chi la chiede decide se salvarla.
pub fn in_memory(c: &Config, a: &TaskRequest, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    measured(c, a, cancel).map(|(payload, _)| payload)
}

/// Come `in_memory`, con le misure prese durante il lavoro.
pub fn measured(c: &Config, a: &TaskRequest, cancel: &AtomicBool) -> Result<(Vec<u8>, Measures), String> {
    a.verify()?;
    noted(a, || create_new_item(c, a, seed(a), cancel)).map(|(r, _)| r)
}

/// Segna nel diario esito e durata, che restituisce in secondi.
fn noted<T>(a: &TaskRequest, f: impl FnOnce() -> Result<T, String>) -> Result<(T, f64), String> {
    let started = Instant::now();
    let r = f();
    let seconds = started.elapsed().as_secs_f64();
    log_store::note_image(r.is_ok(), seconds, &format!("{}x{}", a.width, a.height));
    r.map(|t| (t, seconds))
}

fn seed(a: &TaskRequest) -> u32 {
    a.seed.map_or_else(random_seed, |s| s & 0x7fff_ffff)
}

pub fn random_seed() -> u32 {
    let mut b = [0; 4];
    let _ = getrandom::fill(&mut b);
    u32::from_le_bytes(b) & 0x7fff_ffff
}

/// sd-cli legge e scrive solo file: quelli provvisori spariscono subito dopo.
fn create_new_item(c: &Config, a: &TaskRequest, seed: u32, cancel: &AtomicBool) -> Result<(Vec<u8>, Measures), String> {
    let model = model_for(c, a)?;
    if !a.starting_images.is_empty() {
        check_editor(model)?;
    }
    engine::turn_off();
    let home = config::folder();
    let file = TempFiles { request: home.join("immagine.txt"), starting_images: (0..a.starting_images.len()).map(|i| home.join(format!("immagine-prima-{i}.png"))).collect(), output_text: home.join("immagine.png") };
    file.remove_item();
    // Il testo passa da un file: virgolette e accenti arrivano intatti.
    fs::write(&file.request, model.prompt(&a.task, !a.starting_images.is_empty())).map_err(|e| e.to_string())?;
    for (f, payload) in file.starting_images.iter().zip(&a.starting_images) {
        fs::write(f, payload).map_err(|e| e.to_string())?;
    }
    with_timeline(|t| *t = (0, vec![]));
    mark_now("caricamento del modello".into());
    let outcome = execute(c, model, a, seed, &file, cancel);
    mark_now(String::new());
    let measures = outcome?;
    let payload = fs::read(&file.output_text).map_err(|e| format!("Immagine non leggibile: {e}"))?;
    Ok((payload, measures))
}

/// Se il programma è stato chiuso di colpo i file provvisori sono rimasti sul disco: contengono
/// la descrizione e l'immagine. Con il turno in mano nessuno li sta usando.
pub fn clean_leftovers() {
    let is_ours = |n: &str| matches!(n, "immagine.txt" | "immagine.png") || (n.starts_with("immagine-prima-") && n.ends_with(".png"));
    let found: Vec<PathBuf> = fs::read_dir(config::folder())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.file_name().to_str().is_some_and(is_ours))
        .map(|f| f.path())
        .collect();
    if !found.is_empty()
        && let Ok(Some(_turn)) = model::take_turn()
    {
        for f in found {
            let _ = fs::remove_file(f);
        }
    }
}

/// Spariscono comunque vada, anche se la generazione non riesce.
struct TempFiles {
    request: PathBuf,
    starting_images: Vec<PathBuf>,
    output_text: PathBuf,
}

impl TempFiles {
    fn remove_item(&self) {
        for f in self.starting_images.iter().chain([&self.request, &self.output_text]) {
            let _ = fs::remove_file(f);
        }
    }
}

impl Drop for TempFiles {
    fn drop(&mut self) {
        self.remove_item();
    }
}

/// In GB, lasciando mezzo GB agli altri programmi. A modello di testo già spento.
fn vram_to_use(total_mb: u32, used_mb: u32) -> Option<String> {
    let mb = total_mb.checked_sub(used_mb + 512).filter(|m| *m >= 4096)?;
    Some(format!("{:.1}", f64::from(mb) / 1024.0))
}

/// Il modello e il suo calcolo riempiono la scheda. Il calcolo cresce con i pixel: a 1024x1024
/// un modello da 9 GB ne ha chiesti 4,4, più ciò che sd-cli tiene pronto per la fase dopo.
fn is_tight(weight: u64, pixels: u32, usable_gb: &str) -> bool {
    let work = 6.0 * f64::from(pixels) / f64::from(1024 * 1024);
    usable_gb.parse::<f64>().is_ok_and(|gb| weight as f64 / f64::from(1 << 30) + work > gb)
}

/// Con quale opzione sd-cli vuole il lettore delle descrizioni: lo dice il contenuto del file.
fn encoder_option(file: &str) -> &'static str {
    let is_t5 = model_files::inspect(Path::new(file)).is_some_and(|c| c.kind == model_files::Kind::T5);
    if is_t5 { "--t5xxl" } else { "--llm" }
}

fn execute(
    c: &Config,
    m: &Model,
    a: &TaskRequest,
    seed: u32,
    file: &TempFiles,
    cancel: &AtomicBool,
) -> Result<Measures, String> {
    let mut command = Command::new(&c.image_program);
    // Senza file a parte il modello contiene già tutto.
    let full = m.encoder.is_empty() && m.vae.is_empty();
    command.args([if full { "-m" } else { "--diffusion-model" }, &m.file]);
    for (option_flag, file) in [(encoder_option(&m.encoder), &m.encoder), ("--vae", &m.vae), ("--tokenizer", &m.tokenizer)] {
        if !file.is_empty() {
            command.args([option_flag, file]);
        }
    }
    if let Some(folder) = m.loras.first().and_then(|l| Path::new(&l.file).parent()) {
        command.arg("--lora-model-dir").arg(folder);
    }
    for f in &file.starting_images {
        command.arg("--ref-image").arg(f);
    }
    if !a.starting_images.is_empty() && !m.vision.is_empty() {
        command.args(["--llm_vision", &m.vision]);
    }
    if !m.sequence.is_empty() {
        command.args(["--sigmas", &m.sequence]);
    }
    let l = hardware::read_current();
    let usable = l.total_vram_mb.zip(l.used_vram_mb).and_then(|(t, u)| vram_to_use(t, u));
    let is_large = a.pixel() > NORMAL_PIXELS;
    let weight = fs::metadata(&m.file).map_or(0, |f| f.len());
    let segmented = is_large || usable.as_deref().is_some_and(|gb| is_tight(weight, a.pixel(), gb));
    if segmented {
        // A pezzi e dentro la memoria video libera: se finisce nella RAM diventa lentissimo.
        command.args(["--segmented-compute", "on"]);
        if let Some(gb) = &usable {
            command.args(["--max-vram", gb]);
        }
    }
    if is_large {
        command.args(["--vae-tiling", "--vae-tile-size", "1024x1024"]);
    }
    command
        .arg("--prompt-file")
        .arg(&file.request)
        .arg("-o")
        .arg(&file.output_text)
        // La descrizione non finisce dentro il file dell'immagine.
        .args(["--disable-image-metadata", "--cfg-scale", &m.guidance.to_string(), "--sampling-method", "euler"])
        .args(["--steps", &m.steps.to_string(), "-s", &seed.to_string()])
        .args(["-W", &a.width.to_string(), "-H", &a.height.to_string()])
        .current_dir(config::folder())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = engine::start_with_cap(&mut command, m.ram_gb)?;
    let mut meter = Meter::start(child.id(), &l);
    let outputs = (child.stdout.take().map(listen), child.stderr.take().map(listen));
    let (started, mut check) = (Instant::now(), Instant::now());
    let outcome = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s.success()),
            Ok(None) => {}
            Err(e) => break Err(e.to_string()),
        }
        if cancel.load(Ordering::Relaxed) {
            break Err("FERMATO (annullato): richiesta annullata.".into());
        }
        if started.elapsed() > MAX_DURATION {
            break Err(format!("FERMATO (tempo): superati {} secondi.", MAX_DURATION.as_secs()));
        }
        if check.elapsed() >= Duration::from_secs(2) {
            check = Instant::now();
            let thresholds = config::read_current().unwrap_or_else(|_| c.clone());
            if thresholds.preference == Preference::Cloud {
                break Err("FERMATO (utente): scelto Solo cloud nella plancia.".into());
            }
            let p = decision::dangers(&thresholds, &hardware::read_current(), 0);
            if !p.is_empty() {
                break Err(format!("FERMATO (hardware): {}.", p.join("; ")));
            }
        }
        meter.tick(hardware::read_current);
        std::thread::sleep(Duration::from_millis(100));
    };
    if outcome.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let (total_steps, timeline) = with_timeline(|t| t.clone());
    let measures = meter.finish(&timeline);
    let texts: Vec<String> = [outputs.0, outputs.1].into_iter().flatten().filter_map(|u| u.join().ok()).collect();
    if !outcome? || !file.output_text.is_file() {
        let text = texts.join("\n");
        let rows: Vec<&str> = text.split(['\r', '\n']).filter(|r| !r.trim().is_empty() && !r.contains("|=")).collect();
        let help = if a.starting_images.is_empty() || !m.vision.is_empty() {
            ""
        } else {
            " Forse questo modello non sa modificare le immagini, o gli serve il file Visione: si indica nella sua scheda."
        };
        return Err(format!("Generazione non riuscita.{help}\n{}", rows[rows.len().saturating_sub(5)..].join("\n")));
    }
    let bytes: u64 = [&m.file, &m.encoder, &m.vae].into_iter().chain(m.loras.iter().map(|l| &l.file)).filter_map(|f| fs::metadata(f).ok()).map(|f| f.len()).sum();
    Ok(Measures {
        steps: if total_steps > 0 { total_steps } else { m.steps },
        ram_cap_gb: m.ram_gb,
        disk_gb: bytes as f64 / f64::from(1 << 30),
        segmented,
        ..measures
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heavy_model_works_in_pieces() {
        let gb = |n: f64| (n * f64::from(1 << 30)) as u64;
        assert!(is_tight(gb(9.1), 1024 * 1024, "14.5"));
        assert!(!is_tight(gb(9.1), 512 * 512, "13.5") && !is_tight(gb(4.1), 1024 * 1024, "13.5"));
    }

    #[test]
    fn the_encoder_goes_to_its_option() {
        let f = std::env::temp_dir().join(format!("lettore-{}.gguf", std::process::id()));
        for (architecture, expected) in [("t5encoder", "--t5xxl"), ("qwen3vl", "--llm")] {
            fs::write(&f, model_files::tests::gguf(architecture, 4096, &[])).unwrap();
            assert_eq!(encoder_option(&f.display().to_string()), expected);
        }
        fs::remove_file(&f).unwrap();
        assert_eq!(encoder_option("/non/esiste.gguf"), "--llm");
    }

    #[test]
    fn reads_the_steps_bar() {
        let weights = "[I] loading\r  |#####     | 163/193 -   3.81GB/s\u{1b}[K";
        assert_eq!(step(weights), None);
        assert_eq!(step(&format!("{weights}\r  |===>      |  3/16 -   3.92s/it - ETA 00:58\u{1b}[K")), Some((3, 16)));
        assert_eq!(step("|==========| 16/16 - 1.20it/s\u{1b}[K\n[I] sample completed"), Some((16, 16)));
    }

    #[test]
    fn allowed_sizes() {
        let r = |file: &str, l: u32| serde_json::from_value::<TaskRequest>(serde_json::json!({"compito": "x", "file": file, "larghezza": l})).unwrap().verify();
        assert!(r("a.PNG", 512).is_ok());
        assert!(r("a.jpg", 512).is_err());
        for l in [0, 250, 520, 2064] {
            assert!(r("a.png", l).is_err(), "{l}");
        }
        let measure = |width, height, starting_images: &str| {
            TaskRequest { task: "x".into(), file: "a.png".into(), width, height, seed: None, overwrite: false, model: String::new(), starting_images: starting_images.bytes().map(|b| vec![b]).collect() }.verify()
        };
        assert!(measure(2048, 1152, "").is_ok());
        assert!(measure(1536, 1552, "").is_err());
        assert!(measure(1360, 768, "x").is_ok());
        assert!(measure(1040, 1024, "x").is_err());
    }

    #[test]
    fn video_memory_to_use() {
        assert_eq!(vram_to_use(16368, 2600).as_deref(), Some("12.9"));
        assert_eq!(vram_to_use(16368, 13000), None);
        assert_eq!(vram_to_use(4096, 5000), None);
    }
}
