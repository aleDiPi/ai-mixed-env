//! Un compito alla volta verso llama.cpp, con arresto automatico.
use crate::config::{self, Config, Preference};
use crate::counting::Token;
use crate::{decision, hardware, limits, paths, repetitions};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub const BYTES_PER_TOKEN: usize = 3; // stima prudente
/// Token al secondo con cui anche un modello lento legge la richiesta.
const MIN_READ: u64 = 100;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct TaskRequest {
    #[serde(rename = "compito")]
    pub task: String,
    #[serde(rename = "contesto")]
    pub context: String,
    #[serde(rename = "ruolo")]
    pub role: String,
    #[serde(rename = "file_contesto")]
    pub context_files: Vec<String>,
    pub max_token: Option<u32>,
    #[serde(rename = "temperatura")]
    pub temperature: Option<f64>,
    #[serde(rename = "ragiona")]
    pub reason_first: bool,
    pub file: Option<String>,
    #[serde(rename = "sovrascrivi")]
    pub overwrite: bool,
    /// Nome o file di un modello dell'elenco.
    #[serde(rename = "modello")]
    pub model: String,
    /// Una conversazione già pronta, al posto del compito: solo dalla plancia.
    #[serde(skip)]
    pub story: Vec<Value>,
    /// Lo schema JSON a cui la risposta deve attenersi.
    #[serde(skip)]
    pub schema: Option<Value>,
}

pub struct Stopped {
    pub category: &'static str,
    pub text: String,
}

pub struct Outcome {
    pub text: String,
    pub stopped: Option<Stopped>,
    pub token: u64,
    pub seconds: f64,
    /// Velocità di scrittura, senza il tempo di lettura della richiesta.
    pub tokens_per_s: Option<f64>,
    pub consumption: Token,
}

/// Velocità del compito in corso, per la plancia.
fn speed_file() -> std::path::PathBuf {
    config::folder().join("velocita.json")
}

pub fn current_speed() -> Option<f64> {
    let v: Value = serde_json::from_str(&fs::read_to_string(speed_file()).ok()?).ok()?;
    let recent = limits::unix_now().saturating_sub(v["ora"].as_u64()?) <= 3;
    v["token_s"].as_f64().filter(|_| recent)
}

fn per_second(chunks: u64, time_limit: Duration) -> Option<f64> {
    let s = time_limit.as_secs_f64();
    (chunks > 0 && s > 0.0).then(|| (chunks as f64 / s * 10.0).round() / 10.0)
}

// --- Un compito alla volta, anche tra sessioni diverse ---

