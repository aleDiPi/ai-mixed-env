//! Consumo del piano Claude. Lo dice Claude Code: con il comando /usage, che non
//! usa token, o con la barra di stato. Altrimenti l'utente lo scrive nella plancia.
//! Il Guardiano non legge le credenziali e non si collega a internet.
use crate::{config, counting};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    #[serde(rename = "percento")]
    pub percent: f64,
    /// Secondi Unix in cui il conteggio riparte.
    #[serde(rename = "azzeramento")]
    pub reset_at: u64,
    #[serde(rename = "letto")]
    pub read_at: u64,
    #[serde(rename = "fonte")]
    pub source: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    #[serde(rename = "cinque_ore")]
    pub five_hours: Option<Window>,
    #[serde(rename = "settimana")]
    pub week: Option<Window>,
    /// Ultima richiesta a Claude Code, in secondi Unix, e perché non è riuscita.
    #[serde(rename = "chiesto")]
    pub asked_at: u64,
    #[serde(rename = "errore")]
    pub error: Option<String>,
}

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Limits {
    /// Dopo l'azzeramento il vecchio valore non vale più.
    pub fn valid_items(mut self, time_now: u64) -> Self {
        for f in [&mut self.five_hours, &mut self.week] {
            if f.as_ref().is_some_and(|f| f.reset_at <= time_now) {
                *f = None;
            }
        }
        self
    }

    /// Aggiorna solo le finestre presenti: ognuna può mancare.
    pub fn absorb_status_bar(&mut self, payload: &Value, time_now: u64) -> bool {
        let mut changed = false;
        for (name, where_to) in [("five_hour", &mut self.five_hours), ("seven_day", &mut self.week)] {
            let f = &payload["rate_limits"][name];
            if let (Some(percent), Some(reset_at)) = (f["used_percentage"].as_f64(), f["resets_at"].as_u64()) {
                *where_to = Some(Window { percent, reset_at, read_at: time_now, source: "Claude Code".into() });
                changed = true;
            }
        }
        changed
    }

    /// Legge la risposta di /usage, con gli orari in UTC.
    fn absorb_usage(&mut self, text: &str, time_now: u64) -> bool {
        let mut changed = false;
        for (started, hours, where_to) in
            [("Current session:", 5, &mut self.five_hours), ("Current week (all models):", 168, &mut self.week)]
        {
            let Some(r) = text.lines().find_map(|l| l.trim().strip_prefix(started)) else { continue };
            let Some(percent) = r.split('%').next().and_then(|p| p.trim().parse::<f64>().ok()) else { continue };
            let reset_at = match r.split_once("resets") {
                Some((_, q)) => date_text(q, time_now),
                // Senza un orario la finestra non è ancora cominciata.
                None => Some(time_now + hours * 3600),
            };
            if let Some(reset_at) = reset_at {
                *where_to = Some(Window { percent, reset_at, read_at: time_now, source: "Claude Code".into() });
                changed = true;
            }
        }
        changed
    }
}

/// Data come "Jan 1, 2027, 9pm (UTC)": anno e giorno possono mancare.
fn date_text(text: &str, time_now: u64) -> Option<u64> {
    let text = text.split_once("(UTC)")?.0.to_lowercase();
    let (mut year, mut month, mut day, mut seconds) = (None, None, None, None);
    for p in text.split(|c: char| !c.is_ascii_alphanumeric() && c != ':').filter(|p| !p.is_empty()) {
        if let Some((t, after)) = p.strip_suffix("am").map(|t| (t, 0)).or(p.strip_suffix("pm").map(|t| (t, 12))) {
            let (o, m) = t.split_once(':').unwrap_or((t, "0"));
            let (o, m) = (o.parse::<u64>().ok()?, m.parse::<u64>().ok()?);
            if !(1..=12).contains(&o) || m > 59 {
                return None;
            }
            seconds = Some((o % 12 + after) * 3600 + m * 60);
        } else if let Ok(n) = p.parse::<u64>() {
            match n {
                1..=31 => day = Some(n),
                2000..=9999 => year = Some(n),
                _ => return None,
            }
        } else if let Some(i) = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]
            .iter()
            .position(|m| p.starts_with(m))
        {
            month = Some(i as u64 + 1);
        }
    }
    let seconds = seconds?;
    // Gli orari sono arrotondati al minuto: uno appena passato è di adesso.
    let future = |t: &u64| t + 3600 > time_now;
    match (month, day) {
        (Some(m), Some(g)) => {
            let likely = 1970 + time_now / 31_556_952;
            year.map_or((likely - 1..=likely + 1).collect(), |a| vec![a])
                .into_iter()
                .map(|a| counting::days(a, m, g) * 86400 + seconds)
                .find(future)
        }
        _ => (0..2).map(|g| (time_now / 86400 + g) * 86400 + seconds).find(future),
    }
}

