//! Avvia, cambia e ferma llama-server. Il modello grande serve nell'uso normale,
//! quello leggero mentre l'utente gioca o usa programmi grafici.
//! Cambia solo tra un compito e l'altro e ferma solo i processi avviati da qui.
use crate::config::{self, Config};
use crate::decision::{self, Decision, Level};
use crate::catalog::{Model, Category};
use crate::hardware::{self, Readings};
use crate::usage_level::{self, Usage};
use crate::{limits, model};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

const MAX_STARTUP: Duration = Duration::from_secs(180);
const CHECK: Duration = Duration::from_secs(5);
/// Quanto può crescere la memoria video del modello dopo l'avvio, in MB: oltre, è di altri programmi.
const MAX_GROWTH: u32 = 1024;

/// Il processo avviato dal Guardiano. Numero, nascita e programma insieme lo riconoscono
/// anche se Windows riusa il numero per un altro.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct EngineProcess {
    pid: u32,
    #[serde(rename = "nato")]
    born_at: u64,
    #[serde(rename = "programma")]
    program: String,
    /// Il file del modello.
    #[serde(rename = "modello")]
    #[serde(default)]
    model: String,
    /// Tutto ciò che, se cambia nella plancia, richiede un nuovo avvio.
    #[serde(rename = "avvio")]
    startup: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct EngineMemory {
    #[serde(rename = "processo")]
    process_info: Option<EngineProcess>,
    /// Memoria video occupata dal modello caricato, misurata all'avvio e dopo ogni compito.
    vram_mb: Option<u32>,
    /// Quella già usata dagli altri programmi prima dell'avvio e quella del modello appena avviato.
    #[serde(rename = "vram_prima_mb")]
    vram_before_mb: Option<u32>,
    #[serde(rename = "vram_avvio_mb")]
    startup_vram_mb: Option<u32>,
    #[serde(rename = "vram_normale_mb")]
    normal_vram_mb: Option<u32>,
    #[serde(rename = "ultimo_uso")]
    last_use: u64,
    #[serde(rename = "ultima_grafica")]
    last_graphics: u64,
}

fn file() -> std::path::PathBuf {
    config::folder().join("motore.json")
}

fn read_current() -> EngineMemory {
    fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_current(m: &EngineMemory) {
    if let Ok(t) = serde_json::to_string(m) {
        let _ = config::write_whole(&file(), &t);
    }
}

/// Il Guardiano avvia i modelli solo se l'utente ha indicato programma e modello.
pub fn managed(c: &Config) -> bool {
    !c.llama_server.is_empty() && !c.for_level(Level::Standard).is_empty()
}

/// Esegue `f` sul processo, solo se è ancora quello avviato dal Guardiano.
fn with_process<T>(p: &EngineProcess, f: impl FnOnce(&sysinfo::Process) -> T) -> Option<T> {
    let mut s = System::new().ok()?;
    let pid = Pid::from_u32(p.pid);
    let what = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always);
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, what);
    let alive_at = s.process(pid)?;
    let same = alive_at.start_time() == p.born_at
        && alive_at.exe().is_some_and(|e| e.to_string_lossy() == p.program.as_str())
        && !matches!(alive_at.status(), ProcessStatus::Zombie | ProcessStatus::Dead);
    same.then(|| f(alive_at))
}

/// Finché compare nell'elenco dei processi. Windows lo tiene lì per qualche decimo di secondo
/// mentre lo chiude, senza più dirne il programma: `with_process` lo darebbe già per finito.
fn present(p: &EngineProcess) -> bool {
    let Ok(mut s) = System::new() else { return false };
    let pid = Pid::from_u32(p.pid);
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, ProcessRefreshKind::nothing());
    s.process(pid).is_some_and(|v| {
        [0, p.born_at].contains(&v.start_time()) && !matches!(v.status(), ProcessStatus::Zombie | ProcessStatus::Dead)
    })
}

fn executing(m: &EngineMemory) -> Option<&EngineProcess> {
    m.process_info.as_ref().filter(|p| with_process(p, |_| ()).is_some())
}

/// Il file del modello caricato, se lo ha avviato il Guardiano.
pub fn loaded() -> Option<String> {
    executing(&read_current()).map(|p| p.model.clone())
}

pub fn normal_vram() -> Option<u32> {
    read_current().normal_vram_mb
}

