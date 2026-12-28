//! Genera un'immagine con sd-cli di stable-diffusion.cpp: un comando per ogni immagine,
//! senza porte di rete. Non convive con il modello di testo nella memoria video, quindi prima lo spegne.
use crate::config::{self, Config, Preferenza};
use crate::elenco::{Modello, Tipo};
use crate::{decisione, hardware, modello, motore, percorsi, registro};
use serde::Deserialize;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Un'immagine 1024x1024 richiede poco più di un minuto su una RX 6800.
const DURATA_MASSIMA: Duration = Duration::from_secs(900);
const LATO: std::ops::RangeInclusive<u32> = 256..=1024;

#[derive(Debug, Deserialize)]
pub struct Richiesta {
    pub compito: String,
    pub file: String,
    #[serde(default = "lato")]
    pub larghezza: u32,
    #[serde(default = "lato")]
    pub altezza: u32,
    pub seme: Option<u32>,
    #[serde(default)]
    pub sovrascrivi: bool,
    /// Nome o file, se l'elenco ne ha più di uno.
    #[serde(default)]
    pub modello: String,
}

fn lato() -> u32 {
    1024
}

impl Richiesta {
    pub fn verifica(&self) -> Result<(), String> {
        if !self.file.to_lowercase().ends_with(".png") {
            return Err("Le immagini si salvano in un file .png.".into());
        }
        if [self.larghezza, self.altezza].iter().any(|l| !LATO.contains(l) || l % 16 != 0) {
            return Err("Larghezza e altezza vanno da 256 a 1024 e sono multipli di 16.".into());
        }
        Ok(())
    }
}

pub fn installato(c: &Config) -> bool {
    c.per_immagini().is_some()
}

/// Perché adesso non si può generare. Serve quasi tutta la scheda video, quindi con un
/// gioco aperto l'immagine aspetta anche se i testi possono usare il modello leggero.
pub fn pronto(c: &Config) -> Result<(), String> {
    if c.preferenza == Preferenza::Cloud {
        return Err("hai scelto Solo cloud".into());
    }
    motore::nessun_generatore()?;
    let acceso = modello::pronto(c).is_ok();
    if acceso && motore::caricato().is_none() {
        return Err("è acceso un modello avviato da un altro programma".into());
    }
    let mut l = hardware::leggi_media();
    motore::completa(&mut l, acceso);
    let mut m = decisione::sofferenza(c, &l);
    m.extend(decisione::grafica(c, &l));
    if m.is_empty() { Ok(()) } else { Err(m.join("; ")) }
}

static PASSO: Mutex<String> = Mutex::new(String::new());

/// Per la plancia, durante la generazione.
pub fn avanzamento() -> String {
    PASSO.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn segna(t: String) {
    *PASSO.lock().unwrap_or_else(|e| e.into_inner()) = t;
}

/// La barra dei passi, per esempio "|===>   |  3/16 - 3.92s/it". Quella del caricamento
/// ha la stessa forma, ma misura i GB al secondo.
fn passo(testo: &str) -> Option<(u32, u32)> {
    let riga = testo.rsplit(['\r', '\n']).find(|r| r.contains("s/it") || r.contains("it/s"))?;
    let (n, m) = riga.rsplit('|').next()?.split('-').next()?.trim().split_once('/')?;
    Some((n.trim().parse().ok()?, m.trim().parse().ok()?))
}

/// Legge man mano, senza aspettare la fine della riga: la barra non va mai a capo.
fn ascolta(mut da: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let (mut coda, mut b) = (String::new(), [0; 4096]);
        while let Ok(n) = da.read(&mut b) {
            if n == 0 {
                break;
            }
            coda += &String::from_utf8_lossy(&b[..n]);
            if let Some((n, m)) = passo(&coda) {
                segna(format!("passo {n} di {m}"));
            }
            // Bastano le ultime righe.
            if coda.len() > 8000 {
                let da = (coda.len() - 4000..coda.len()).find(|i| coda.is_char_boundary(*i)).unwrap_or(0);
                coda.drain(..da);
            }
        }
        coda
    })
}

/// A turno già preso.
pub fn genera(c: &Config, a: &Richiesta, annulla: &AtomicBool) -> Result<String, String> {
    a.verifica()?;
    let predefinito = c.per_immagini().ok_or("Nessun modello per le immagini installato.")?;
    let modello = if a.modello.is_empty() { predefinito } else { c.scegli(&a.modello, Tipo::Immagini)? };
    let finale = percorsi::verifica(&a.file, &c.per_scrivere(), "la scrittura")?;
    if finale.exists() && !a.sovrascrivi {
        return Err(format!("Il file esiste già: {}", percorsi::mostra(&finale)));
    }
    motore::spegni();
    let inizio = Instant::now();
    let casa = config::cartella();
    let (richiesta, provvisoria) = (casa.join("immagine.txt"), casa.join("immagine.png"));
    let _ = fs::remove_file(&provvisoria);
    // Il testo passa da un file: virgolette e accenti arrivano intatti.
    fs::write(&richiesta, &a.compito).map_err(|e| e.to_string())?;
    let seme = a.seme.unwrap_or_else(|| {
        let mut b = [0; 4];
        let _ = getrandom::fill(&mut b);
        u32::from_le_bytes(b)
    }) & 0x7fff_ffff;
    segna("caricamento del modello".into());
    let esito = esegui(c, modello, a, seme, &richiesta, &provvisoria, annulla);
    segna(String::new());
    let _ = fs::remove_file(&richiesta);
    let secondi = inizio.elapsed().as_secs_f64();
    let salva = || {
        // Ricontrolla: durante la generazione le cartelle possono essere cambiate.
        let finale = percorsi::verifica(&a.file, &c.per_scrivere(), "la scrittura")?;
        if let Some(p) = finale.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        fs::copy(&provvisoria, &finale).map_err(|e| format!("Non riesco a scrivere {}: {e}", percorsi::mostra(&finale)))
    };
    let r = esito.and_then(|()| salva());
    let _ = fs::remove_file(&provvisoria);
    registro::annota("immagine", if r.is_ok() { "riuscito" } else { "fermato" }, 0, secondi, None);
    r?;
    Ok(format!(
        "Salvata {}: {}x{}, seme {seme}, {secondi:.0} s. Guardala prima di usarla.",
        percorsi::mostra(&finale),
        a.larghezza,
        a.altezza
    ))
}

