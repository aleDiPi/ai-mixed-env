//! Pagina di controllo, raggiungibile solo da questo PC.
//! Ogni avvio crea una chiave nuova, presente solo nel link aperto nel browser:
//! senza chiave né altri siti né altri programmi possono leggere o cambiare i parametri.
use crate::config::{self, Config};
use crate::limits::{self, Window};
use crate::{compare, updates, queue, shortcut, recommendations, counting, decision, direct, catalog, firewall, hardware, tray_icon, instructions, images, model, engine, log_store, story, tuning, usage_level, version};
use serde_json::{Value, json};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;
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
    K.get_or_init(|| {
        let mut b = [0u8; 24];
        getrandom::fill(&mut b).expect("il sistema non fornisce numeri casuali");
        b.iter().map(|x| format!("{x:02x}")).collect()
    })
}

/// Avvia la plancia come programma separato, che sopravvive alla sessione di Claude.
pub fn open_detached() -> Result<String, String> {
    detached(&["plancia"])?;
    Ok("La plancia si sta aprendo nel browser dell'utente.".into())
}

pub fn detached(arguments: &[&str]) -> Result<(), String> {
    let io = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = Command::new(io);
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

pub fn run() -> Result<(), String> {
    let s = Server::http("127.0.0.1:0").map_err(|e| format!("Non riesco ad aprire la plancia: {e}"))?;
    let port_number = s.server_addr().to_ip().ok_or("porta sconosciuta")?.port();
    let url = format!("http://127.0.0.1:{port_number}/#{}", key());
    println!("Plancia aperta: {url}\nChiudi questa finestra per spegnerla.");
    open_browser(&url);
    let _ = firewall::run("verifica".into());
    std::thread::spawn(counting::follow);
    std::thread::spawn(limits::follow);
    std::thread::spawn(updates::follow);
    // Finché è aperta conta come una sessione: può accendere un modello e lo spegne da sola.
    let session = tray_icon::mark_session();
    std::thread::spawn(engine::watch);
    let mut waiting = SILENCE;
    while let Ok(Some(r)) = s.recv_timeout(waiting) {
        waiting = if r.url() == "/api/chiusa" { AFTER_CLOSING } else { SILENCE };
        handle(r, port_number);
    }
    direct::conclude();
    drop(session);
    tray_icon::if_last_session(engine::close);
    Ok(())
}

fn http_header(r: &Request, name: &'static str) -> Option<String> {
    r.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.to_string())
}

fn handle(mut r: Request, port_number: u16) {
    let host = format!("127.0.0.1:{port_number}");
    let via = r.url().to_string();
    // Il controllo di Host blocca i siti che si fingono questo indirizzo.
    let (code, category, text) = if http_header(&r, "Host").as_deref() != Some(&host) {
        (403, "text/plain", b"Indirizzo non consentito".to_vec())
    } else if r.method() == &Method::Get && via == "/" {
        (200, "text/html", PAGE.replacen("<!--cavaliere-->", KNIGHT, 1).into_bytes())
    } else if http_header(&r, "X-Guardiano").as_deref() != Some(key()) {
        (403, "text/plain", "Chiave non valida: riapri la plancia".into())
    } else {
        // Solo l'immagine di partenza supera il milione di byte e non è testo.
        let start = via.strip_prefix("/api/confronto/partenza/").filter(|_| r.method() == &Method::Post);
        let mut payload = vec![];
        let _ = r.as_reader().take(if start.is_some() { compare::MAX_START + 1 } else { 1_000_000 }).read_to_end(&mut payload);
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
    };
    let mut reply = Response::from_data(text).with_status_code(code);
    for (n, v) in [
        ("Content-Type", format!("{category}; charset=utf-8")),
        ("Cache-Control", "no-store".into()),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Referrer-Policy", "no-referrer".into()),
        ("Content-Security-Policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; img-src data: blob:; form-action 'none'; base-uri 'none'; frame-ancestors 'none'".into()),
    ] {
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
            Ok(json!({"config": c, "consigli": recommendations::for_this_pc(&c), "tetti": recommendations::caps(&c)}))
        }
        (Method::Post, "/api/config") => {
            let c: Config = serde_json::from_value(read_current()?).map_err(|e| format!("Dati non validi: {e}"))?;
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
        (Method::Post, "/api/cerca") => catalog::search(read_current()?["percorso"].as_str().unwrap_or("")),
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
        "versione": version::CURRENT, "versione_nuova": version::newest_installed(),
        "versione_pubblicata": version::published(), "aggiornamenti": updates::state(),
        "registro": log_store::last_ones(12), "ora": limits::unix_now(), "firewall": firewall::last_item(),
        "azioni": actions, "diretto": direct::state(), "collegamento": shortcut::present(), "windows": cfg!(windows),
        "coda": queue::state(), "taratura": tuning::state(&c, in_use), "token_s": model::current_speed().filter(|_| in_use),
    }))
}
