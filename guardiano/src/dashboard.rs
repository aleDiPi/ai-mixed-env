//! Pagina di controllo. Da sola è raggiungibile solo da questo PC; per gli altri dispositivi
//! della rete vedi `network`.
//! Ogni avvio crea una chiave nuova, presente solo nel link aperto nel browser:
//! senza chiave né altri siti né altri programmi possono leggere o cambiare i parametri.
use crate::config::{self, Config};
use crate::limits::{self, Window};
use crate::{compare, updates, queue, shortcut, recommendations, counting, decision, direct, catalog, firewall, hardware, tray_icon, instructions, images, model, engine, log_store, network, scores, story, tuning, usage_level, version};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Request, Response, Server};

const PAGE: &str = include_str!("plancia.html");
const KNIGHT: &str = include_str!("../icone/cavaliere.svg");
/// La pagina chiede lo stato ogni 3 secondi, o una volta al minuto se è nascosta.
/// Se tace più a lungo è stata chiusa e il programma libera la memoria.
const SILENCE: Duration = Duration::from_secs(150);
/// Chiudendosi, la pagina avvisa. Una breve attesa distingue la chiusura dal ricaricamento.
const AFTER_CLOSING: Duration = Duration::from_secs(5);

fn key() -> &'static str {
    static K: OnceLock<String> = OnceLock::new();
    K.get_or_init(|| random_text(24))
}

pub fn random_text(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).expect("il sistema non fornisce numeri casuali");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Avvia la plancia come programma separato, che sopravvive alla sessione di Claude.
pub fn open_detached() -> Result<String, String> {
    detached(&["plancia"])?;
    Ok("La plancia si sta aprendo nel browser dell'utente.".into())
}

pub fn detached(arguments: &[&str]) -> Result<(), String> {
    detached_program(&std::env::current_exe().map_err(|e| e.to_string())?, arguments)
}