fn esegui(
    c: &Config,
    m: &Modello,
    a: &Richiesta,
    seme: u32,
    richiesta: &Path,
    uscita: &Path,
    annulla: &AtomicBool,
) -> Result<(), String> {
    let mut comando = Command::new(&c.programma_immagini);
    // Senza file a parte il modello contiene già tutto.
    let completo = m.encoder.is_empty() && m.vae.is_empty();
    comando.args([if completo { "-m" } else { "--diffusion-model" }, &m.file]);
    for (opzione, file) in [("--llm", &m.encoder), ("--vae", &m.vae)] {
        if !file.is_empty() {
            comando.args([opzione, file]);
        }
    }
    if !m.sequenza.is_empty() {
        comando.args(["--sigmas", &m.sequenza]);
    }
    comando
        .arg("--prompt-file")
        .arg(richiesta)
        .arg("-o")
        .arg(uscita)
        // La descrizione non finisce dentro il file dell'immagine.
        .args(["--disable-image-metadata", "--cfg-scale", &m.guida.to_string(), "--sampling-method", "euler"])
        .args(["--steps", &m.passi.to_string(), "-s", &seme.to_string()])
        .args(["-W", &a.larghezza.to_string(), "-H", &a.altezza.to_string()])
        .current_dir(config::cartella())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut figlio = motore::avvia_con_tetto(&mut comando, m.ram_gb)?;
    let uscite = (figlio.stdout.take().map(ascolta), figlio.stderr.take().map(ascolta));
    let (inizio, mut controllo) = (Instant::now(), Instant::now());
    let esito = loop {
        match figlio.try_wait() {
            Ok(Some(s)) => break Ok(s.success()),
            Ok(None) => {}
            Err(e) => break Err(e.to_string()),
        }
        if annulla.load(Ordering::Relaxed) {
            break Err("FERMATO (annullato): richiesta annullata.".into());
        }
        if inizio.elapsed() > DURATA_MASSIMA {
            break Err(format!("FERMATO (tempo): superati {} secondi.", DURATA_MASSIMA.as_secs()));
        }
        if controllo.elapsed() >= Duration::from_secs(2) {
            controllo = Instant::now();
            let soglie = config::leggi().unwrap_or_else(|_| c.clone());
            if soglie.preferenza == Preferenza::Cloud {
                break Err("FERMATO (utente): scelto Solo cloud nella plancia.".into());
            }
            let p = decisione::pericoli(&soglie, &hardware::leggi(), 0);
            if !p.is_empty() {
                break Err(format!("FERMATO (hardware): {}.", p.join("; ")));
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if esito.is_err() {
        let _ = figlio.kill();
        let _ = figlio.wait();
    }
    let testi: Vec<String> = [uscite.0, uscite.1].into_iter().flatten().filter_map(|u| u.join().ok()).collect();
    if !esito? || !uscita.is_file() {
        let testo = testi.join("\n");
        let righe: Vec<&str> = testo.split(['\r', '\n']).filter(|r| !r.trim().is_empty() && !r.contains("|=")).collect();
        return Err(format!("Generazione non riuscita.\n{}", righe[righe.len().saturating_sub(5)..].join("\n")));
    }
    Ok(())
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn legge_la_barra_dei_passi() {
        let pesi = "[I] loading\r  |#####     | 163/193 -   3.81GB/s\u{1b}[K";
        assert_eq!(passo(pesi), None);
        assert_eq!(passo(&format!("{pesi}\r  |===>      |  3/16 -   3.92s/it - ETA 00:58\u{1b}[K")), Some((3, 16)));
        assert_eq!(passo("|==========| 16/16 - 1.20it/s\u{1b}[K\n[I] sample completed"), Some((16, 16)));
    }

    #[test]
    fn misure_consentite() {
        let r = |file: &str, l: u32| serde_json::from_value::<Richiesta>(serde_json::json!({"compito": "x", "file": file, "larghezza": l})).unwrap().verifica();
        assert!(r("a.PNG", 512).is_ok());
        assert!(r("a.jpg", 512).is_err());
        for l in [0, 250, 520, 2048] {
            assert!(r("a.png", l).is_err(), "{l}");
        }
    }
}