/// Il blocco appartiene al sistema operativo: si libera da solo se il processo muore.
pub struct Turn(#[allow(dead_code)] File);

/// Riprova per un istante: anche chi controlla lo stato prende il turno per un attimo.
pub fn wait_for_turn() -> Result<Option<Turn>, String> {
    for _ in 0..4 {
        if let Some(t) = take_turn()? {
            return Ok(Some(t));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(None)
}

fn padlock(name: &str) -> Result<File, String> {
    let d = config::folder();
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    File::options().create(true).truncate(false).write(true).open(d.join(name)).map_err(|e| e.to_string())
}

/// Chi usa la plancia aspetta il turno: finché lo tiene, i compiti di Claude non ne cominciano altri.
pub fn reserve() -> Option<File> {
    padlock("prenotato.lock").ok().filter(|f| f.try_lock().is_ok())
}

pub fn reserved() -> bool {
    padlock("prenotato.lock").is_ok_and(|f| matches!(f.try_lock_shared(), Err(fs::TryLockError::WouldBlock)))
}

pub fn take_turn() -> Result<Option<Turn>, String> {
    let f = padlock("turno.lock")?;
    match f.try_lock() {
        Ok(()) => Ok(Some(Turn(f))),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e.to_string()),
    }
}

// --- HTTP verso questo PC ---

fn connect(c: &Config) -> Result<TcpStream, String> {
    let (host, port_number) = config::local_address(&c.address)?;
    let ip: std::net::IpAddr = host.parse().map_err(|_| "indirizzo non valido")?;
    TcpStream::connect_timeout(&(ip, port_number).into(), Duration::from_millis(500))
        .map_err(|_| "Il modello locale è spento o non raggiungibile.".to_string())
}

fn dispatch(s: &mut TcpStream, http_method: &str, via: &str, body: &str) -> std::io::Result<()> {
    write!(
        s,
        "{http_method} {via} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Legge l'intestazione e restituisce il codice e un lettore del corpo.
fn reply<R: BufRead + 'static>(mut r: R) -> std::io::Result<(u16, Box<dyn BufRead>)> {
    let mut line_text = String::new();
    r.read_line(&mut line_text)?;
    let code = line_text.split_whitespace().nth(1).and_then(|x| x.parse().ok()).unwrap_or(0);
    let (mut in_chunks, mut length) = (false, None);
    loop {
        line_text.clear();
        if r.read_line(&mut line_text)? == 0 || line_text.trim().is_empty() {
            break;
        }
        let r = line_text.to_ascii_lowercase();
        if let Some(v) = r.strip_prefix("content-length:") {
            length = v.trim().parse::<u64>().ok();
        }
        in_chunks |= r.starts_with("transfer-encoding:") && r.contains("chunked");
    }
    let body: Box<dyn BufRead> = match length {
        _ if in_chunks => Box::new(BufReader::new(Chunks { r, rest: 0, finished_one: false })),
        Some(n) => Box::new(r.take(n)),
        None => Box::new(r),
    };
    Ok((code, body))
}

/// Decodifica "Transfer-Encoding: chunked".
struct Chunks<R> {
    r: R,
    rest: u64,
    finished_one: bool,
}

impl<R: BufRead> Read for Chunks<R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        while self.rest == 0 && !self.finished_one {
            let mut line_text = String::new();
            if self.r.read_line(&mut line_text)? == 0 {
                self.finished_one = true;
            } else if !line_text.trim().is_empty() {
                let n = line_text.trim().split(';').next().unwrap_or("");
                self.rest = u64::from_str_radix(n, 16).map_err(std::io::Error::other)?;
                self.finished_one = self.rest == 0;
            }
        }
        if self.finished_one {
            return Ok(0);
        }
        let n = (&mut self.r).take(self.rest).read(b)?;
        self.rest -= n as u64;
        if n == 0 {
            self.finished_one = true;
        }
        Ok(n)
    }
}

fn take_next(c: &Config, via: &str) -> Result<Value, String> {
    let mut s = connect(c)?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(4)));
    dispatch(&mut s, "GET", via, "").map_err(|e| e.to_string())?;
    let (code, body) = reply(BufReader::new(s)).map_err(|e| e.to_string())?;
    if code != 200 {
        return Err(format!("Il modello locale risponde con errore {code}."));
    }
    serde_json::from_reader(body.take(5_000_000)).map_err(|e| e.to_string())
}

/// Nome del modello attivo e contesto del server, se dichiarato.
pub fn ready(c: &Config) -> Result<(String, Option<u64>), String> {
    let m = take_next(c, "/v1/models")?;
    let name = m["data"][0]["id"].as_str().unwrap_or("sconosciuto").to_string();
    let n = take_next(c, "/props").ok().and_then(|p| p["default_generation_settings"]["n_ctx"].as_u64());
    Ok((name, n))
}

// --- Generazione ---

