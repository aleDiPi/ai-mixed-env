//! Avvia, cambia e ferma llama-server. Il modello grande serve nell'uso normale,
//! quello leggero mentre l'utente gioca o usa programmi grafici.
//! Cambia solo tra un compito e l'altro e ferma solo i processi avviati da qui.
use crate::config::{self, Config};
use crate::decisione::{self, Decisione, Livello};
use crate::elenco::{Modello, Tipo};
use crate::hardware::{self, Letture};
use crate::uso::{self, Uso};
use crate::{limiti, modello};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

const AVVIO_MASSIMO: Duration = Duration::from_secs(180);
const CONTROLLO: Duration = Duration::from_secs(5);
/// Quanto può crescere la memoria video del modello dopo l'avvio, in MB: oltre, è di altri programmi.
const CRESCITA_MASSIMA: u32 = 1024;

/// Il processo avviato dal Guardiano. Numero, nascita e programma insieme lo riconoscono
/// anche se Windows riusa il numero per un altro.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Processo {
    pid: u32,
    nato: u64,
    programma: String,
    /// Il file del modello.
    #[serde(default)]
    modello: String,
    /// Tutto ciò che, se cambia nella plancia, richiede un nuovo avvio.
    avvio: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Memoria {
    processo: Option<Processo>,
    /// Memoria video occupata dal modello caricato, misurata all'avvio e dopo ogni compito.
    vram_mb: Option<u32>,
    /// Quella già usata dagli altri programmi prima dell'avvio e quella del modello appena avviato.
    vram_prima_mb: Option<u32>,
    vram_avvio_mb: Option<u32>,
    vram_normale_mb: Option<u32>,
    ultimo_uso: u64,
    ultima_grafica: u64,
}

fn file() -> std::path::PathBuf {
    config::cartella().join("motore.json")
}

fn leggi() -> Memoria {
    fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn scrivi(m: &Memoria) {
    if let Ok(t) = serde_json::to_string(m) {
        let _ = config::scrivi_intero(&file(), &t);
    }
}

/// Il Guardiano avvia i modelli solo se l'utente ha indicato programma e modello.
pub fn gestito(c: &Config) -> bool {
    !c.llama_server.is_empty() && !c.per_livello(Livello::Normale).is_empty()
}

/// Esegue `f` sul processo, solo se è ancora quello avviato dal Guardiano.
fn col_processo<T>(p: &Processo, f: impl FnOnce(&sysinfo::Process) -> T) -> Option<T> {
    let mut s = System::new().ok()?;
    let pid = Pid::from_u32(p.pid);
    let cosa = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always);
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, cosa);
    let vivo = s.process(pid)?;
    let stesso = vivo.start_time() == p.nato
        && vivo.exe().is_some_and(|e| e.to_string_lossy() == p.programma.as_str())
        && !matches!(vivo.status(), ProcessStatus::Zombie | ProcessStatus::Dead);
    stesso.then(|| f(vivo))
}

/// Finché compare nell'elenco dei processi. Windows lo tiene lì per qualche decimo di secondo
/// mentre lo chiude, senza più dirne il programma: `col_processo` lo darebbe già per finito.
fn presente(p: &Processo) -> bool {
    let Ok(mut s) = System::new() else { return false };
    let pid = Pid::from_u32(p.pid);
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, ProcessRefreshKind::nothing());
    s.process(pid).is_some_and(|v| {
        [0, p.nato].contains(&v.start_time()) && !matches!(v.status(), ProcessStatus::Zombie | ProcessStatus::Dead)
    })
}

fn in_esecuzione(m: &Memoria) -> Option<&Processo> {
    m.processo.as_ref().filter(|p| col_processo(p, |_| ()).is_some())
}

/// Il file del modello caricato, se lo ha avviato il Guardiano.
pub fn caricato() -> Option<String> {
    in_esecuzione(&leggi()).map(|p| p.modello.clone())
}

pub fn vram_normale() -> Option<u32> {
    leggi().vram_normale_mb
}

/// Completa le letture con la memoria video usata dagli altri programmi.
/// Se il modello lo ha avviato qualcun altro non si può sapere quanta sia sua.
pub fn completa(l: &mut Letture, altro_server: bool) {
    let m = leggi();
    let nostra = match in_esecuzione(&m) {
        Some(_) => m.vram_mb,
        None if altro_server => None,
        None => Some(0),
    };
    l.vram_altri_mb = l.vram_usata_mb.zip(nostra).map(|(tutta, n)| tutta.saturating_sub(n));
}

