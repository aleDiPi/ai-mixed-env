//! Accesso alla plancia da telefoni e altri computer della stessa rete. A ogni avvio è spento.
//! Un link vale una volta sola e per pochi minuti: chi lo apre riceve una chiave sua, che il
//! Guardiano tiene solo in memoria e che smette di valere quando l'accesso si spegne.
//! Il collegamento non è cifrato: va usato solo in una rete di cui ci si fida.
use crate::{config, dashboard, firewall, limits, paths, qr};
use serde_json::{Value, json};
use std::cell::Cell;
use std::fs::{self, File};
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tiny_http::Server;

/// Sempre la stessa, perché la regola del firewall vale per una porta sola.
const PORT: u16 = 47811;
const INVITE_SECONDS: u64 = 600;
const MAX_DEVICES: usize = 10;
/// Un dispositivo che tace così a lungo deve chiedere un link nuovo.
const FORGET_AFTER: u64 = 12 * 3600;
/// Chiusa la plancia sul PC, resta acceso finché qualcuno lo usa. Un telefono con lo
/// schermo spento smette di chiedere lo stato: serve un margine largo.
const IDLE: u64 = 30 * 60;
/// Più richieste insieme: un dispositivo lento non blocca gli altri.
const WORKERS: usize = 4;

struct Invite {
    token: String,
    expires_at: u64,
}

struct Device {
    id: u64,
    key: String,
    name: &'static str,
    ip: IpAddr,
    seen_at: u64,
}

struct Access {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    invite: Option<Invite>,
    devices: Vec<Device>,
    last_id: u64,
    used_at: u64,
    /// Una sola plancia alla volta può aprire l'accesso.
    _padlock: File,
}

static ACCESS: Mutex<Option<Access>> = Mutex::new(None);
static OPENING: AtomicBool = AtomicBool::new(false);
static ERROR: Mutex<Option<String>> = Mutex::new(None);

fn access() -> MutexGuard<'static, Option<Access>> {
    ACCESS.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_error(e: Option<String>) {
    *ERROR.lock().unwrap_or_else(|e| e.into_inner()) = e;
}

thread_local! {
    static CALLER: Cell<u64> = const { Cell::new(0) };
}

/// Chi ha fatto la richiesta in corso: 0 è la pagina aperta sul PC, gli altri sono dispositivi.
pub fn caller() -> u64 {
    CALLER.get()
}

pub fn set_caller(id: u64) {
    CALLER.set(id);
}

/// Confronto che dura uguale qualunque sia il primo carattere sbagliato.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// Solo gli indirizzi delle reti di casa: chi arriva da internet viene respinto comunque.
pub fn is_neighbor(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_link_local() || (v.is_loopback() && trial_address().is_some()),
        IpAddr::V6(_) => false,
    }
}

/// Per le prove: un indirizzo di questo PC, che non esce sulla rete e non passa dal firewall.
fn trial_address() -> Option<SocketAddr> {
    let a: SocketAddr = std::env::var("GUARDIANO_RETE_PROVA").ok()?.parse().ok()?;
    a.ip().is_loopback().then_some(a)
}

/// L'indirizzo con cui il PC è sulla rete. Un collegamento UDP non invia nulla: serve solo a
/// chiedere a Windows quale scheda userebbe.
fn local_ip() -> Result<IpAddr, String> {
    let ip = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|()| s.local_addr())).map(|a| a.ip());
    match ip {
        Ok(IpAddr::V4(v)) if v.is_private() => Ok(v.into()),
        _ => Err("Il PC non risulta collegato a una rete di casa.".into()),
    }
}

fn padlock_file() -> PathBuf {
    config::folder().join("rete.lock")
}

/// Un'altra plancia lo scrive per chiedere a questa di spegnere l'accesso.
fn stop_file() -> PathBuf {
    config::folder().join("rete.spegni")
}

fn padlock() -> Option<File> {
    let f = File::options().create(true).truncate(false).write(true).open(padlock_file()).ok()?;
    f.try_lock().ok()?;
    Some(f)
}

/// L'accesso è acceso, ma lo ha aperto un'altra plancia.
fn elsewhere() -> bool {
    padlock_file().exists() && access().is_none() && !OPENING.load(Ordering::Relaxed) && padlock().is_none()
}

/// Lavora a parte: la prima volta Windows chiede la conferma di amministratore.
fn turn_on() -> Result<(), String> {
    if access().is_some() {
        return Ok(());
    }
    if elsewhere() {
        return Err("È già acceso in un'altra plancia: spegnilo prima da lì.".into());
    }
    if OPENING.swap(true, Ordering::Relaxed) {
        return Err("Rispondi alla finestra di Windows.".into());
    }
    set_error(None);
    std::thread::spawn(|| {
        set_error(open().err());
        OPENING.store(false, Ordering::Relaxed);
    });
    Ok(())
}