/// Completa le letture con la memoria video usata dagli altri programmi.
/// Se il modello lo ha avviato qualcun altro non si può sapere quanta sia sua.
pub fn complete(l: &mut Readings, other_server: bool) {
    let m = read_current();
    let ours = match executing(&m) {
        Some(_) => m.vram_mb,
        None if other_server => None,
        None => Some(0),
    };
    l.others_vram_mb = l.used_vram_mb.zip(ours).map(|(whole, n)| whole.saturating_sub(n));
}

fn stop(m: &mut EngineMemory) {
    if let Some(p) = m.process_info.take() {
        with_process(&p, |v| v.kill());
        let started = Instant::now();
        while present(&p) && started.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(100));
        }
        m.vram_mb = None;
        write_current(m);
    }
}

fn arguments(c: &Config, model: &str, port_number: u16) -> Vec<String> {
    let (port_number, context) = (port_number.to_string(), c.context.to_string());
    [
        "-m", model,
        "--host", "127.0.0.1", "--port", &port_number,
        // Niente pagina web, niente download, nessuna richiesta dalle pagine aperte nel browser.
        "--no-ui", "--offline", "--cors-origins", "localhost",
        "-c", &context, "--parallel", "1", "-fa", "on", "--jinja", "--fit", "off",
        "--cache-ram", "0", "-ngl", "99", "--load-mode", "mmap", "--lazy-mode", "on",
    ]
    .map(String::from)
    .to_vec()
}

/// Tetto alla RAM: Windows non ne concede di più al processo. Non servono permessi.
#[cfg(windows)]
fn limit_ram(child: &std::process::Child, gb: f64) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Memory::{
        QUOTA_LIMITS_HARDWS_MAX_ENABLE, QUOTA_LIMITS_HARDWS_MIN_DISABLE, SetProcessWorkingSetSizeEx,
    };
    let maximum = (gb * 1_073_741_824.0) as usize;
    let mode = QUOTA_LIMITS_HARDWS_MIN_DISABLE | QUOTA_LIMITS_HARDWS_MAX_ENABLE;
    // SAFETY: il processo appartiene a `figlio`, che resta vivo per tutta la chiamata.
    if unsafe { SetProcessWorkingSetSizeEx(child.as_raw_handle(), 1 << 20, maximum, mode) } == 0 {
        return Err(format!("Tetto di RAM non applicato: {}", std::io::Error::last_os_error()));
    }
    Ok(())
}

#[cfg(not(windows))]
fn limit_ram(_child: &std::process::Child, _gb: f64) -> Result<(), String> {
    Ok(())
}

/// Avvia un programma senza finestra e con un tetto di RAM.
pub fn start_with_cap(command: &mut Command, gb: f64) -> Result<std::process::Child, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn().map_err(|e| format!("Non riesco ad avviare il modello: {e}"))?;
    if let Err(e) = limit_ram(&child, gb) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    Ok(child)
}

fn last_lines() -> String {
    let t = fs::read(config::folder().join("motore.log")).unwrap_or_default();
    let t = String::from_utf8_lossy(&t);
    let rows: Vec<&str> = t.lines().rev().take(5).collect();
    rows.into_iter().rev().collect::<Vec<_>>().join("\n")
}

