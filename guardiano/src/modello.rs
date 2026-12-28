//! Un compito alla volta verso llama.cpp, con arresto automatico.
use crate::config::{self, Config, Preferenza};
use crate::conteggio::Token;
use crate::{decisione, hardware, limiti, percorsi, ripetizioni};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub const BYTE_PER_TOKEN: usize = 3; // stima prudente
/// Token al secondo con cui anche un modello lento legge la richiesta.
const LETTURA_MINIMA: u64 = 100;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Richiesta {
    pub compito: String,
    pub contesto: String,
    pub ruolo: String,
    pub file_contesto: Vec<String>,
    pub max_token: Option<u32>,
    pub temperatura: Option<f64>,
    pub ragiona: bool,
    pub file: Option<String>,
    pub sovrascrivi: bool,
    /// Nome o file di un modello dell'elenco.
    pub modello: String,
    /// Una conversazione già pronta, al posto del compito: solo dalla plancia.
    #[serde(skip)]
    pub storia: Vec<Value>,
    /// Lo schema JSON a cui la risposta deve attenersi.
    #[serde(skip)]
    pub schema: Option<Value>,
}

pub struct Fermata {
    pub tipo: &'static str,
    pub testo: String,
}

pub struct Esito {
    pub testo: String,
    pub fermata: Option<Fermata>,
    pub token: u64,
    pub secondi: f64,
    /// Velocità di scrittura, senza il tempo di lettura della richiesta.
    pub token_s: Option<f64>,
    pub consumo: Token,
}

/// Velocità del compito in corso, per la plancia.
fn file_velocita() -> std::path::PathBuf {
    config::cartella().join("velocita.json")
}

pub fn velocita_attuale() -> Option<f64> {
    let v: Value = serde_json::from_str(&fs::read_to_string(file_velocita()).ok()?).ok()?;
    let recente = limiti::adesso().saturating_sub(v["ora"].as_u64()?) <= 3;
    v["token_s"].as_f64().filter(|_| recente)
}

fn al_secondo(pezzi: u64, tempo: Duration) -> Option<f64> {
    let s = tempo.as_secs_f64();
    (pezzi > 0 && s > 0.0).then(|| (pezzi as f64 / s * 10.0).round() / 10.0)
}

// --- Un compito alla volta, anche tra sessioni diverse ---