fn ferma(m: &mut Memoria) {
    if let Some(p) = m.processo.take() {
        col_processo(&p, |v| v.kill());
        let inizio = Instant::now();
        while presente(&p) && inizio.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(100));
        }
        m.vram_mb = None;
        scrivi(m);
    }
}

fn argomenti(c: &Config, modello: &str, porta: u16) -> Vec<String> {
    let (porta, contesto) = (porta.to_string(), c.contesto.to_string());
    [
        "-m", modello,
        "--host", "127.0.0.1", "--port", &porta,
        // Niente pagina web, niente download, nessuna richiesta dalle pagine aperte nel browser.
        "--no-ui", "--offline", "--cors-origins", "localhost",
        "-c", &contesto, "--parallel", "1", "-fa", "on", "--jinja", "--fit", "off",
        "--cache-ram", "0", "-ngl", "99", "--load-mode", "mmap", "--lazy-mode", "on",
    ]
    .map(String::from)
    .to_vec()
}

/// Tetto alla RAM: Windows non ne concede di più al processo. Non servono permessi.
#[cfg(windows)]
fn limita_ram(figlio: &std::process::Child, gb: f64) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Memory::{
        QUOTA_LIMITS_HARDWS_MAX_ENABLE, QUOTA_LIMITS_HARDWS_MIN_DISABLE, SetProcessWorkingSetSizeEx,
    };
    let massimo = (gb * 1_073_741_824.0) as usize;
    let modo = QUOTA_LIMITS_HARDWS_MIN_DISABLE | QUOTA_LIMITS_HARDWS_MAX_ENABLE;
    // SAFETY: il processo appartiene a `figlio`, che resta vivo per tutta la chiamata.
    if unsafe { SetProcessWorkingSetSizeEx(figlio.as_raw_handle(), 1 << 20, massimo, modo) } == 0 {
        return Err(format!("Tetto di RAM non applicato: {}", std::io::Error::last_os_error()));
    }
    Ok(())
}

#[cfg(not(windows))]
fn limita_ram(_figlio: &std::process::Child, _gb: f64) -> Result<(), String> {
    Ok(())
}

/// Avvia un programma senza finestra e con un tetto di RAM.
pub fn avvia_con_tetto(comando: &mut Command, gb: f64) -> Result<std::process::Child, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        comando.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut figlio = comando.spawn().map_err(|e| format!("Non riesco ad avviare il modello: {e}"))?;
    if let Err(e) = limita_ram(&figlio, gb) {
        let _ = figlio.kill();
        let _ = figlio.wait();
        return Err(e);
    }
    Ok(figlio)
}

fn ultime_righe() -> String {
    let t = fs::read(config::cartella().join("motore.log")).unwrap_or_default();
    let t = String::from_utf8_lossy(&t);
    let righe: Vec<&str> = t.lines().rev().take(5).collect();
    righe.into_iter().rev().collect::<Vec<_>>().join("\n")
}