fn turn_on(c: &Config, model: &Model, m: &mut EngineMemory, cancel: &AtomicBool) -> Result<(), String> {
    let (_, port_number) = config::local_address(&c.address)?;
    let startup = arguments(c, &model.file, port_number);
    let before = hardware::read_current().used_vram_mb;
    let log = File::create(config::folder().join("motore.log")).map_err(|e| e.to_string())?;
    let errors = log.try_clone().map_err(|e| e.to_string())?;
    let mut command = Command::new(&c.llama_server);
    command.args(&startup).stdin(Stdio::null()).stdout(log).stderr(errors).current_dir(config::folder());
    let mut child = start_with_cap(&mut command, model.ram_gb)?;
    let mut s = System::new().map_err(|e| e.to_string())?;
    let pid = Pid::from_u32(child.id());
    let what = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always);
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, what);
    m.process_info = s.process(pid).and_then(|p| {
        let program = p.exe()?.to_string_lossy().into_owned();
        Some(EngineProcess { pid: child.id(), born_at: p.start_time(), program, model: model.file.clone(), startup })
    });
    write_current(m);

    let started = Instant::now();
    let outcome = loop {
        if m.process_info.is_none() || !matches!(child.try_wait(), Ok(None)) {
            break Err(format!("llama-server si è chiuso subito.\n{}", last_lines()));
        }
        if cancel.load(Ordering::Relaxed) {
            break Err("Avvio annullato.".into());
        }
        if model::ready(c).is_ok() {
            break Ok(());
        }
        if started.elapsed() > MAX_STARTUP {
            break Err(format!("llama-server non risponde dopo {} secondi.", MAX_STARTUP.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    if outcome.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        m.process_info = None;
        write_current(m);
        return outcome;
    }
    // Raccoglie l'uscita del processo quando finirà.
    std::thread::spawn(move || child.wait());
    m.vram_mb = hardware::read_current().used_vram_mb.zip(before).map(|(after, before)| after.saturating_sub(before));
    m.vram_before_mb = before;
    m.startup_vram_mb = m.vram_mb;
    if model.file == c.normal_model && m.vram_mb.is_some() {
        m.normal_vram_mb = m.vram_mb;
    }
    m.last_use = limits::unix_now();
    write_current(m);
    Ok(())
}

/// Dopo un gioco si resta sul leggero per un po', così chi entra ed esce non causa cambi continui.
fn suitable_level(wanted: Level, last_graphics: u64, time_now: u64, wait_min: u32, light_ready: bool) -> Level {
    let recent = time_now.saturating_sub(last_graphics) < u64::from(wait_min) * 60;
    if wanted == Level::Standard && recent && light_ready { Level::Light } else { wanted }
}

/// A turno preso: un generatore di immagini aperto da un altro programma riempirebbe la scheda video.
pub fn no_generator() -> Result<(), String> {
    // Le prove girano insieme e ognuna ha il suo finto sd-cli.
    if std::env::var_os("GUARDIANO_IGNORA_GENERATORI").is_some() {
        return Ok(());
    }
    let mut s = System::new().map_err(|e| e.to_string())?;
    s.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let is_open = s.processes().values().any(|p| {
        p.name().to_string_lossy().to_lowercase().starts_with("sd-cli") && !matches!(p.status(), ProcessStatus::Zombie | ProcessStatus::Dead)
    });
    if is_open { Err("Un altro programma sta creando un'immagine".into()) } else { Ok(()) }
}

/// Modello e uso del PC del prossimo compito, contando anche l'attesa dopo un gioco.
pub fn next_level(c: &Config, d: &Decision) -> (Level, Usage) {
    let level = suitable_level(d.level, read_current().last_graphics, limits::unix_now(), c.switch_wait_min, decision::use_light(c));
    let usage_level = if level == Level::Light && d.usage_level != Usage::Custom { Usage::Light } else { d.usage_level };
    (level, usage_level)
}

/// Da chiamare col turno preso: prepara il modello giusto per il prossimo compito.
/// Restituisce anche la configurazione da usare, con i limiti del livello.
pub fn prepare(c: &Config, d: &Decision, chosen: Option<&Model>, cancel: &AtomicBool) -> Result<(Option<String>, Config), String> {
    if !managed(c) {
        return Ok((None, c.clone()));
    }
    // Il leggero scelto a mano non è un gioco: per tornare indietro non si aspetta.
    if d.level == Level::Light && c.pc_usage != Usage::Light {
        write_current(&EngineMemory { last_graphics: limits::unix_now(), ..read_current() });
    }
    let (level, usage_level) = next_level(c, d);
    let suitable = chosen.filter(|_| level == Level::Standard).or_else(|| c.find_model(c.for_level(level)));
    let suitable = suitable.ok_or("Il modello scelto non è nell'elenco.")?;
    let effective = usage_level::apply(c, usage_level, &suitable.file);
    // Con il server di un altro programma valgono i limiti scritti dall'utente.
    Ok(match use_mode(&effective, suitable, cancel)? {
        Some(f) => (Some(f), effective),
        None => (None, c.clone()),
    })
}

/// Come `prepara`, ma con un modello preciso. Restituisce il file del modello acceso,
/// o niente se il server è di un altro programma.
pub fn use_mode(c: &Config, model: &Model, cancel: &AtomicBool) -> Result<Option<String>, String> {
    if c.llama_server.is_empty() {
        return Ok(None);
    }
    let mut m = read_current();
    let port_number = config::local_address(&c.address)?.1;
    let correct = executing(&m).map(|p| p.model == model.file && p.startup == arguments(c, &model.file, port_number));
    match correct {
        Some(true) if model::ready(c).is_ok() => {}
        // Un server avviato da altri: si usa com'è, senza cambiarlo né fermarlo.
        None if model::ready(c).is_ok() => return Ok(None),
        _ => {
            stop(&mut m);
            turn_on(c, model, &mut m, cancel)?;
        }
    }
    m.last_use = limits::unix_now();
    write_current(&m);
    Ok(Some(model.file.clone()))
}

/// Per la taratura, col turno preso. Restituisce la memoria video occupata.
pub fn turn_on_for_trial(c: &Config, model: &Model, cancel: &AtomicBool) -> Result<Option<u32>, String> {
    let mut m = read_current();
    turn_on(c, model, &mut m, cancel)?;
    Ok(m.vram_mb)
}

/// Le prove con contesti grandi occupano più memoria video: vale quella dell'uso normale.
pub fn mark_vram(main_one: bool, vram_mb: Option<u32>) {
    if main_one && vram_mb.is_some() {
        write_current(&EngineMemory { normal_vram_mb: vram_mb, ..read_current() });
    }
}

/// Col turno preso.
pub fn turn_off() {
    stop(&mut read_current());
}

/// Segna la fine di un compito: da qui si conta l'inattività.
pub fn used_one(c: &Config) {
    let mut m = read_current();
    m.last_use = limits::unix_now();
    if executing(&m).is_some() {
        m.vram_mb = grown(&m, hardware::read_current().used_vram_mb);
        if m.process_info.as_ref().is_some_and(|p| p.model == c.normal_model) && m.vram_mb.is_some() {
            m.normal_vram_mb = m.vram_mb;
        }
    }
    write_current(&m);
}

/// Il modello prende altra memoria video durante i primi compiti. Senza contarla sembrerebbe
/// di altri programmi, e il Guardiano passerebbe al modello leggero come per un gioco.
fn grown(m: &EngineMemory, used: Option<u32>) -> Option<u32> {
    let (Some(time_now), Some(used), Some(before), Some(startup)) = (m.vram_mb, used, m.vram_before_mb, m.startup_vram_mb) else {
        return m.vram_mb;
    };
    Some(used.saturating_sub(before).min(startup + MAX_GROWTH).max(time_now))
}

/// Libera la memoria video quando il modello non serve o quando inizia un gioco.
fn to_stop(c: &Config, m: &EngineMemory, graphics: bool, time_now: u64) -> bool {
    let idle = c.turn_off_after_min > 0 && time_now.saturating_sub(m.last_use) >= u64::from(c.turn_off_after_min) * 60;
    let too_large = graphics && m.process_info.as_ref().is_some_and(|p| p.model != c.light_model);
    idle || too_large || c.preference == config::Preference::Cloud || !managed(c)
}

/// Controllo periodico, tra un compito e l'altro.
pub fn watch() {
    let mut signals = 0;
    loop {
        std::thread::sleep(CHECK);
        let Ok(c) = config::read_current() else { continue };
        if executing(&read_current()).is_none() {
            continue;
        }
        let Ok(Some(_turn)) = model::take_turn() else { continue };
        let mut l = hardware::read_current();
        complete(&mut l, false);
        // Due letture di seguito: un picco di un istante non spegne il modello.
        signals = if decision::graphics(&c, &l).is_empty() { 0 } else { signals + 1 };
        let mut m = read_current();
        if signals >= 2 {
            m.last_graphics = limits::unix_now();
            write_current(&m);
        }
        // Al primo segnale si aspetta la conferma: cambierebbe anche il tempo di spegnimento.
        if signals == 1 {
            continue;
        }
        let d = decision::decide(&c, &l, &limits::read_current(), false);
        let c = usage_level::apply(&c, d.usage_level, &loaded().unwrap_or_default());
        if to_stop(&c, &m, signals >= 2, limits::unix_now()) {
            stop(&mut m);
        }
    }
}

/// Alla chiusura dell'ultima sessione di Claude.
pub fn close() {
    // Chi controlla il PC può tenere il turno per più di un istante: rinunciando, il modello
    // resterebbe nella memoria video senza nessuno che lo spenga.
    for _ in 0..100 {
        if let Ok(Some(_turn)) = model::take_turn() {
            return stop(&mut read_current());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Controlli sui percorsi scelti nella plancia. Quelli di prima non si ricontrollano:
/// un file spostato non deve impedire di cambiare il resto.
pub fn verify_paths(c: &Config, before: &Config) -> Result<(), String> {
    let check_now = |p: &str, what: &str, name: fn(&str) -> bool| {
        let f = Path::new(p);
        let n = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let known_ones = before.models.iter().flat_map(|m| [&m.file, &m.encoder, &m.vae, &m.vision, &m.tokenizer].into_iter().chain(m.loras.iter().map(|l| &l.file))).chain([&before.llama_server, &before.image_program]);
        if p.is_empty() || known_ones.into_iter().any(|n| n == p) || (f.is_absolute() && f.is_file() && name(&n)) {
            Ok(())
        } else {
            Err(format!("{what}: serve il percorso completo di un file esistente. Ricevuto: {p}"))
        }
    };
    let gguf = |n: &str| n.ends_with(".gguf");
    check_now(&c.llama_server, "Programma llama-server", |n| n.starts_with("llama-server"))?;
    let weights = |n: &str| n.ends_with(".gguf") || n.ends_with(".safetensors");
    check_now(&c.image_program, "Programma sd-cli", |n| n.starts_with("sd-cli"))?;
    for m in &c.models {
        check_now(&m.file, &m.name, if m.category == Category::Text { gguf } else { weights })?;
        check_now(&m.encoder, "Lettore delle descrizioni", weights)?;
        check_now(&m.vae, "Decodificatore", weights)?;
        check_now(&m.vision, "Visione", weights)?;
        check_now(&m.tokenizer, "Tokenizer", |n| n.ends_with(".json"))?;
        for l in &m.loras {
            check_now(&l.file, "LoRA", weights)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_to_normal_only_after_the_wait() {
        use Level::{Light, Standard};
        assert_eq!(suitable_level(Standard, 0, 10_000, 3, true), Standard);
        assert_eq!(suitable_level(Standard, 9_900, 10_000, 3, true), Light);
        assert_eq!(suitable_level(Standard, 9_800, 10_000, 3, true), Standard);
        assert_eq!(suitable_level(Standard, 9_900, 10_000, 3, false), Standard);
        assert_eq!(suitable_level(Light, 0, 10_000, 3, true), Light);
    }

    #[test]
    fn model_memory_grows_up_to_a_limit() {
        let m = EngineMemory { vram_mb: Some(11734), vram_before_mb: Some(2511), startup_vram_mb: Some(11734), ..EngineMemory::default() };
        assert_eq!(grown(&m, Some(14834)), Some(12323));
        // Un gioco aperto durante il compito resta in gran parte memoria di altri.
        assert_eq!(grown(&m, Some(16300)), Some(12758));
        // Se gli altri programmi si chiudono, quella del modello non cala.
        assert_eq!(grown(&m, Some(13000)), Some(11734));
        assert_eq!(grown(&m, None), Some(11734));
        // Un modello avviato dalla versione precedente non ha la misura di partenza.
        assert_eq!(grown(&EngineMemory { vram_before_mb: None, ..m }, Some(14834)), Some(11734));
    }

    #[test]
    fn stops_if_not_needed() {
        let c = Config { llama_server: "x".into(), normal_model: "n".into(), light_model: "l".into(), ..Config::default() };
        let m = |model: &str| EngineMemory {
            process_info: Some(EngineProcess { pid: 1, born_at: 1, program: String::new(), model: model.into(), startup: vec![] }),
            last_use: 1000,
            ..EngineMemory::default()
        };
        let (n, l) = (m("n"), m("l"));
        assert!(!to_stop(&c, &n, false, 1010));
        assert!(to_stop(&c, &n, true, 1010));
        assert!(!to_stop(&c, &l, true, 1010));
        assert!(to_stop(&c, &l, false, 1000 + 600));
        assert!(!to_stop(&Config { turn_off_after_min: 0, ..c.clone() }, &l, false, 999_999));
        assert!(to_stop(&Config { preference: config::Preference::Cloud, ..c }, &n, false, 1010));
    }

    #[test]
    fn another_process_is_not_touched() {
        let io = EngineProcess {
            pid: std::process::id(),
            born_at: 1,
            program: "/altro".into(),
            model: String::new(),
            startup: vec![],
        };
        assert!(with_process(&io, |_| ()).is_none());
    }
}