fn open() -> Result<(), String> {
    let address = match trial_address() {
        Some(a) => a,
        None => {
            let address = SocketAddr::new(local_ip()?, PORT);
            firewall::open_network(&program()?, PORT)?;
            address
        }
    };
    let padlock = padlock().ok_or("È già acceso in un'altra plancia.")?;
    let server = Arc::new(Server::http(address).map_err(|e| format!("Non riesco ad aprire la porta {}: {e}", address.port()))?);
    let address = server.server_addr().to_ip().ok_or("Indirizzo sconosciuto.")?;
    let _ = fs::remove_file(stop_file());
    let stop = Arc::new(AtomicBool::new(false));
    *access() = Some(Access { address, stop: stop.clone(), invite: None, devices: vec![], last_id: 0, used_at: limits::unix_now(), _padlock: padlock });
    for _ in 0..WORKERS {
        let (server, stop) = (server.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match server.recv_timeout(Duration::from_millis(500)) {
                    Ok(Some(r)) => dashboard::handle(r, address, true),
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
        });
    }
    std::thread::spawn(move || watch(address, &stop));
    Ok(())
}

pub fn program() -> Result<String, String> {
    let p = std::env::current_exe().and_then(|p| p.canonicalize()).map_err(|e| e.to_string())?;
    Ok(paths::show(&p))
}

/// Si spegne se lo chiede un'altra plancia o se il PC cambia indirizzo.
fn watch(address: SocketAddr, stop: &AtomicBool) {
    let mut turns = 0;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(500));
        turns += 1;
        if stop_file().exists() {
            let _ = fs::remove_file(stop_file());
            turn_off();
        } else if turns % 20 == 0 && !address.ip().is_loopback() && local_ip().is_ok_and(|ip| ip != address.ip()) {
            turn_off();
            set_error(Some("L'indirizzo del PC è cambiato: riaccendi l'accesso.".into()));
        }
    }
}

pub fn turn_off() {
    if let Some(a) = access().take() {
        a.stop.store(true, Ordering::Relaxed);
    }
}

/// Finché è acceso e qualcuno lo usa, il programma resta aperto anche senza la pagina sul PC.
pub fn alive() -> bool {
    access().as_ref().is_some_and(|a| limits::unix_now().saturating_sub(a.used_at) < IDLE)
}

fn invite() -> Result<Value, String> {
    let mut a = access();
    let a = a.as_mut().ok_or("L'accesso dalla rete è spento.")?;
    let token = dashboard::random_text(16);
    let expires_at = limits::unix_now() + INVITE_SECONDS;
    let link = format!("http://{}/#invito={token}", a.address);
    a.used_at = limits::unix_now();
    a.invite = Some(Invite { token, expires_at });
    Ok(json!({"link": link, "scade": expires_at, "qr": qr::rows(&link)}))
}

/// Scambia il link con una chiave. Il link smette di valere in quel momento.
pub fn enter(token: &str, agent: &str, ip: IpAddr) -> Result<String, String> {
    let mut a = access();
    let a = a.as_mut().ok_or("Accesso spento.")?;
    let time_now = limits::unix_now();
    if !a.invite.as_ref().is_some_and(|i| i.expires_at > time_now && same(&i.token, token)) {
        return Err("Link già usato o scaduto: creane uno nuovo dalla plancia sul PC.".into());
    }
    a.invite = None;
    if a.devices.len() >= MAX_DEVICES {
        return Err(format!("Ci sono già {MAX_DEVICES} dispositivi: scollegane uno dal PC."));
    }
    a.last_id += 1;
    a.used_at = time_now;
    let key = dashboard::random_text(24);
    a.devices.push(Device { id: a.last_id, key: key.clone(), name: device_name(agent), ip, seen_at: time_now });
    Ok(key)
}

pub fn recognize(key: &str) -> Option<u64> {
    let mut a = access();
    let a = a.as_mut()?;
    let time_now = limits::unix_now();
    a.devices.retain(|d| time_now.saturating_sub(d.seen_at) < FORGET_AFTER);
    let d = a.devices.iter_mut().find(|d| same(&d.key, key))?;
    d.seen_at = time_now;
    a.used_at = time_now;
    Some(d.id)
}

/// Solo nomi scelti da noi: quello inviato dal browser può contenere qualsiasi cosa.
fn device_name(agent: &str) -> &'static str {
    [("iPhone", "iPhone"), ("iPad", "iPad"), ("Android", "Android"), ("Windows", "PC Windows"), ("Macintosh", "Mac o iPad"), ("Linux", "PC Linux")]
        .into_iter()
        .find(|(k, _)| agent.contains(k))
        .map_or("Dispositivo", |(_, n)| n)
}