/// Il programma di Claude Code: quello che ha avviato il Guardiano, quello
/// installato o quello dentro l'app, che cambia cartella a ogni aggiornamento.
fn claude() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("GUARDIANO_CLAUDE") {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let in_the = |d: PathBuf| names.iter().map(|n| d.join(n)).find(|p| p.is_file());
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    parent_dir()
        .filter(|p| p.file_name().is_some_and(|n| names.iter().any(|x| n.eq_ignore_ascii_case(x))))
        .or_else(|| std::env::split_paths(&std::env::var_os("PATH")?).find_map(in_the))
        .or_else(|| in_the(var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?.join(".local").join("bin")))
        .or_else(|| {
            let mut found_items = vec![];
            for (v, d) in [("LOCALAPPDATA", "Claude-Data"), ("APPDATA", "Claude")] {
                if let Some(d) = var(v).map(|v| v.join(d)) {
                    in_the_app(&d, 5, &mut found_items);
                }
            }
            found_items.into_iter().max().map(|(_, p)| p)
        })
}

fn parent_dir() -> Option<PathBuf> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut s = System::new().ok()?;
    let mut look = |p| {
        s.refresh_processes_specifics(ProcessesToUpdate::Some(&[p]), true, ProcessRefreshKind::nothing().with_exe(UpdateKind::Always));
        s.process(p).map(|p| (p.parent(), p.exe().map(PathBuf::from)))
    };
    let io = look(sysinfo::get_current_pid().ok()?)?;
    look(io.0?)?.1
}

/// Cerca solo dentro le cartelle "claude-code", per non scambiare l'app per Claude Code.
fn in_the_app(d: &Path, levels: u8, found_items: &mut Vec<(SystemTime, PathBuf)>) {
    let inside = d.components().any(|c| c.as_os_str() == "claude-code");
    for v in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let (p, Ok(m)) = (v.path(), v.metadata()) else { continue };
        if m.is_dir() && levels > 0 {
            // Fuori da "claude-code" ci sono i dati dell'app: basta un livello.
            if inside || v.file_name() == "claude-code" {
                in_the_app(&p, levels - 1, found_items);
            } else if p.join("claude-code").is_dir() {
                in_the_app(&p.join("claude-code"), levels - 1, found_items);
            }
        } else if inside && v.file_name().eq_ignore_ascii_case("claude.exe") {
            found_items.push((m.modified().unwrap_or(UNIX_EPOCH), p));
        }
    }
}

/// Chiede a Claude Code il consumo, come farebbe l'utente scrivendo /usage.
fn ask() -> Result<String, String> {
    // safe-mode non carica i plugin: il Guardiano non richiama sé stesso.
    execute_claude(&["-p", "/usage", "--safe-mode", "--no-session-persistence"], 60)
}

