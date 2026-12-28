//! Genera un'immagine con sd-cli di stable-diffusion.cpp: un comando per ogni immagine,
//! senza porte di rete. Non convive con il modello di testo nella memoria video, quindi prima lo spegne.
use crate::config::{self, Config, Preferenza};
use crate::elenco::{Modello, Tipo};
use crate::{decisione, hardware, modello, motore, percorsi, registro};
use serde::Deserialize;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Su una RX 6800 un'immagine 1024x1024 richiede circa un minuto, una 1536x1536 almeno cinque.
const DURATA_MASSIMA: Duration = Duration::from_secs(1800);
const LATO: std::ops::RangeInclusive<u32> = 256..=2048;
/// Oltre, la memoria per il calcolo supera quella di una scheda da 16 GB: cresce con il quadrato dei pixel.
const PIXEL_MASSIMI: u32 = 1536 * 1536;
/// Fin qui il calcolo sta intero nella memoria video. Chi modifica un'immagine si ferma qui,
/// perché anche quella di partenza occupa posto.
const PIXEL_NORMALI: u32 = 1024 * 1024;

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
    /// L'immagine da modificare, o quelle a cui somigliare. Senza, si parte solo dalla descrizione.
    #[serde(skip)]
    pub partenza: Vec<Vec<u8>>,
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
            return Err("Larghezza e altezza vanno da 256 a 2048 e sono multipli di 16.".into());
        }
        if self.pixel() > PIXEL_MASSIMI {
            return Err("Immagine troppo grande: al massimo i pixel di una 1536x1536.".into());
        }
        if !self.partenza.is_empty() && self.pixel() > PIXEL_NORMALI {
            return Err("Per modificare un'immagine scegli una risoluzione fino a 1024x1024: di più non sta nella memoria video.".into());
        }
        Ok(())
    }

    fn pixel(&self) -> u32 {
        self.larghezza * self.altezza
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

/// A turno già preso. Salva l'immagine nel file richiesto.
pub fn genera(c: &Config, a: &Richiesta, annulla: &AtomicBool) -> Result<String, String> {
    a.verifica()?;
    let finale = percorsi::verifica(&a.file, &c.per_scrivere(), "la scrittura")?;
    if finale.exists() && !a.sovrascrivi {
        return Err(format!("Il file esiste già: {}", percorsi::mostra(&finale)));
    }
    let seme = seme(a);
    let secondi = annotata(a, || {
        let dati = crea(c, a, seme, annulla)?;
        // Ricontrolla: durante la generazione le cartelle possono essere cambiate.
        let finale = percorsi::verifica(&a.file, &c.per_scrivere(), "la scrittura")?;
        if let Some(p) = finale.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        fs::write(&finale, dati).map_err(|e| format!("Non riesco a scrivere {}: {e}", percorsi::mostra(&finale)))
    })?
    .1;
    Ok(format!(
        "Salvata {}: {}x{}, seme {seme}, {secondi:.0} s. Guardala prima di usarla.",
        percorsi::mostra(&finale),
        a.larghezza,
        a.altezza
    ))
}

/// A turno già preso. L'immagine resta in memoria: chi la chiede decide se salvarla.
pub fn in_memoria(c: &Config, a: &Richiesta, annulla: &AtomicBool) -> Result<Vec<u8>, String> {
    a.verifica()?;
    annotata(a, || crea(c, a, seme(a), annulla)).map(|(dati, _)| dati)
}

/// Segna nel diario esito e durata, che restituisce in secondi.
fn annotata<T>(a: &Richiesta, f: impl FnOnce() -> Result<T, String>) -> Result<(T, f64), String> {
    let inizio = Instant::now();
    let r = f();
    let secondi = inizio.elapsed().as_secs_f64();
    registro::annota_immagine(r.is_ok(), secondi, &format!("{}x{}", a.larghezza, a.altezza));
    r.map(|t| (t, secondi))
}

fn seme(a: &Richiesta) -> u32 {
    a.seme.unwrap_or_else(|| {
        let mut b = [0; 4];
        let _ = getrandom::fill(&mut b);
        u32::from_le_bytes(b)
    }) & 0x7fff_ffff
}

/// sd-cli legge e scrive solo file: quelli provvisori spariscono subito dopo.
fn crea(c: &Config, a: &Richiesta, seme: u32, annulla: &AtomicBool) -> Result<Vec<u8>, String> {
    let predefinito = c.per_immagini().ok_or("Nessun modello per le immagini installato.")?;
    let modello = if a.modello.is_empty() { predefinito } else { c.scegli(&a.modello, Tipo::Immagini)? };
    motore::spegni();
    let casa = config::cartella();
    let file = Provvisori { richiesta: casa.join("immagine.txt"), partenza: (0..a.partenza.len()).map(|i| casa.join(format!("immagine-prima-{i}.png"))).collect(), uscita: casa.join("immagine.png") };
    file.togli();
    // Il testo passa da un file: virgolette e accenti arrivano intatti.
    fs::write(&file.richiesta, &a.compito).map_err(|e| e.to_string())?;
    for (f, dati) in file.partenza.iter().zip(&a.partenza) {
        fs::write(f, dati).map_err(|e| e.to_string())?;
    }
    segna("caricamento del modello".into());
    let esito = esegui(c, modello, a, seme, &file, annulla);
    segna(String::new());
    esito?;
    fs::read(&file.uscita).map_err(|e| format!("Immagine non leggibile: {e}"))
}

/// Spariscono comunque vada, anche se la generazione non riesce.
struct Provvisori {
    richiesta: PathBuf,
    partenza: Vec<PathBuf>,
    uscita: PathBuf,
}

impl Provvisori {
    fn togli(&self) {
        for f in self.partenza.iter().chain([&self.richiesta, &self.uscita]) {
            let _ = fs::remove_file(f);
        }
    }
}

impl Drop for Provvisori {
    fn drop(&mut self) {
        self.togli();
    }
}

/// In GB, lasciando mezzo GB agli altri programmi. A modello di testo già spento.
fn vram_da_usare(totale_mb: u32, usata_mb: u32) -> Option<String> {
    let mb = totale_mb.checked_sub(usata_mb + 512).filter(|m| *m >= 4096)?;
    Some(format!("{:.1}", f64::from(mb) / 1024.0))
}

fn esegui(
    c: &Config,
    m: &Modello,
    a: &Richiesta,
    seme: u32,
    file: &Provvisori,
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
    for f in &file.partenza {
        comando.arg("--ref-image").arg(f);
    }
    if !a.partenza.is_empty() && !m.visione.is_empty() {
        comando.args(["--llm_vision", &m.visione]);
    }
    if !m.sequenza.is_empty() {
        comando.args(["--sigmas", &m.sequenza]);
    }
    if a.pixel() > PIXEL_NORMALI {
        // A pezzi e dentro la memoria video libera: se finisce nella RAM diventa lentissimo.
        comando.args(["--segmented-compute", "on", "--vae-tiling", "--vae-tile-size", "1024x1024"]);
        let l = hardware::leggi();
        if let Some(gb) = l.vram_totale_mb.zip(l.vram_usata_mb).and_then(|(t, u)| vram_da_usare(t, u)) {
            comando.args(["--max-vram", &gb]);
        }
    }
    comando
        .arg("--prompt-file")
        .arg(&file.richiesta)
        .arg("-o")
        .arg(&file.uscita)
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
    if !esito? || !file.uscita.is_file() {
        let testo = testi.join("\n");
        let righe: Vec<&str> = testo.split(['\r', '\n']).filter(|r| !r.trim().is_empty() && !r.contains("|=")).collect();
        let aiuto = if a.partenza.is_empty() || !m.visione.is_empty() {
            ""
        } else {
            " Forse questo modello non sa modificare le immagini, o gli serve il file Visione: si indica nella sua scheda."
        };
        return Err(format!("Generazione non riuscita.{aiuto}\n{}", righe[righe.len().saturating_sub(5)..].join("\n")));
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
        for l in [0, 250, 520, 2064] {
            assert!(r("a.png", l).is_err(), "{l}");
        }
        let misura = |larghezza, altezza, partenza: &str| {
            Richiesta { compito: "x".into(), file: "a.png".into(), larghezza, altezza, seme: None, sovrascrivi: false, modello: String::new(), partenza: partenza.bytes().map(|b| vec![b]).collect() }.verifica()
        };
        assert!(misura(2048, 1152, "").is_ok());
        assert!(misura(1536, 1552, "").is_err());
        assert!(misura(1360, 768, "x").is_ok());
        assert!(misura(1040, 1024, "x").is_err());
    }

    #[test]
    fn memoria_video_da_usare() {
        assert_eq!(vram_da_usare(16368, 2600).as_deref(), Some("12.9"));
        assert_eq!(vram_da_usare(16368, 13000), None);
        assert_eq!(vram_da_usare(4096, 5000), None);
    }
}
