//! Esegue il codice scritto dal modello locale in un contenitore senza rete,
//! che vede solo la cartella delle bozze e non può modificarla.
use crate::config::Config;
use crate::percorsi;
use serde::Deserialize;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MASSIMO_TESTO: usize = 6000;
const SENZA_DOCKER: &str = "NON ESEGUITO: Docker non è disponibile. Non eseguire il codice in altro modo senza chiedere all'utente.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prova {
    immagine: String,
    comando: Vec<String>,
    #[serde(default)]
    cartella: Option<String>,
}

/// Il nome non può diventare un'opzione di Docker.
fn immagine_valida(n: &str) -> bool {
    n.starts_with(|c: char| c.is_ascii_alphanumeric())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || "._-/:@".contains(c))
}

fn argomenti(nome: &str, cartella: &str, p: &Prova) -> Vec<String> {
    let fissi = [
        "run", "--rm", "--name", nome,
        "--network", "none",
        "--pull", "never",
        "--read-only", "--tmpfs", "/tmp:exec,size=512m",
        "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
        "--memory", "2g", "--cpus", "2", "--pids-limit", "256",
        "--env", "HOME=/tmp",
        "--volume", &format!("{cartella}:/bozze:ro"),
        "--workdir", "/bozze",
        "--entrypoint", &p.comando[0],
        &p.immagine,
    ]
    .map(String::from);
    fissi.into_iter().chain(p.comando[1..].iter().cloned()).collect()
}

fn docker(a: &[&str]) -> bool {
    let c = Command::new("docker").args(a).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    c.is_ok_and(|s| s.success())
}

/// Legge tutto, per non bloccare il programma, ma conserva solo la fine.
fn coda(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let (mut fine, mut pezzo) = (Vec::new(), [0u8; 8192]);
        while let Ok(n @ 1..) = r.read(&mut pezzo) {
            fine.extend_from_slice(&pezzo[..n]);
            if fine.len() > MASSIMO_TESTO * 4 {
                fine.drain(..fine.len() - MASSIMO_TESTO);
            }
        }
        let inizio = fine.len().saturating_sub(MASSIMO_TESTO);
        String::from_utf8_lossy(&fine[inizio..]).into_owned()
    })
}

fn attendi(figlio: &mut Child, nome: &str, secondi: u64, annulla: &AtomicBool) -> Result<i32, String> {
    let inizio = Instant::now();
    loop {
        if let Some(s) = figlio.try_wait().map_err(|e| e.to_string())? {
            return Ok(s.code().unwrap_or(-1));
        }
        let scaduto = inizio.elapsed().as_secs() >= secondi;
        if scaduto || annulla.load(Ordering::Relaxed) {
            docker(&["kill", nome]);
            let _ = figlio.kill();
            let _ = figlio.wait();
            return Err(if scaduto { format!("FERMATO: superati {secondi} secondi.") } else { "Annullato.".into() });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn esegui(c: &Config, p: &Prova, annulla: &AtomicBool) -> Result<String, String> {
    if !immagine_valida(&p.immagine) {
        return Err(format!("Nome dell'immagine non valido: {}", p.immagine));
    }
    if p.comando.first().is_none_or(|x| x.is_empty()) {
        return Err("Manca il comando, come elenco: programma e argomenti.".into());
    }
    let consentite = c.per_scrivere();
    let richiesta = p.cartella.as_deref().unwrap_or(&consentite[0]);
    // Vale la cartella stessa oppure una che sta dentro.
    let cartella = match percorsi::radice_valida(richiesta) {
        Ok(r) if consentite.iter().any(|x| Path::new(x).canonicalize().is_ok_and(|x| r.starts_with(x))) => r,
        Ok(_) => return Err(format!("Cartella non consentita: {richiesta}. Usa una tra: {}", consentite.join("; "))),
        Err(e) => return Err(e),
    };
    if !docker(&["version"]) {
        return Err(SENZA_DOCKER.into());
    }
    if !docker(&["image", "inspect", &p.immagine]) {
        return Err(format!(
            "NON ESEGUITO: l'immagine {0} non è sul PC. Chiedi all'utente se può scaricarla con: docker pull {0}",
            p.immagine
        ));
    }
    let nome = format!("guardiano-{}-{}", std::process::id(), crate::limiti::adesso());
    let mut figlio = Command::new("docker")
        .args(argomenti(&nome, &percorsi::mostra(&cartella), p))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| SENZA_DOCKER)?;
    let uscita = figlio.stdout.take().map(coda);
    let errori = figlio.stderr.take().map(coda);
    let codice = attendi(&mut figlio, &nome, c.secondi_massimi, annulla);
    let testo = |h: Option<std::thread::JoinHandle<String>>| h.and_then(|h| h.join().ok()).unwrap_or_default();
    let resoconto = format!("Uscita:\n{}\nErrori:\n{}", testo(uscita).trim(), testo(errori).trim());
    match codice {
        Ok(0) => Ok(format!("RIUSCITO, senza rete.\n{resoconto}")),
        Ok(n) => Err(format!("FALLITO con codice {n}, senza rete.\n{resoconto}")),
        Err(e) => Err(format!("{e}\n{resoconto}")),
    }
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn sempre_senza_rete_e_senza_opzioni_iniettate() {
        let p = Prova { immagine: "python:3".into(), comando: vec!["python".into(), "--network=host".into()], cartella: None };
        let a = argomenti("n", "/b", &p);
        assert!(a.windows(2).any(|x| x == ["--network", "none"]));
        assert!(a.contains(&"/b:/bozze:ro".to_string()));
        // Tutto ciò che sceglie Claude sta dopo l'immagine, dove Docker non legge opzioni.
        assert!(a.iter().position(|x| x == "python:3") < a.iter().position(|x| x == "--network=host"));
        for n in ["--privileged", "", "a b", "-v", "a;b"] {
            assert!(!immagine_valida(n), "{n}");
        }
    }
}