/// Esegue Claude Code senza finestra e restituisce ciò che scrive.
pub fn execute_claude(arguments: &[&str], seconds: u64) -> Result<String, String> {
    let mut c = Command::new(claude().ok_or("Claude Code non trovato su questo PC")?);
    c.args(arguments).current_dir(config::folder()).env("TZ", "UTC");
    for (n, _) in std::env::vars_os() {
        let t = n.to_string_lossy().to_uppercase();
        if t == "CLAUDECODE" || t.starts_with("ANTHROPIC_") || t.starts_with("CLAUDE_CODE_") && t != "CLAUDE_CODE_GIT_BASH_PATH" {
            c.env_remove(n);
        }
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // CREATE_NO_WINDOW
    let mut p = c
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Claude Code non parte: {e}"))?;
    let mut output_text = p.stdout.take().ok_or("Claude Code non risponde")?;
    let reading = std::thread::spawn(move || {
        let mut t = vec![];
        let _ = std::io::Read::read_to_end(&mut output_text, &mut t);
        String::from_utf8_lossy(&t).into_owned()
    });
    let started = Instant::now();
    while p.try_wait().map_err(|e| e.to_string())?.is_none() {
        if started.elapsed() > Duration::from_secs(seconds) {
            let _ = p.kill();
            let _ = p.wait();
            return Err(format!("Claude Code non ha risposto entro {seconds} secondi"));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    reading.join().map_err(|_| "Risposta di Claude Code non leggibile".into())
}

/// Tiene aggiornate le percentuali finché il programma è aperto. Più programmi
/// si dividono le richieste, perché guardano la stessa data.
pub fn follow() {
    loop {
        let (each, l, time_now) = (u64::from(config::read_current().map_or(0, |c| c.plan_every_min)) * 60, read_current(), unix_now());
        let recent = |f: &Option<Window>| f.as_ref().is_some_and(|f| f.source == "Claude Code" && f.read_at + each > time_now);
        let fresh = recent(&l.five_hours) && recent(&l.week);
        if each > 0 && !fresh && l.asked_at + each <= time_now {
            let _ = change(|l| l.asked_at = time_now);
            let r = ask();
            let _ = change(|l| {
                l.error = match r {
                    Ok(t) if l.absorb_usage(&t, unix_now()) => None,
                    Ok(_) => Some("Claude Code non ha indicato le percentuali: controlla di aver fatto l'accesso con il tuo piano".into()),
                    Err(e) => Some(e),
                };
            });
        }
        std::thread::sleep(Duration::from_secs(20));
    }
}

fn file() -> std::path::PathBuf {
    config::folder().join("limiti.json")
}

pub fn read_current() -> Limits {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str::<Limits>(&t).ok())
        .unwrap_or_default()
        .valid_items(unix_now())
}

/// Legge, modifica e salva col lucchetto: più programmi aggiornano lo stesso file e
/// senza si cancellerebbero i dati a vicenda.
pub fn change(f: impl FnOnce(&mut Limits)) -> Result<Limits, String> {
    let d = config::folder();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let block = File::options().create(true).truncate(false).write(true).open(d.join("limiti.lock")).map_err(|e| e.to_string())?;
    block.lock().map_err(|e| e.to_string())?;
    let mut l = read_current();
    f(&mut l);
    let t = serde_json::to_string(&l).map_err(|e| e.to_string())?;
    config::write_whole(&file(), &t).map_err(|e| e.to_string())?;
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 28 dicembre 2026, 15:51:00 UTC.
    const CURRENT_HOUR: u64 = 1_798_473_060;

    #[test]
    fn reads_usage() {
        let mut l = Limits::default();
        let t = "You are currently using your subscription\n\nCurrent session: 44% used · 2h 41m of 5h · resets Dec 28, 6:10pm (UTC)\nCurrent week (all models): 43% used · day 3 of 7 · resets Jan 1, 2027, 8pm (UTC)\n\nWhat's contributing? 91% used";
        assert!(l.absorb_usage(t, CURRENT_HOUR));
        let (a, b) = (l.five_hours.clone().unwrap(), l.week.clone().unwrap());
        assert_eq!((a.percent, a.reset_at, b.percent, b.reset_at), (44.0, 1_798_481_400, 43.0, 1_798_833_600));
        assert!(l.absorb_usage("Current session: 0% used", CURRENT_HOUR));
        assert_eq!(l.five_hours.unwrap().reset_at, CURRENT_HOUR + 5 * 3600);
        assert!(!Limits::default().absorb_usage("Not logged in", CURRENT_HOUR));
        // Senza la certezza del fuso orario il dato non vale.
        assert!(!Limits::default().absorb_usage("Current session: 44% used · resets 7:10pm (Europe/Rome)", CURRENT_HOUR));
    }

    #[test]
    fn dates_without_year_or_day() {
        assert_eq!(date_text("6:10pm (UTC)", CURRENT_HOUR), Some(1_798_481_400));
        assert_eq!(date_text("3am (UTC)", CURRENT_HOUR), Some(1_798_513_200));
        assert_eq!(date_text("Jan 1 at 8pm (UTC)", CURRENT_HOUR), Some(1_798_833_600));
        assert_eq!(date_text("12am (UTC)", CURRENT_HOUR), Some(1_798_502_400));
        assert_eq!(date_text("domani (UTC)", CURRENT_HOUR), None);
    }

    #[test]
    fn claude_inside_the_app() {
        let d = std::env::temp_dir().join(format!("guardiano-app-{}", std::process::id()));
        for p in ["utente/claude-code/2.1/abc", "claude-code/2.0", "altro/profondo"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
            std::fs::write(d.join(p).join("claude.exe"), "").unwrap();
        }
        let mut t = vec![];
        in_the_app(&d, 5, &mut t);
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(t.len(), 2);
    }
}
