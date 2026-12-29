//! Consumo del piano Claude. Lo dice Claude Code: con il comando /usage, che non
//! usa token, o con la barra di stato. Altrimenti l'utente lo scrive nella plancia.
//! Il Guardiano non legge le credenziali e non si collega a internet.
use crate::{config, conteggio};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finestra {
    pub percento: f64,
    /// Secondi Unix in cui il conteggio riparte.
    pub azzeramento: u64,
    pub letto: u64,
    pub fonte: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Limiti {
    pub cinque_ore: Option<Finestra>,
    pub settimana: Option<Finestra>,
    /// Ultima richiesta a Claude Code, in secondi Unix, e perché non è riuscita.
    pub chiesto: u64,
    pub errore: Option<String>,
}

pub fn adesso() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Limiti {
    /// Dopo l'azzeramento il vecchio valore non vale più.
    pub fn validi(mut self, ora: u64) -> Self {
        for f in [&mut self.cinque_ore, &mut self.settimana] {
            if f.as_ref().is_some_and(|f| f.azzeramento <= ora) {
                *f = None;
            }
        }
        self
    }

    /// Aggiorna solo le finestre presenti: ognuna può mancare.
    pub fn da_barra(&mut self, dati: &Value, ora: u64) -> bool {
        let mut cambiato = false;
        for (nome, dove) in [("five_hour", &mut self.cinque_ore), ("seven_day", &mut self.settimana)] {
            let f = &dati["rate_limits"][nome];
            if let (Some(percento), Some(azzeramento)) = (f["used_percentage"].as_f64(), f["resets_at"].as_u64()) {
                *dove = Some(Finestra { percento, azzeramento, letto: ora, fonte: "Claude Code".into() });
                cambiato = true;
            }
        }
        cambiato
    }

    /// Legge la risposta di /usage, con gli orari in UTC.
    fn da_usage(&mut self, testo: &str, ora: u64) -> bool {
        let mut cambiato = false;
        for (inizio, ore, dove) in
            [("Current session:", 5, &mut self.cinque_ore), ("Current week (all models):", 168, &mut self.settimana)]
        {
            let Some(r) = testo.lines().find_map(|l| l.trim().strip_prefix(inizio)) else { continue };
            let Some(percento) = r.split('%').next().and_then(|p| p.trim().parse::<f64>().ok()) else { continue };
            let azzeramento = match r.split_once("resets") {
                Some((_, q)) => data(q, ora),
                // Senza un orario la finestra non è ancora cominciata.
                None => Some(ora + ore * 3600),
            };
            if let Some(azzeramento) = azzeramento {
                *dove = Some(Finestra { percento, azzeramento, letto: ora, fonte: "Claude Code".into() });
                cambiato = true;
            }
        }
        cambiato
    }
}

/// Data come "Jan 1, 2027, 9pm (UTC)": anno e giorno possono mancare.
fn data(testo: &str, ora: u64) -> Option<u64> {
    let testo = testo.split_once("(UTC)")?.0.to_lowercase();
    let (mut anno, mut mese, mut giorno, mut secondi) = (None, None, None, None);
    for p in testo.split(|c: char| !c.is_ascii_alphanumeric() && c != ':').filter(|p| !p.is_empty()) {
        if let Some((t, dopo)) = p.strip_suffix("am").map(|t| (t, 0)).or(p.strip_suffix("pm").map(|t| (t, 12))) {
            let (o, m) = t.split_once(':').unwrap_or((t, "0"));
            let (o, m) = (o.parse::<u64>().ok()?, m.parse::<u64>().ok()?);
            if !(1..=12).contains(&o) || m > 59 {
                return None;
            }
            secondi = Some((o % 12 + dopo) * 3600 + m * 60);
        } else if let Ok(n) = p.parse::<u64>() {
            match n {
                1..=31 => giorno = Some(n),
                2000..=9999 => anno = Some(n),
                _ => return None,
            }
        } else if let Some(i) = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]
            .iter()
            .position(|m| p.starts_with(m))
        {
            mese = Some(i as u64 + 1);
        }
    }
    let secondi = secondi?;
    // Gli orari sono arrotondati al minuto: uno appena passato è di adesso.
    let futuro = |t: &u64| t + 3600 > ora;
    match (mese, giorno) {
        (Some(m), Some(g)) => {
            let probabile = 1970 + ora / 31_556_952;
            anno.map_or((probabile - 1..=probabile + 1).collect(), |a| vec![a])
                .into_iter()
                .map(|a| conteggio::giorni(a, m, g) * 86400 + secondi)
                .find(futuro)
        }
        _ => (0..2).map(|g| (ora / 86400 + g) * 86400 + secondi).find(futuro),
    }
}