/// Il blocco appartiene al sistema operativo: si libera da solo se il processo muore.
pub struct Turno(#[allow(dead_code)] File);

/// Riprova per un istante: anche chi controlla lo stato prende il turno per un attimo.
pub fn aspetta_turno() -> Result<Option<Turno>, String> {
    for _ in 0..4 {
        if let Some(t) = prendi_turno()? {
            return Ok(Some(t));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(None)
}

fn lucchetto(nome: &str) -> Result<File, String> {
    let d = config::cartella();
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    File::options().create(true).truncate(false).write(true).open(d.join(nome)).map_err(|e| e.to_string())
}

/// Chi usa la plancia aspetta il turno: finché lo tiene, i compiti di Claude non ne cominciano altri.
pub fn prenota() -> Option<File> {
    lucchetto("prenotato.lock").ok().filter(|f| f.try_lock().is_ok())
}

pub fn prenotato() -> bool {
    lucchetto("prenotato.lock").is_ok_and(|f| matches!(f.try_lock_shared(), Err(fs::TryLockError::WouldBlock)))
}

pub fn prendi_turno() -> Result<Option<Turno>, String> {
    let f = lucchetto("turno.lock")?;
    match f.try_lock() {
        Ok(()) => Ok(Some(Turno(f))),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e.to_string()),
    }
}

// --- HTTP verso questo PC ---

fn collega(c: &Config) -> Result<TcpStream, String> {
    let (host, porta) = config::indirizzo_locale(&c.indirizzo)?;
    let ip: std::net::IpAddr = host.parse().map_err(|_| "indirizzo non valido")?;
    TcpStream::connect_timeout(&(ip, porta).into(), Duration::from_millis(500))
        .map_err(|_| "Il modello locale è spento o non raggiungibile.".to_string())
}

fn spedisci(s: &mut TcpStream, metodo: &str, via: &str, corpo: &str) -> std::io::Result<()> {
    write!(
        s,
        "{metodo} {via} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}",
        corpo.len()
    )
}

/// Legge l'intestazione e restituisce il codice e un lettore del corpo.
fn risposta<R: BufRead + 'static>(mut r: R) -> std::io::Result<(u16, Box<dyn BufRead>)> {
    let mut riga = String::new();
    r.read_line(&mut riga)?;
    let codice = riga.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
    let (mut a_pezzi, mut lunghezza) = (false, None);
    loop {
        riga.clear();
        if r.read_line(&mut riga)? == 0 || riga.trim().is_empty() {
            break;
        }
        let r = riga.to_ascii_lowercase();
        if let Some(v) = r.strip_prefix("content-length:") {
            lunghezza = v.trim().parse::<u64>().ok();
        }
        a_pezzi |= r.starts_with("transfer-encoding:") && r.contains("chunked");
    }
    let corpo: Box<dyn BufRead> = match lunghezza {
        _ if a_pezzi => Box::new(BufReader::new(Pezzi { r, resto: 0, finito: false })),
        Some(n) => Box::new(r.take(n)),
        None => Box::new(r),
    };
    Ok((codice, corpo))
}

/// Decodifica "Transfer-Encoding: chunked".
struct Pezzi<R> {
    r: R,
    resto: u64,
    finito: bool,
}

impl<R: BufRead> Read for Pezzi<R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        while self.resto == 0 && !self.finito {
            let mut riga = String::new();
            if self.r.read_line(&mut riga)? == 0 {
                self.finito = true;
            } else if !riga.trim().is_empty() {
                let n = riga.trim().split(';').next().unwrap_or("");
                self.resto = u64::from_str_radix(n, 16).map_err(std::io::Error::other)?;
                self.finito = self.resto == 0;
            }
        }
        if self.finito {
            return Ok(0);
        }
        let n = (&mut self.r).take(self.resto).read(b)?;
        self.resto -= n as u64;
        if n == 0 {
            self.finito = true;
        }
        Ok(n)
    }
}

fn prendi(c: &Config, via: &str) -> Result<Value, String> {
    let mut s = collega(c)?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(4)));
    spedisci(&mut s, "GET", via, "").map_err(|e| e.to_string())?;
    let (codice, corpo) = risposta(BufReader::new(s)).map_err(|e| e.to_string())?;
    if codice != 200 {
        return Err(format!("Il modello locale risponde con errore {codice}."));
    }
    serde_json::from_reader(corpo.take(5_000_000)).map_err(|e| e.to_string())
}

/// Nome del modello attivo e contesto del server, se dichiarato.
pub fn pronto(c: &Config) -> Result<(String, Option<u64>), String> {
    let m = prendi(c, "/v1/models")?;
    let nome = m["data"][0]["id"].as_str().unwrap_or("sconosciuto").to_string();
    let n = prendi(c, "/props").ok().and_then(|p| p["default_generation_settings"]["n_ctx"].as_u64());
    Ok((nome, n))
}

// --- Generazione ---

