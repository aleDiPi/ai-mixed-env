//! Esegue il codice scritto dal modello locale in un contenitore senza rete,
//! che vede solo la cartella delle bozze e non può modificarla.
use crate::config::Config;
use crate::paths;
use serde::Deserialize;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MAX_TEXT: usize = 6000;
const WITHOUT_DOCKER: &str = "NON ESEGUITO: Docker non è disponibile. Non eseguire il codice in altro modo senza chiedere all'utente.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trial {
    #[serde(rename = "immagine")]
    image: String,
    #[serde(rename = "comando")]
    command: Vec<String>,
    #[serde(rename = "cartella")]
    #[serde(default)]
    folder: Option<String>,
}

/// Il nome non può diventare un'opzione di Docker.
fn valid_image(n: &str) -> bool {
    n.starts_with(|c: char| c.is_ascii_alphanumeric())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || "._-/:@".contains(c))
}

fn arguments(name: &str, folder: &str, p: &Trial) -> Vec<String> {
    let fixed_ones = [
        "run", "--rm", "--name", name,
        "--network", "none",
        "--pull", "never",
        "--read-only", "--tmpfs", "/tmp:exec,size=512m",
        "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
        "--memory", "2g", "--cpus", "2", "--pids-limit", "256",
        "--env", "HOME=/tmp",
        "--volume", &format!("{folder}:/bozze:ro"),
        "--workdir", "/bozze",
        "--entrypoint", &p.command[0],
        &p.image,
    ]
    .map(String::from);
    fixed_ones.into_iter().chain(p.command[1..].iter().cloned()).collect()
}

fn docker(a: &[&str]) -> bool {
    let c = Command::new("docker").args(a).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    c.is_ok_and(|s| s.success())
}

/// Legge tutto, per non bloccare il programma, ma conserva solo la fine.
fn queue(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let (mut end_pos, mut chunk) = (Vec::new(), [0u8; 8192]);
        while let Ok(n @ 1..) = r.read(&mut chunk) {
            end_pos.extend_from_slice(&chunk[..n]);
            if end_pos.len() > MAX_TEXT * 4 {
                end_pos.drain(..end_pos.len() - MAX_TEXT);
            }
        }
        let started = end_pos.len().saturating_sub(MAX_TEXT);
        String::from_utf8_lossy(&end_pos[started..]).into_owned()
    })
}

fn await_done(child: &mut Child, name: &str, seconds: u64, cancel: &AtomicBool) -> Result<i32, String> {
    let started = Instant::now();
    loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(s.code().unwrap_or(-1));
        }
        let expired = started.elapsed().as_secs() >= seconds;
        if expired || cancel.load(Ordering::Relaxed) {
            docker(&["kill", name]);
            let _ = child.kill();
            let _ = child.wait();
            return Err(if expired { format!("FERMATO: superati {seconds} secondi.") } else { "Annullato.".into() });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn execute(c: &Config, p: &Trial, cancel: &AtomicBool) -> Result<String, String> {
    if !valid_image(&p.image) {
        return Err(format!("Nome dell'immagine non valido: {}", p.image));
    }
    if p.command.first().is_none_or(|x| x.is_empty()) {
        return Err("Manca il comando, come elenco: programma e argomenti.".into());
    }
    let allowed = c.for_writing();
    let request = p.folder.as_deref().unwrap_or(&allowed[0]);
    // Vale la cartella stessa oppure una che sta dentro.
    let folder = match paths::valid_root(request) {
        Ok(r) if allowed.iter().any(|x| Path::new(x).canonicalize().is_ok_and(|x| r.starts_with(x))) => r,
        Ok(_) => return Err(format!("Cartella non consentita: {request}. Usa una tra: {}", allowed.join("; "))),
        Err(e) => return Err(e),
    };
    if !docker(&["version"]) {
        return Err(WITHOUT_DOCKER.into());
    }
    if !docker(&["image", "inspect", &p.image]) {
        return Err(format!(
            "NON ESEGUITO: l'immagine {0} non è sul PC. Chiedi all'utente se può scaricarla con: docker pull {0}",
            p.image
        ));
    }
    let name = format!("guardiano-{}-{}", std::process::id(), crate::limits::unix_now());
    let mut child = Command::new("docker")
        .args(arguments(&name, &paths::show(&folder), p))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| WITHOUT_DOCKER)?;
    let output_text = child.stdout.take().map(queue);
    let errors = child.stderr.take().map(queue);
    let code = await_done(&mut child, &name, c.max_seconds, cancel);
    let text = |h: Option<std::thread::JoinHandle<String>>| h.and_then(|h| h.join().ok()).unwrap_or_default();
    let report = format!("Uscita:\n{}\nErrori:\n{}", text(output_text).trim(), text(errors).trim());
    match code {
        Ok(0) => Ok(format!("RIUSCITO, senza rete.\n{report}")),
        Ok(n) => Err(format!("FALLITO con codice {n}, senza rete.\n{report}")),
        Err(e) => Err(format!("{e}\n{report}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn always_without_network_and_injected_options() {
        let p = Trial { image: "python:3".into(), command: vec!["python".into(), "--network=host".into()], folder: None };
        let a = arguments("n", "/b", &p);
        assert!(a.windows(2).any(|x| x == ["--network", "none"]));
        assert!(a.contains(&"/b:/bozze:ro".to_string()));
        // Tutto ciò che sceglie Claude sta dopo l'immagine, dove Docker non legge opzioni.
        assert!(a.iter().position(|x| x == "python:3") < a.iter().position(|x| x == "--network=host"));
        for n in ["--privileged", "", "a b", "-v", "a;b"] {
            assert!(!valid_image(n), "{n}");
        }
    }
}