/// Il programma di Claude Code: quello che ha avviato il Guardiano, quello
/// installato o quello dentro l'app, che cambia cartella a ogni aggiornamento.
fn claude() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("GUARDIANO_CLAUDE") {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    let nomi: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let nella = |d: PathBuf| nomi.iter().map(|n| d.join(n)).find(|p| p.is_file());
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    padre()
        .filter(|p| p.file_name().is_some_and(|n| nomi.iter().any(|x| n.eq_ignore_ascii_case(x))))
        .or_else(|| std::env::split_paths(&std::env::var_os("PATH")?).find_map(nella))
        .or_else(|| nella(var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?.join(".local").join("bin")))
        .or_else(|| {
            let mut trovati = vec![];
            for (v, d) in [("LOCALAPPDATA", "Claude-Data"), ("APPDATA", "Claude")] {
                if let Some(d) = var(v).map(|v| v.join(d)) {
                    nell_app(&d, 5, &mut trovati);
                }
            }
            trovati.into_iter().max().map(|(_, p)| p)
        })
}

fn padre() -> Option<PathBuf> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut s = System::new().ok()?;
    let mut guarda = |p| {
        s.refresh_processes_specifics(ProcessesToUpdate::Some(&[p]), true, ProcessRefreshKind::nothing().with_exe(UpdateKind::Always));
        s.process(p).map(|p| (p.parent(), p.exe().map(PathBuf::from)))
    };
    let io = guarda(sysinfo::get_current_pid().ok()?)?;
    guarda(io.0?)?.1
}

/// Cerca solo dentro le cartelle "claude-code", per non scambiare l'app per Claude Code.
fn nell_app(d: &Path, livelli: u8, trovati: &mut Vec<(SystemTime, PathBuf)>) {
    let dentro = d.components().any(|c| c.as_os_str() == "claude-code");
    for v in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let (p, Ok(m)) = (v.path(), v.metadata()) else { continue };
        if m.is_dir() && livelli > 0 {
            // Fuori da "claude-code" ci sono i dati dell'app: basta un livello.
            if dentro || v.file_name() == "claude-code" {
                nell_app(&p, livelli - 1, trovati);
            } else if p.join("claude-code").is_dir() {
                nell_app(&p.join("claude-code"), livelli - 1, trovati);
            }
        } else if dentro && v.file_name().eq_ignore_ascii_case("claude.exe") {
            trovati.push((m.modified().unwrap_or(UNIX_EPOCH), p));
        }
    }
}

/// Chiede a Claude Code il consumo, come farebbe l'utente scrivendo /usage.
fn chiedi() -> Result<String, String> {
    // safe-mode non carica i plugin: il Guardiano non richiama sé stesso.
    esegui_claude(&["-p", "/usage", "--safe-mode", "--no-session-persistence"], 60)
}