pub fn genera(c: &Config, a: &Richiesta, annulla: &AtomicBool, mut avanza: impl FnMut(u64, &str)) -> Result<Esito, String> {
    let mut utente = String::new();
    for f in &a.file_contesto {
        let p = percorsi::da_leggere(f, &c.per_leggere())?;
        if fs::metadata(&p).map_err(|e| format!("{f}: {e}"))?.len() > 200_000 {
            return Err(format!("File troppo grande per il modello locale: {f}"));
        }
        let t = fs::read_to_string(&p).map_err(|e| format!("{f}: {e}"))?;
        utente += &format!("=== {} ===\n{t}\n\n", p.file_name().unwrap_or_default().display());
    }
    if !a.contesto.is_empty() {
        utente += &format!("{}\n\n", a.contesto);
    }
    utente += &a.compito;

    let max = a.max_token.unwrap_or(c.max_token).clamp(1, c.contesto);
    let storia: usize = a.storia.iter().filter_map(|m| m["content"].as_str()).map(str::len).sum();
    let stima = (utente.len() + a.ruolo.len() + storia).div_ceil(BYTE_PER_TOKEN);
    if stima + max as usize > c.contesto as usize {
        return Err(format!(
            "Troppo lungo: circa {stima} token di richiesta più {max} di risposta, su {} disponibili. Dividi il compito.",
            c.contesto
        ));
    }
    let mut messaggi = vec![];
    if !a.ruolo.is_empty() {
        messaggi.push(json!({"role": "system", "content": a.ruolo}));
    }
    messaggi.extend(a.storia.iter().cloned());
    if !utente.is_empty() {
        messaggi.push(json!({"role": "user", "content": utente}));
    }
    let mut corpo = json!({
        "messages": messaggi,
        "max_tokens": max,
        "temperature": a.temperatura.unwrap_or(c.temperatura),
        "stream": true,
        "stream_options": {"include_usage": true},
        "chat_template_kwargs": {"enable_thinking": a.ragiona},
    });
    if let Some(s) = &a.schema {
        corpo["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "risposta", "strict": true, "schema": s}});
    }
    if !c.modello.is_empty() {
        corpo["model"] = json!(c.modello);
    }

    let inizio = Instant::now();
    let mut s = collega(c)?;
    spedisci(&mut s, "POST", "/v1/chat/completions", &corpo.to_string()).map_err(|e| e.to_string())?;
    let chiudi = s.try_clone().map_err(|e| e.to_string())?;
    let (tx, rx) = channel::<Result<String, String>>();
    std::thread::spawn(move || {
        let (codice, mut corpo) = match risposta(BufReader::new(s)) {
            Ok(x) => x,
            Err(e) => return drop(tx.send(Err(e.to_string()))),
        };
        if codice != 200 {
            let mut t = vec![];
            let _ = corpo.take(300).read_to_end(&mut t);
            let t = String::from_utf8_lossy(&t);
            return drop(tx.send(Err(format!("Il modello locale ha risposto con errore {codice}: {t}"))));
        }
        let mut riga = vec![];
        loop {
            riga.clear();
            match corpo.read_until(b'\n', &mut riga) {
                Ok(n) if n > 0 => {
                    if tx.send(Ok(String::from_utf8_lossy(&riga).into_owned())).is_err() {
                        return;
                    }
                }
                _ => return,
            }
        }
    });

    let lettura = stima as u64 / LETTURA_MINIMA;
    let esito = segui(c, max, lettura, inizio, &rx, annulla, &mut avanza);
    // Chiudere il collegamento fa smettere llama.cpp.
    let _ = chiudi.shutdown(Shutdown::Both);
    let _ = fs::remove_file(file_velocita());
    esito
}

fn segui(
    c: &Config,
    max: u32,
    lettura: u64,
    inizio: Instant,
    rx: &std::sync::mpsc::Receiver<Result<String, String>>,
    annulla: &AtomicBool,
    avanza: &mut impl FnMut(u64, &str),
) -> Result<Esito, String> {
    let (mut testo, mut pensiero) = (String::new(), String::new());
    let (mut fine, mut completo) = (None, false);
    let (mut pezzi, mut token) = (0u64, None);
    let (mut primo, mut dichiarata) = (None, None);
    let mut consumo = Token::default();
    let mut finestra = (Instant::now(), 0);
    let (mut ultimo, mut controllo) = (Instant::now(), Instant::now());
    let loop_in = |t: &str| ripetizioni::trova(t, c.loop_ripetizioni, c.loop_novita_minima);

    let fermata = loop {
        if annulla.load(Ordering::Relaxed) {
            break Some(Fermata { tipo: "annullato", testo: "richiesta annullata".into() });
        }
        if inizio.elapsed().as_secs() >= c.secondi_massimi {
            break Some(Fermata { tipo: "tempo", testo: format!("superati {} secondi", c.secondi_massimi) });
        }
        // Prima di scrivere il modello legge la richiesta: più è lunga, più tempo gli serve.
        let silenzio = c.secondi_senza_risposta + if primo.is_none() { lettura } else { 0 };
        if ultimo.elapsed().as_secs() >= silenzio {
            break Some(Fermata { tipo: "silenzio", testo: format!("nessun testo per {silenzio} secondi") });
        }
        // Rilegge le soglie: una modifica nella plancia vale anche a lavoro in corso.
        if controllo.elapsed() >= Duration::from_secs(2) {
            controllo = Instant::now();
            let soglie = config::leggi().unwrap_or_else(|_| c.clone());
            if soglie.preferenza == Preferenza::Cloud {
                break Some(Fermata { tipo: "utente", testo: "scelto Solo cloud nella plancia".into() });
            }
            let p = decisione::pericoli(&soglie, &hardware::leggi(), 0);
            if !p.is_empty() {
                break Some(Fermata { tipo: "hardware", testo: p.join("; ") });
            }
        }
        let riga = match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(r) => r?,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break None,
        };
        let Some(dati) = riga.strip_prefix("data:").map(str::trim) else { continue };
        if dati == "[DONE]" {
            completo = true;
            continue;
        }
        let j: Value = serde_json::from_str(dati).map_err(|e| format!("Risposta non leggibile: {e}"))?;
        if !j["error"].is_null() {
            return Err(format!("Errore del modello locale: {}", j["error"]));
        }
        token = j["usage"]["completion_tokens"].as_u64().or(token);
        if let Some(n) = j["usage"]["prompt_tokens"].as_u64() {
            consumo.cache_letta = j["usage"]["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0).min(n);
            consumo.entrata = n - consumo.cache_letta;
        }
        dichiarata = j["timings"]["predicted_per_second"].as_f64().filter(|v| v.is_finite()).or(dichiarata);
        let s = &j["choices"][0];
        if let Some(f) = s["finish_reason"].as_str() {
            fine = Some(f.to_string());
        }
        let nuovo = s["delta"]["content"].as_str().unwrap_or("");
        let pensato = s["delta"]["reasoning_content"].as_str().unwrap_or("");
        if nuovo.is_empty() && pensato.is_empty() {
            continue;
        }
        ultimo = Instant::now();
        testo += nuovo;
        pensiero += pensato;
        pezzi += 1;
        if primo.is_none() {
            primo = Some(ultimo);
            finestra = (ultimo, pezzi);
        }
        if finestra.0.elapsed() >= Duration::from_secs(1) {
            let v = json!({"ora": limiti::adesso(), "token_s": al_secondo(pezzi - finestra.1, finestra.0.elapsed())});
            let _ = config::scrivi_intero(&file_velocita(), &v.to_string());
            finestra = (Instant::now(), pezzi);
        }
        if pezzi.is_multiple_of(20)
            && let Some(l) = loop_in(if nuovo.is_empty() { &pensiero } else { &testo })
        {
            break Some(Fermata { tipo: "loop", testo: l });
        }
        avanza(pezzi, nuovo);
    };
    let fermata = fermata.or_else(|| {
        let f = |tipo, testo: String| Some(Fermata { tipo, testo });
        if let Some(l) = loop_in(&testo) {
            f("loop", l)
        } else if fine.as_deref() == Some("length") {
            f("tagliato", format!("raggiunto il limite di {max} token"))
        } else if fine.is_none() && !completo {
            f("interrotto", "la risposta si è interrotta a metà".into())
        } else if testo.trim().is_empty() {
            f("vuoto", "nessun testo nella risposta".into())
        } else {
            None
        }
    });
    // Quella misurata da llama.cpp, oppure i pezzi arrivati dopo il primo.
    let misurata = primo.and_then(|p| al_secondo(pezzi - 1, ultimo.duration_since(p)));
    let token_s = dichiarata.map(|v: f64| (v * 10.0).round() / 10.0).or(misurata);
    let token = token.unwrap_or(pezzi);
    consumo.uscita = token;
    Ok(Esito { testo, fermata, token, secondi: inizio.elapsed().as_secs_f64(), token_s, consumo })
}

/// Se la risposta contiene un solo blocco di codice, tiene solo quello.
pub fn solo_codice(t: &str) -> Option<String> {
    let righe: Vec<&str> = t.trim().lines().collect();
    let segni: Vec<usize> = (0..righe.len()).filter(|&i| righe[i].starts_with("```")).collect();
    let utili = match segni[..] {
        [] => &righe[..],
        [a, b] => &righe[a + 1..b],
        _ => return None,
    };
    Some(utili.join("\n") + "\n")
}