fn remove(id: u64) {
    if let Some(a) = access().as_mut() {
        a.devices.retain(|d| d.id != id);
    }
}

/// Un dispositivo può solo uscire: link, elenco e accensione restano al PC.
pub fn command(v: &Value) -> Result<Value, String> {
    let action = v["azione"].as_str().unwrap_or("");
    let done = || Ok(json!({"ok": true}));
    match (caller(), action) {
        (0, "accendi") => turn_on().and_then(|()| done()),
        (0, "invita") => invite(),
        (0, "scollega") => {
            remove(v["id"].as_u64().ok_or("Manca il numero.")?);
            done()
        }
        (0, "spegni") => {
            if elsewhere() {
                fs::write(stop_file(), "").map_err(|e| e.to_string())?;
            }
            turn_off();
            done()
        }
        (id, "esci") if id > 0 => {
            remove(id);
            done()
        }
        (0, _) => Err("Azione sconosciuta".into()),
        _ => Err("Si può fare solo dal PC.".into()),
    }
}

pub fn state() -> Value {
    if caller() > 0 {
        return json!({"remoto": true});
    }
    let other = elsewhere();
    let a = access();
    let time_now = limits::unix_now();
    json!({
        "remoto": false, "accesa": a.is_some(), "in_corso": OPENING.load(Ordering::Relaxed), "altrove": other,
        "errore": *ERROR.lock().unwrap_or_else(|e| e.into_inner()),
        "indirizzo": a.as_ref().map(|a| a.address.to_string()),
        "invito": a.as_ref().and_then(|a| a.invite.as_ref()).map(|i| i.expires_at).filter(|t| *t > time_now),
        "dispositivi": a.iter().flat_map(|a| &a.devices).map(|d| json!({"id": d.id, "nome": d.name, "ip": d.ip.to_string(), "visto": d.seen_at})).collect::<Vec<_>>(),
    })
}

/// Le impostazioni che un dispositivo non può cambiare: con un programma scelto da lui, o con
/// un file su un altro computer, chi ha il link potrebbe eseguire codice su questo PC.
pub fn allowed_from_device(old: &Value, new_one: &Value) -> Result<(), String> {
    for k in ["llama_server", "programma_immagini"] {
        if old[k] != new_one[k] {
            return Err("I programmi dei modelli si scelgono solo dal PC.".into());
        }
    }
    let mut known = vec![];
    texts(old, &mut known);
    let mut asked = vec![];
    texts(new_one, &mut asked);
    if asked.iter().any(|t| on_another_computer(t) && !known.contains(t)) {
        return Err("Da un altro dispositivo non si possono indicare percorsi di rete.".into());
    }
    Ok(())
}

pub fn on_another_computer(path: &str) -> bool {
    let p = path.trim_start();
    p.starts_with(['\\', '/']) && p[1..].starts_with(['\\', '/'])
}

fn texts<'a>(v: &'a Value, found: &mut Vec<&'a str>) {
    match v {
        Value::String(s) => found.push(s),
        Value::Array(a) => a.iter().for_each(|x| texts(x, found)),
        Value::Object(o) => o.values().for_each(|x| texts(x, found)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_home_networks() {
        let n = |t: &str| is_neighbor(t.parse().unwrap());
        assert!(n("192.168.1.20") && n("10.0.0.3") && n("172.16.4.4") && n("169.254.1.1"));
        assert!(!n("8.8.8.8") && !n("172.32.0.1") && !n("127.0.0.1") && !n("::1") && !n("2001:db8::1"));
    }

    #[test]
    fn devices_do_not_choose_programs() {
        let old = json!({"llama_server": "C:\\a.exe", "programma_immagini": "", "modelli": [{"file": "\\\\nas\\m.gguf"}]});
        let with = |k: &str, v: Value| {
            let mut n = old.clone();
            n[k] = v;
            allowed_from_device(&old, &n).is_ok()
        };
        assert!(with("contesto", json!(4096)) && with("modelli", json!([{"file": "D:\\m.gguf"}])));
        assert!(!with("llama_server", json!("C:\\b.exe")) && !with("programma_immagini", json!("x")));
        // Un percorso di rete già scelto dal PC resta valido, uno nuovo no.
        assert!(allowed_from_device(&old, &old).is_ok());
        assert!(!with("modelli", json!([{"file": "\\\\altro\\m.gguf"}])) && !with("cartelle_lettura", json!(["//altro/x"])) && !with("modello", json!("/\\altro\\x")));
    }

    #[test]
    fn same_text() {
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab") && !same("", "a"));
    }
}