pub fn generate(c: &Config, a: &TaskRequest, cancel: &AtomicBool, mut advance: impl FnMut(u64, &str)) -> Result<Outcome, String> {
    let mut user = String::new();
    for f in &a.context_files {
        let p = paths::to_read(f, &c.for_reading())?;
        if fs::metadata(&p).map_err(|e| format!("{f}: {e}"))?.len() > 200_000 {
            return Err(format!("File troppo grande per il modello locale: {f}"));
        }
        let t = fs::read_to_string(&p).map_err(|e| format!("{f}: {e}"))?;
        user += &format!("=== {} ===\n{t}\n\n", p.file_name().unwrap_or_default().display());
    }
    if !a.context.is_empty() {
        user += &format!("{}\n\n", a.context);
    }
    user += &a.task;

    let max = a.max_token.unwrap_or(c.max_token).clamp(1, c.context);
    let story: usize = a.story.iter().filter_map(|m| m["content"].as_str()).map(str::len).sum();
    let estimate = (user.len() + a.role.len() + story).div_ceil(BYTES_PER_TOKEN);
    if estimate + max as usize > c.context as usize {
        return Err(format!(
            "Troppo lungo: circa {estimate} token di richiesta più {max} di risposta, su {} disponibili. Dividi il compito.",
            c.context
        ));
    }
    let mut messages = vec![];
    if !a.role.is_empty() {
        messages.push(json!({"role": "system", "content": a.role}));
    }
    messages.extend(a.story.iter().cloned());
    if !user.is_empty() {
        messages.push(json!({"role": "user", "content": user}));
    }
    let mut body = json!({
        "messages": messages,
        "max_tokens": max,
        "temperature": a.temperature.unwrap_or(c.temperature),
        "stream": true,
        "stream_options": {"include_usage": true},
        "chat_template_kwargs": {"enable_thinking": a.reason_first},
    });
    if let Some(s) = &a.schema {
        body["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "risposta", "strict": true, "schema": s}});
    }
    if !c.model.is_empty() {
        body["model"] = json!(c.model);
    }

    let started = Instant::now();
    let mut s = connect(c)?;
    dispatch(&mut s, "POST", "/v1/chat/completions", &body.to_string()).map_err(|e| e.to_string())?;
    let close = s.try_clone().map_err(|e| e.to_string())?;
    let (tx, rx) = channel::<Result<String, String>>();
    std::thread::spawn(move || {
        let (code, mut body) = match reply(BufReader::new(s)) {
            Ok(x) => x,
            Err(e) => return drop(tx.send(Err(e.to_string()))),
        };
        if code != 200 {
            let mut t = vec![];
            let _ = body.take(300).read_to_end(&mut t);
            let t = String::from_utf8_lossy(&t);
            return drop(tx.send(Err(format!("Il modello locale ha risposto con errore {code}: {t}"))));
        }
        let mut line_text = vec![];
        loop {
            line_text.clear();
            match body.read_until(b'\n', &mut line_text) {
                Ok(n) if n > 0 => {
                    if tx.send(Ok(String::from_utf8_lossy(&line_text).into_owned())).is_err() {
                        return;
                    }
                }
                _ => return,
            }
        }
    });

    let reading = estimate as u64 / MIN_READ;
    let outcome = follow(c, max, reading, started, &rx, cancel, &mut advance);
    // Chiudere il collegamento fa smettere llama.cpp.
    let _ = close.shutdown(Shutdown::Both);
    let _ = fs::remove_file(speed_file());
    outcome
}

fn follow(
    c: &Config,
    max: u32,
    reading: u64,
    started: Instant,
    rx: &std::sync::mpsc::Receiver<Result<String, String>>,
    cancel: &AtomicBool,
    advance: &mut impl FnMut(u64, &str),
) -> Result<Outcome, String> {
    let (mut text, mut thought) = (String::new(), String::new());
    let (mut end_pos, mut full) = (None, false);
    let (mut chunks, mut token) = (0u64, None);
    let (mut first_one, mut declared) = (None, None);
    let mut consumption = Token::default();
    let mut window = (Instant::now(), 0);
    let (mut last_item, mut check) = (Instant::now(), Instant::now());
    let loop_in = |t: &str| repetitions::find_model(t, c.loop_repetitions, c.loop_min_novelty);

    let stopped = loop {
        if cancel.load(Ordering::Relaxed) {
            break Some(Stopped { category: "annullato", text: "richiesta annullata".into() });
        }
        if started.elapsed().as_secs() >= c.max_seconds {
            break Some(Stopped { category: "tempo", text: format!("superati {} secondi", c.max_seconds) });
        }
        // Prima di scrivere il modello legge la richiesta: più è lunga, più tempo gli serve.
        let silence = c.seconds_without_reply + if first_one.is_none() { reading } else { 0 };
        if last_item.elapsed().as_secs() >= silence {
            break Some(Stopped { category: "silenzio", text: format!("nessun testo per {silence} secondi") });
        }
        // Rilegge le soglie: una modifica nella plancia vale anche a lavoro in corso.
        if check.elapsed() >= Duration::from_secs(2) {
            check = Instant::now();
            let thresholds = config::read_current().unwrap_or_else(|_| c.clone());
            if thresholds.preference == Preference::Cloud {
                break Some(Stopped { category: "utente", text: "scelto Solo cloud nella plancia".into() });
            }
            let p = decision::dangers(&thresholds, &hardware::read_current(), 0);
            if !p.is_empty() {
                break Some(Stopped { category: "hardware", text: p.join("; ") });
            }
        }
        let line_text = match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(r) => r?,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break None,
        };
        let Some(payload) = line_text.strip_prefix("data:").map(str::trim) else { continue };
        if payload == "[DONE]" {
            full = true;
            continue;
        }
        let j: Value = serde_json::from_str(payload).map_err(|e| format!("Risposta non leggibile: {e}"))?;
        if !j["error"].is_null() {
            return Err(format!("Errore del modello locale: {}", j["error"]));
        }
        token = j["usage"]["completion_tokens"].as_u64().or(token);
        if let Some(n) = j["usage"]["prompt_tokens"].as_u64() {
            consumption.cache_read = j["usage"]["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0).min(n);
            consumption.input = n - consumption.cache_read;
        }
        declared = j["timings"]["predicted_per_second"].as_f64().filter(|v| v.is_finite()).or(declared);
        let s = &j["choices"][0];
        if let Some(f) = s["finish_reason"].as_str() {
            end_pos = Some(f.to_string());
        }
        let new_one = s["delta"]["content"].as_str().unwrap_or("");
        let thought_text = s["delta"]["reasoning_content"].as_str().unwrap_or("");
        if new_one.is_empty() && thought_text.is_empty() {
            continue;
        }
        last_item = Instant::now();
        text += new_one;
        thought += thought_text;
        chunks += 1;
        if first_one.is_none() {
            first_one = Some(last_item);
            window = (last_item, chunks);
        }
        if window.0.elapsed() >= Duration::from_secs(1) {
            let v = json!({"ora": limits::unix_now(), "token_s": per_second(chunks - window.1, window.0.elapsed())});
            let _ = config::write_whole(&speed_file(), &v.to_string());
            window = (Instant::now(), chunks);
        }
        if chunks.is_multiple_of(20)
            && let Some(l) = loop_in(if new_one.is_empty() { &thought } else { &text })
        {
            break Some(Stopped { category: "loop", text: l });
        }
        advance(chunks, new_one);
    };
    let stopped = stopped.or_else(|| {
        let f = |category, text: String| Some(Stopped { category, text });
        if let Some(l) = loop_in(&text) {
            f("loop", l)
        } else if end_pos.as_deref() == Some("length") {
            f("tagliato", format!("raggiunto il limite di {max} token"))
        } else if end_pos.is_none() && !full {
            f("interrotto", "la risposta si è interrotta a metà".into())
        } else if text.trim().is_empty() {
            f("vuoto", "nessun testo nella risposta".into())
        } else {
            None
        }
    });
    // Quella misurata da llama.cpp, oppure i pezzi arrivati dopo il primo.
    let measured = first_one.and_then(|p| per_second(chunks - 1, last_item.duration_since(p)));
    let tokens_per_s = declared.map(|v: f64| (v * 10.0).round() / 10.0).or(measured);
    let token = token.unwrap_or(chunks);
    consumption.output_text = token;
    Ok(Outcome { text, stopped, token, seconds: started.elapsed().as_secs_f64(), tokens_per_s, consumption })
}

/// Se la risposta contiene un solo blocco di codice, tiene solo quello.
pub fn code_only(t: &str) -> Option<String> {
    let rows: Vec<&str> = t.trim().lines().collect();
    let marks: Vec<usize> = (0..rows.len()).filter(|&i| rows[i].starts_with("```")).collect();
    let useful = match marks[..] {
        [] => &rows[..],
        [a, b] => &rows[a + 1..b],
        _ => return None,
    };
    Some(useful.join("\n") + "\n")
}