/// Esegue Claude Code senza finestra e restituisce ciò che scrive.
pub fn esegui_claude(argomenti: &[&str], secondi: u64) -> Result<String, String> {
    let mut c = Command::new(claude().ok_or("Claude Code non trovato su questo PC")?);
    c.args(argomenti).current_dir(config::cartella()).env("TZ", "UTC");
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
    let mut uscita = p.stdout.take().ok_or("Claude Code non risponde")?;
    let lettura = std::thread::spawn(move || {
        let mut t = vec![];
        let _ = std::io::Read::read_to_end(&mut uscita, &mut t);
        String::from_utf8_lossy(&t).into_owned()
    });
    let inizio = Instant::now();
    while p.try_wait().map_err(|e| e.to_string())?.is_none() {
        if inizio.elapsed() > Duration::from_secs(secondi) {
            let _ = p.kill();
            let _ = p.wait();
            return Err(format!("Claude Code non ha risposto entro {secondi} secondi"));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    lettura.join().map_err(|_| "Risposta di Claude Code non leggibile".into())
}

/// Tiene aggiornate le percentuali finché il programma è aperto. Più programmi
/// si dividono le richieste, perché guardano la stessa data.
pub fn segui() {
    loop {
        let (ogni, l, ora) = (u64::from(config::leggi().map_or(0, |c| c.piano_ogni_min)) * 60, leggi(), adesso());
        let recente = |f: &Option<Finestra>| f.as_ref().is_some_and(|f| f.fonte == "Claude Code" && f.letto + ogni > ora);
        let fresco = recente(&l.cinque_ore) && recente(&l.settimana);
        if ogni > 0 && !fresco && l.chiesto + ogni <= ora {
            let _ = cambia(|l| l.chiesto = ora);
            let r = chiedi();
            let _ = cambia(|l| {
                l.errore = match r {
                    Ok(t) if l.da_usage(&t, adesso()) => None,
                    Ok(_) => Some("Claude Code non ha indicato le percentuali: controlla di aver fatto l'accesso con il tuo piano".into()),
                    Err(e) => Some(e),
                };
            });
        }
        std::thread::sleep(Duration::from_secs(20));
    }
}

fn file() -> std::path::PathBuf {
    config::cartella().join("limiti.json")
}

pub fn leggi() -> Limiti {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str::<Limiti>(&t).ok())
        .unwrap_or_default()
        .validi(adesso())
}

/// Legge, modifica e salva col lucchetto: più programmi aggiornano lo stesso file e
/// senza si cancellerebbero i dati a vicenda.
pub fn cambia(f: impl FnOnce(&mut Limiti)) -> Result<Limiti, String> {
    let d = config::cartella();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let blocco = File::options().create(true).truncate(false).write(true).open(d.join("limiti.lock")).map_err(|e| e.to_string())?;
    blocco.lock().map_err(|e| e.to_string())?;
    let mut l = leggi();
    f(&mut l);
    let t = serde_json::to_string(&l).map_err(|e| e.to_string())?;
    config::scrivi_intero(&file(), &t).map_err(|e| e.to_string())?;
    Ok(l)
}

#[cfg(test)]
mod prove {
    use super::*;

    /// 28 dicembre 2026, 15:51:00 UTC.
    const ORA: u64 = 1_798_473_060;

    #[test]
    fn legge_usage() {
        let mut l = Limiti::default();
        let t = "You are currently using your subscription\n\nCurrent session: 44% used · 2h 41m of 5h · resets Dec 28, 6:10pm (UTC)\nCurrent week (all models): 43% used · day 3 of 7 · resets Jan 1, 2027, 8pm (UTC)\n\nWhat's contributing? 91% used";
        assert!(l.da_usage(t, ORA));
        let (a, b) = (l.cinque_ore.clone().unwrap(), l.settimana.clone().unwrap());
        assert_eq!((a.percento, a.azzeramento, b.percento, b.azzeramento), (44.0, 1_798_481_400, 43.0, 1_798_833_600));
        assert!(l.da_usage("Current session: 0% used", ORA));
        assert_eq!(l.cinque_ore.unwrap().azzeramento, ORA + 5 * 3600);
        assert!(!Limiti::default().da_usage("Not logged in", ORA));
        // Senza la certezza del fuso orario il dato non vale.
        assert!(!Limiti::default().da_usage("Current session: 44% used · resets 7:10pm (Europe/Rome)", ORA));
    }

    #[test]
    fn date_senza_anno_o_giorno() {
        assert_eq!(data("6:10pm (UTC)", ORA), Some(1_798_481_400));
        assert_eq!(data("3am (UTC)", ORA), Some(1_798_513_200));
        assert_eq!(data("Jan 1 at 8pm (UTC)", ORA), Some(1_798_833_600));
        assert_eq!(data("12am (UTC)", ORA), Some(1_798_502_400));
        assert_eq!(data("domani (UTC)", ORA), None);
    }

    #[test]
    fn claude_dentro_l_app() {
        let d = std::env::temp_dir().join(format!("guardiano-app-{}", std::process::id()));
        for p in ["utente/claude-code/2.1/abc", "claude-code/2.0", "altro/profondo"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
            std::fs::write(d.join(p).join("claude.exe"), "").unwrap();
        }
        let mut t = vec![];
        nell_app(&d, 5, &mut t);
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(t.len(), 2);
    }
}