pub fn detached_program(program: &Path, arguments: &[&str]) -> Result<(), String> {
    let mut c = Command::new(program);
    c.args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Restare nella cartella del progetto impedirebbe a Windows di spostarla o eliminarla.
    let home = config::folder();
    if std::fs::create_dir_all(&home).is_ok() {
        c.current_dir(home);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c.spawn().map_err(|e| format!("Non riesco ad avviare il Guardiano: {e}"))?;
    Ok(())
}

fn open_browser(url: &str) {
    if std::env::var_os("GUARDIANO_SENZA_BROWSER").is_some() {
        return;
    }
    #[cfg(windows)]
    let (p, a) = ("rundll32", vec!["url.dll,FileProtocolHandler", url]);
    #[cfg(target_os = "macos")]
    let (p, a) = ("open", vec![url]);
    #[cfg(all(unix, not(target_os = "macos")))]
    let (p, a) = ("xdg-open", vec![url]);
    let _ = Command::new(p).args(a).spawn();
}

/// Avvio senza pagina: prende solo l'accesso dalla rete da una versione precedente.
pub const SUCCEED: &str = "--subentra";

pub fn run(only_succeed: bool) -> Result<(), String> {
    network::remember_program();
    if only_succeed {
        network::succeed()?;
    }
    let s = Server::http("127.0.0.1:0").map_err(|e| format!("Non riesco ad aprire la plancia: {e}"))?;
    let address = s.server_addr().to_ip().ok_or("porta sconosciuta")?;
    let url = format!("http://{address}/#{}", key());
    println!("Plancia aperta: {url}\nChiudi questa finestra per spegnerla.");
    if !only_succeed {
        open_browser(&url);
        // I dispositivi già collegati passano alla plancia aperta per ultima, quindi alla versione nuova.
        std::thread::spawn(network::succeed);
    }
    let _ = firewall::run("verifica".into());
    std::thread::spawn(images::clean_leftovers);
    std::thread::spawn(counting::follow);
    std::thread::spawn(limits::follow);
    std::thread::spawn(updates::follow);
    // Finché è aperta conta come una sessione: può accendere un modello e lo spegne da sola.
    let session = tray_icon::mark_session();
    std::thread::spawn(engine::watch);
    let mut close_at = Instant::now() + if only_succeed { AFTER_CLOSING } else { SILENCE };
    while Instant::now() < close_at || network::alive() {
        let waiting = close_at.saturating_duration_since(Instant::now()).clamp(Duration::from_secs(1), SILENCE);
        match s.recv_timeout(waiting) {
            Ok(Some(r)) => {
                close_at = Instant::now() + if r.url() == "/api/chiusa" { AFTER_CLOSING } else { SILENCE };
                handle(r, address, false);
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }
    network::turn_off();
    direct::conclude();
    drop(session);
    tray_icon::if_last_session(engine::close);
    Ok(())
}

fn http_header(r: &Request, name: &'static str) -> Option<String> {
    r.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.to_string())
}

/// `from_network`: la richiesta arriva da un altro dispositivo, non da questo PC.
pub fn handle(mut r: Request, address: SocketAddr, from_network: bool) {
    // Le richieste si elaborano una alla volta, anche se arrivano da più dispositivi.
    static SERIAL: Mutex<()> = Mutex::new(());
    let host = address.to_string();
    let via = r.url().to_string();
    let given = http_header(&r, "X-Guardiano").unwrap_or_default();
    let peer = r.remote_addr().map(|a| a.ip());
    let known = || if from_network { network::recognize(&given) } else { network::same(&given, key()).then_some(0) };
    // Il controllo di Host blocca i siti che si fingono questo indirizzo.
    let (code, category, text) = if http_header(&r, "Host").as_deref() != Some(&host) {
        (403, "text/plain", b"Indirizzo non consentito".to_vec())
    } else if from_network && !peer.is_some_and(network::is_neighbor) {
        (403, "text/plain", b"Rete non consentita".to_vec())
    } else if r.method() == &Method::Get && via == "/" {
        (200, "text/html", PAGE.replacen("<!--cavaliere-->", KNIGHT, 1).into_bytes())
    } else if let (true, "/api/entra", Method::Post, Some(ip)) = (from_network, via.as_str(), r.method(), peer) {
        // Il codice del link viaggia al posto della chiave: qui il corpo non si legge.
        match network::enter(&given, &http_header(&r, "User-Agent").unwrap_or_default(), ip) {
            Ok(k) => (200, "application/json", json!({"chiave": k}).to_string().into_bytes()),
            Err(e) => (403, "text/plain", e.into_bytes()),
        }
    } else if let Some(caller) = known() {
        // Solo l'immagine di partenza supera il milione di byte e non è testo.
        let start = via.strip_prefix("/api/confronto/partenza/").filter(|_| r.method() == &Method::Post);
        let mut payload = vec![];
        let _ = r.as_reader().take(if start.is_some() { compare::MAX_START + 1 } else { 1_000_000 }).read_to_end(&mut payload);
        let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        network::set_caller(caller);
        let outcome = if let Some(n) = start {
            compare::receive_start(n, payload).map(|v| (200, "application/json", v.to_string().into_bytes()))
        } else if via == "/api/immagine" && r.method() == &Method::Get {
            direct::last_one().map(|b| (200, "image/png", b))
        } else if let Some(n) = via.strip_prefix("/api/storia/") {
            story::image(n).map(|b| (200, "image/png", b))
        } else if let Some(n) = via.strip_prefix("/api/confronto/") {
            compare::image(n).map(|b| (200, "image/png", b))
        } else {
            api(r.method(), &via, &String::from_utf8(payload).unwrap_or_default()).map(|v| (200, "application/json", v.to_string().into_bytes()))
        };
        outcome.unwrap_or_else(|e| (400, "text/plain", e.into_bytes()))
    } else if from_network && network::moved() {
        // Non è un rifiuto: tra un attimo risponde l'altra plancia, con le stesse chiavi.
        (503, "text/plain", "Il Guardiano sta passando alla versione nuova".into())
    } else {
        let hint = if from_network { "Accesso chiuso: chiedi un link nuovo dal PC" } else { "Chiave non valida: riapri la plancia" };
        (403, "text/plain", hint.into())
    };
    let headers = [
        ("Content-Type", format!("{category}; charset=utf-8")),
        ("Cache-Control", "no-store".into()),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Referrer-Policy", "no-referrer".into()),
        ("Content-Security-Policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; img-src data: blob:; form-action 'none'; base-uri 'none'; frame-ancestors 'none'".into()),
    ];
    if from_network {
        // Un collegamento per richiesta: se restasse aperto, dopo il passaggio a una versione nuova
        // il dispositivo continuerebbe a parlare con questa. tiny_http non lascia dirlo.
        let mut t = format!("HTTP/1.1 {code} -\r\nConnection: close\r\nContent-Length: {}\r\n", text.len());
        for (n, v) in headers {
            t += &format!("{n}: {v}\r\n");
        }
        let mut w = r.into_writer();
        let _ = w.write_all(t.as_bytes()).and_then(|()| w.write_all(b"\r\n")).and_then(|()| w.write_all(&text)).and_then(|()| w.flush());
        return;
    }
    let mut reply = Response::from_data(text).with_status_code(code);
    for (n, v) in headers {
        if let Ok(h) = Header::from_bytes(n, v) {
            reply.add_header(h);
        }
    }
    let _ = r.respond(reply);
}

fn api(http_method: &Method, via: &str, body: &str) -> Result<Value, String> {
    let read_current = || serde_json::from_str::<Value>(body).map_err(|e| format!("Dati non validi: {e}"));
    match (http_method, via) {
        (Method::Get, "/api/stato") => state(),
        (Method::Get, "/api/config") => {
            let (c, _) = read_or_default();
            let scores: serde_json::Map<String, Value> = c.of_category(catalog::Category::Images).filter_map(|m| Some((m.file.clone(), json!(scores::read(&m.file)?)))).collect();
            Ok(json!({"config": c, "punteggi": scores, "consigli": recommendations::for_this_pc(&c), "tetti": recommendations::caps(&c)}))
        }
        (Method::Post, "/api/config") => {
            let c: Config = serde_json::from_value(read_current()?).map_err(|e| format!("Dati non validi: {e}"))?;
            if network::caller() > 0 {
                network::allowed_from_device(&json!(read_or_default().0), &json!(c))?;
            }
            config::write_current(&c)?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/limiti") => {
            let v = read_current()?;
            let time_now = limits::unix_now();
            let f = |name: &str, maximum: f64| -> Result<Option<Window>, String> {
                let Some(percent) = v[name]["percento"].as_f64() else { return Ok(None) };
                let hours = v[name]["ore"].as_f64().unwrap_or(maximum);
                if !(0.0..=100.0).contains(&percent) || !(0.0..=maximum).contains(&hours) {
                    return Err(format!("Percentuale tra 0 e 100, ore tra 0 e {maximum}."));
                }
                Ok(Some(Window { percent, reset_at: time_now + (hours * 3600.0) as u64, read_at: time_now, source: "a mano".into() }))
            };
            let (five_hours, week) = (f("cinque_ore", 5.0)?, f("settimana", 168.0)?);
            limits::change(|l| {
                l.five_hours = five_hours.or(l.five_hours.take());
                l.week = week.or(l.week.take());
            })?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/coda") => {
            queue::cancel(read_current()?["annulla"].as_u64().ok_or("Manca il numero.")?)?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/token") => {
            let v = read_current()?;
            let from_pos = |n: &str| v[n].as_u64().ok_or("Manca l'inizio del periodo.");
            let (today, week) = (from_pos("oggi")?, from_pos("settimana")?);
            let mut s = counting::state(today, week);
            s["immagini"] = log_store::images(today, week);
            Ok(s)
        }
        (Method::Post, "/api/firewall") => {
            firewall::run(read_current()?["azione"].as_str().unwrap_or("").into())?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/taratura") => {
            match read_current()?["azione"].as_str() {
                Some("ferma") => tuning::stop()?,
                Some(which) => {
                    config::read_current()?.choose(which, catalog::Category::Text)?;
                    detached(&["taratura", which])?;
                }
                None => return Err("Azione sconosciuta".into()),
            }
            Ok(json!({"ok": true}))
        }
        (Method::Get, "/api/istruzioni") => Ok(instructions::catalog()),
        (Method::Post, "/api/istruzioni") => instructions::save(read_current()?),
        (Method::Get, "/api/diretto") => Ok(direct::state()),
        (Method::Post, "/api/scalda") => direct::warm_up(),
        (Method::Post, "/api/traduci") => direct::translate(read_current()?),
        (Method::Post, "/api/chat") => direct::chat(read_current()?),
        (Method::Post, "/api/immagine") => direct::image(read_current()?),
        (Method::Get, "/api/confronto") => Ok(compare::state()),
        (Method::Post, "/api/confronto") => compare::create_new_item(read_current()?),
        (Method::Get, "/api/storia") => Ok(story::state()),
        (Method::Post, "/api/storia") => story::create_new_item(read_current()?),
        (Method::Post, "/api/sceneggiatura") => story::revise(read_current()?),
        (Method::Post, "/api/prosegui") => story::resume(read_current()?),
        (Method::Post, "/api/scena") => story::redo(read_current()?),
        (Method::Post, "/api/cerca") => {
            let v = read_current()?;
            let place = v["percorso"].as_str().unwrap_or("");
            if network::caller() > 0 && network::on_another_computer(place) {
                return Err("Da un altro dispositivo non si possono indicare percorsi di rete.".into());
            }
            catalog::search(place)
        }
        (Method::Post, "/api/rete") => network::command(&read_current()?),
        (Method::Post, "/api/ferma") => {
            direct::stop();
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/collegamento") => {
            shortcut::create_new_item(false)?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/aggiorna") => {
            updates::run()?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/chiusa") => Ok(json!({"ok": true})),
        _ => Err("Richiesta sconosciuta".into()),
    }
}

/// Un file rovinato non deve impedire di aprire la plancia e correggerlo.
fn read_or_default() -> (Config, Option<String>) {
    match config::read_current() {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(e)),
    }
}

pub fn state() -> Result<Value, String> {
    let (c, error) = read_or_default();
    let in_use = model::take_turn()?.is_none();
    let mut l = hardware::read_current();
    let lim = limits::read_current();
    let is_on = model::ready(&c);
    engine::complete(&mut l, is_on.is_ok());
    let mut d = decision::decide(&c, &l, &lim, in_use);
    let (level, usage_level) = engine::next_level(&c, &d);
    let v = usage_level::apply(&c, usage_level, c.for_level(level));
    // La plancia mostra solo ciò che si può fare con i modelli presenti.
    let actions = json!({"chat": is_on.is_ok() || engine::managed(&c), "immagine": images::installed(&c)});
    let model = match is_on {
        Ok((name, context)) => json!({"nome": name, "contesto": context, "in_uso": in_use, "file": engine::loaded()}),
        Err(_) if engine::managed(&c) => json!({"riposo": true, "in_uso": in_use}),
        Err(e) => {
            d.without_model(&e);
            json!({"errore": e})
        }
    };
    if let Some(e) = error {
        d.choice = decision::Choice::Cloud;
        d.reasons = vec![e, "Conferma una modifica qualsiasi per ripartire dai valori predefiniti".into()];
    }
    Ok(json!({
        "decisione": d, "hardware": l, "limiti": lim, "modello": model,
        "scrive": c.for_writing(), "legge": c.for_reading(),
        "uso": {"attivo": usage_level, "contesto": v.context, "max_token": v.max_token, "spegni_dopo_min": v.turn_off_after_min},
        "versione": version::LABEL, "versione_nuova": version::newest_installed(),
        "versione_pubblicata": version::published(), "aggiornamenti": updates::state(),
        "registro": log_store::last_ones(12), "ora": limits::unix_now(), "firewall": firewall::last_item(),
        "azioni": actions, "diretto": direct::state(), "collegamento": shortcut::present(), "windows": cfg!(windows),
        "coda": queue::state(), "rete": network::state(), "config_ora": config::changed_at(), "taratura": tuning::state(&c, in_use), "token_s": model::current_speed().filter(|_| in_use),
    }))
}