fn accendi(c: &Config, modello: &Modello, m: &mut Memoria, annulla: &AtomicBool) -> Result<(), String> {
    let (_, porta) = config::indirizzo_locale(&c.indirizzo)?;
    let avvio = argomenti(c, &modello.file, porta);
    let prima = hardware::leggi().vram_usata_mb;
    let log = File::create(config::cartella().join("motore.log")).map_err(|e| e.to_string())?;
    let errori = log.try_clone().map_err(|e| e.to_string())?;
    let mut comando = Command::new(&c.llama_server);
    comando.args(&avvio).stdin(Stdio::null()).stdout(log).stderr(errori).current_dir(config::cartella());
    let mut figlio = avvia_con_tetto(&mut comando, modello.ram_gb)?;
    let mut s = System::new().map_err(|e| e.to_string())?;
    let pid = Pid::from_u32(figlio.id());
    let cosa = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always);
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, cosa);
    m.processo = s.process(pid).and_then(|p| {
        let programma = p.exe()?.to_string_lossy().into_owned();
        Some(Processo { pid: figlio.id(), nato: p.start_time(), programma, modello: modello.file.clone(), avvio })
    });
    scrivi(m);

    let inizio = Instant::now();
    let esito = loop {
        if m.processo.is_none() || !matches!(figlio.try_wait(), Ok(None)) {
            break Err(format!("llama-server si è chiuso subito.\n{}", ultime_righe()));
        }
        if annulla.load(Ordering::Relaxed) {
            break Err("Avvio annullato.".into());
        }
        if modello::pronto(c).is_ok() {
            break Ok(());
        }
        if inizio.elapsed() > AVVIO_MASSIMO {
            break Err(format!("llama-server non risponde dopo {} secondi.", AVVIO_MASSIMO.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    if esito.is_err() {
        let _ = figlio.kill();
        let _ = figlio.wait();
        m.processo = None;
        scrivi(m);
        return esito;
    }
    // Raccoglie l'uscita del processo quando finirà.
    std::thread::spawn(move || figlio.wait());
    m.vram_mb = hardware::leggi().vram_usata_mb.zip(prima).map(|(dopo, prima)| dopo.saturating_sub(prima));
    m.vram_prima_mb = prima;
    m.vram_avvio_mb = m.vram_mb;
    if modello.file == c.modello_normale && m.vram_mb.is_some() {
        m.vram_normale_mb = m.vram_mb;
    }
    m.ultimo_uso = limiti::adesso();
    scrivi(m);
    Ok(())
}

/// Dopo un gioco si resta sul leggero per un po', così chi entra ed esce non causa cambi continui.
fn livello_adatto(voluto: Livello, ultima_grafica: u64, ora: u64, attesa_min: u32, leggero_pronto: bool) -> Livello {
    let recente = ora.saturating_sub(ultima_grafica) < u64::from(attesa_min) * 60;
    if voluto == Livello::Normale && recente && leggero_pronto { Livello::Leggero } else { voluto }
}

/// A turno preso: un generatore di immagini aperto da un altro programma riempirebbe la scheda video.
pub fn nessun_generatore() -> Result<(), String> {
    // Le prove girano insieme e ognuna ha il suo finto sd-cli.
    if std::env::var_os("GUARDIANO_IGNORA_GENERATORI").is_some() {
        return Ok(());
    }
    let mut s = System::new().map_err(|e| e.to_string())?;
    s.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let aperto = s.processes().values().any(|p| {
        p.name().to_string_lossy().to_lowercase().starts_with("sd-cli") && !matches!(p.status(), ProcessStatus::Zombie | ProcessStatus::Dead)
    });
    if aperto { Err("Un altro programma sta creando un'immagine".into()) } else { Ok(()) }
}

/// Modello e uso del PC del prossimo compito, contando anche l'attesa dopo un gioco.
pub fn prossimo(c: &Config, d: &Decisione) -> (Livello, Uso) {
    let livello = livello_adatto(d.livello, leggi().ultima_grafica, limiti::adesso(), c.attesa_cambio_min, decisione::usa_leggero(c));
    let uso = if livello == Livello::Leggero && d.uso != Uso::Personalizzato { Uso::Leggero } else { d.uso };
    (livello, uso)
}

/// Da chiamare col turno preso: prepara il modello giusto per il prossimo compito.
/// Restituisce anche la configurazione da usare, con i limiti del livello.
pub fn prepara(c: &Config, d: &Decisione, scelto: Option<&Modello>, annulla: &AtomicBool) -> Result<(Option<String>, Config), String> {
    if !gestito(c) {
        return Ok((None, c.clone()));
    }
    // Il leggero scelto a mano non è un gioco: per tornare indietro non si aspetta.
    if d.livello == Livello::Leggero && c.uso_pc != Uso::Leggero {
        scrivi(&Memoria { ultima_grafica: limiti::adesso(), ..leggi() });
    }
    let (livello, uso) = prossimo(c, d);
    let adatto = scelto.filter(|_| livello == Livello::Normale).or_else(|| c.trova(c.per_livello(livello)));
    let adatto = adatto.ok_or("Il modello scelto non è nell'elenco.")?;
    let effettiva = uso::applica(c, uso, &adatto.file);
    // Con il server di un altro programma valgono i limiti scritti dall'utente.
    Ok(match usa(&effettiva, adatto, annulla)? {
        Some(f) => (Some(f), effettiva),
        None => (None, c.clone()),
    })
}

/// Come `prepara`, ma con un modello preciso. Restituisce il file del modello acceso,
/// o niente se il server è di un altro programma.
pub fn usa(c: &Config, modello: &Modello, annulla: &AtomicBool) -> Result<Option<String>, String> {
    if c.llama_server.is_empty() {
        return Ok(None);
    }
    let mut m = leggi();
    let porta = config::indirizzo_locale(&c.indirizzo)?.1;
    let giusto = in_esecuzione(&m).map(|p| p.modello == modello.file && p.avvio == argomenti(c, &modello.file, porta));
    match giusto {
        Some(true) if modello::pronto(c).is_ok() => {}
        // Un server avviato da altri: si usa com'è, senza cambiarlo né fermarlo.
        None if modello::pronto(c).is_ok() => return Ok(None),
        _ => {
            ferma(&mut m);
            accendi(c, modello, &mut m, annulla)?;
        }
    }
    m.ultimo_uso = limiti::adesso();
    scrivi(&m);
    Ok(Some(modello.file.clone()))
}

/// Per la taratura, col turno preso. Restituisce la memoria video occupata.
pub fn accendi_per_prova(c: &Config, modello: &Modello, annulla: &AtomicBool) -> Result<Option<u32>, String> {
    let mut m = leggi();
    accendi(c, modello, &mut m, annulla)?;
    Ok(m.vram_mb)
}

/// Le prove con contesti grandi occupano più memoria video: vale quella dell'uso normale.
pub fn segna_vram(principale: bool, vram_mb: Option<u32>) {
    if principale && vram_mb.is_some() {
        scrivi(&Memoria { vram_normale_mb: vram_mb, ..leggi() });
    }
}

/// Col turno preso.
pub fn spegni() {
    ferma(&mut leggi());
}

/// Segna la fine di un compito: da qui si conta l'inattività.
pub fn usato(c: &Config) {
    let mut m = leggi();
    m.ultimo_uso = limiti::adesso();
    if in_esecuzione(&m).is_some() {
        m.vram_mb = cresciuta(&m, hardware::leggi().vram_usata_mb);
        if m.processo.as_ref().is_some_and(|p| p.modello == c.modello_normale) && m.vram_mb.is_some() {
            m.vram_normale_mb = m.vram_mb;
        }
    }
    scrivi(&m);
}

/// Il modello prende altra memoria video durante i primi compiti. Senza contarla sembrerebbe
/// di altri programmi, e il Guardiano passerebbe al modello leggero come per un gioco.
fn cresciuta(m: &Memoria, usata: Option<u32>) -> Option<u32> {
    let (Some(ora), Some(usata), Some(prima), Some(avvio)) = (m.vram_mb, usata, m.vram_prima_mb, m.vram_avvio_mb) else {
        return m.vram_mb;
    };
    Some(usata.saturating_sub(prima).min(avvio + CRESCITA_MASSIMA).max(ora))
}

/// Libera la memoria video quando il modello non serve o quando inizia un gioco.
fn da_fermare(c: &Config, m: &Memoria, grafica: bool, ora: u64) -> bool {
    let inattivo = c.spegni_dopo_min > 0 && ora.saturating_sub(m.ultimo_uso) >= u64::from(c.spegni_dopo_min) * 60;
    let troppo_grande = grafica && m.processo.as_ref().is_some_and(|p| p.modello != c.modello_leggero);
    inattivo || troppo_grande || c.preferenza == config::Preferenza::Cloud || !gestito(c)
}

/// Controllo periodico, tra un compito e l'altro.
pub fn sorveglia() {
    let mut segnali = 0;
    loop {
        std::thread::sleep(CONTROLLO);
        let Ok(c) = config::leggi() else { continue };
        if in_esecuzione(&leggi()).is_none() {
            continue;
        }
        let Ok(Some(_turno)) = modello::prendi_turno() else { continue };
        let mut l = hardware::leggi();
        completa(&mut l, false);
        // Due letture di seguito: un picco di un istante non spegne il modello.
        segnali = if decisione::grafica(&c, &l).is_empty() { 0 } else { segnali + 1 };
        let mut m = leggi();
        if segnali >= 2 {
            m.ultima_grafica = limiti::adesso();
            scrivi(&m);
        }
        // Al primo segnale si aspetta la conferma: cambierebbe anche il tempo di spegnimento.
        if segnali == 1 {
            continue;
        }
        let d = decisione::decidi(&c, &l, &limiti::leggi(), false);
        let c = uso::applica(&c, d.uso, &caricato().unwrap_or_default());
        if da_fermare(&c, &m, segnali >= 2, limiti::adesso()) {
            ferma(&mut m);
        }
    }
}

/// Alla chiusura dell'ultima sessione di Claude.
pub fn chiudi() {
    // Chi controlla il PC può tenere il turno per più di un istante: rinunciando, il modello
    // resterebbe nella memoria video senza nessuno che lo spenga.
    for _ in 0..100 {
        if let Ok(Some(_turno)) = modello::prendi_turno() {
            return ferma(&mut leggi());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Controlli sui percorsi scelti nella plancia. Quelli di prima non si ricontrollano:
/// un file spostato non deve impedire di cambiare il resto.
pub fn verifica_percorsi(c: &Config, prima: &Config) -> Result<(), String> {
    let controlla = |p: &str, cosa: &str, nome: fn(&str) -> bool| {
        let f = Path::new(p);
        let n = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let noti = prima.modelli.iter().flat_map(|m| [&m.file, &m.encoder, &m.vae, &m.visione]).chain([&prima.llama_server, &prima.programma_immagini]);
        if p.is_empty() || noti.into_iter().any(|n| n == p) || (f.is_absolute() && f.is_file() && nome(&n)) {
            Ok(())
        } else {
            Err(format!("{cosa}: serve il percorso completo di un file esistente. Ricevuto: {p}"))
        }
    };
    let gguf = |n: &str| n.ends_with(".gguf");
    controlla(&c.llama_server, "Programma llama-server", |n| n.starts_with("llama-server"))?;
    let pesi = |n: &str| n.ends_with(".gguf") || n.ends_with(".safetensors");
    controlla(&c.programma_immagini, "Programma sd-cli", |n| n.starts_with("sd-cli"))?;
    for m in &c.modelli {
        controlla(&m.file, &m.nome, if m.tipo == Tipo::Testo { gguf } else { pesi })?;
        controlla(&m.encoder, "Lettore delle descrizioni", pesi)?;
        controlla(&m.vae, "Decodificatore", pesi)?;
        controlla(&m.visione, "Visione", pesi)?;
    }
    Ok(())
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn torna_al_normale_solo_dopo_l_attesa() {
        use Livello::{Leggero, Normale};
        assert_eq!(livello_adatto(Normale, 0, 10_000, 3, true), Normale);
        assert_eq!(livello_adatto(Normale, 9_900, 10_000, 3, true), Leggero);
        assert_eq!(livello_adatto(Normale, 9_800, 10_000, 3, true), Normale);
        assert_eq!(livello_adatto(Normale, 9_900, 10_000, 3, false), Normale);
        assert_eq!(livello_adatto(Leggero, 0, 10_000, 3, true), Leggero);
    }

    #[test]
    fn la_memoria_del_modello_cresce_fino_a_un_limite() {
        let m = Memoria { vram_mb: Some(11734), vram_prima_mb: Some(2511), vram_avvio_mb: Some(11734), ..Memoria::default() };
        assert_eq!(cresciuta(&m, Some(14834)), Some(12323));
        // Un gioco aperto durante il compito resta in gran parte memoria di altri.
        assert_eq!(cresciuta(&m, Some(16300)), Some(12758));
        // Se gli altri programmi si chiudono, quella del modello non cala.
        assert_eq!(cresciuta(&m, Some(13000)), Some(11734));
        assert_eq!(cresciuta(&m, None), Some(11734));
        // Un modello avviato dalla versione precedente non ha la misura di partenza.
        assert_eq!(cresciuta(&Memoria { vram_prima_mb: None, ..m }, Some(14834)), Some(11734));
    }

    #[test]
    fn si_ferma_se_non_serve() {
        let c = Config { llama_server: "x".into(), modello_normale: "n".into(), modello_leggero: "l".into(), ..Config::default() };
        let m = |modello: &str| Memoria {
            processo: Some(Processo { pid: 1, nato: 1, programma: String::new(), modello: modello.into(), avvio: vec![] }),
            ultimo_uso: 1000,
            ..Memoria::default()
        };
        let (n, l) = (m("n"), m("l"));
        assert!(!da_fermare(&c, &n, false, 1010));
        assert!(da_fermare(&c, &n, true, 1010));
        assert!(!da_fermare(&c, &l, true, 1010));
        assert!(da_fermare(&c, &l, false, 1000 + 600));
        assert!(!da_fermare(&Config { spegni_dopo_min: 0, ..c.clone() }, &l, false, 999_999));
        assert!(da_fermare(&Config { preferenza: config::Preferenza::Cloud, ..c }, &n, false, 1010));
    }

    #[test]
    fn un_altro_processo_non_viene_toccato() {
        let io = Processo {
            pid: std::process::id(),
            nato: 1,
            programma: "/altro".into(),
            modello: String::new(),
            avvio: vec![],
        };
        assert!(col_processo(&io, |_| ()).is_none());
    }
}
