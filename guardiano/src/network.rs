//! Accesso alla plancia da telefoni e altri computer della stessa rete. A ogni avvio è spento.
//! Un link vale una volta sola e per pochi minuti: chi lo apre riceve una chiave sua, che il
//! Guardiano tiene solo in memoria e che smette di valere quando l'accesso si spegne.
//! Quando si apre o si installa una versione nuova, quella in funzione le cede l'accesso e i
//! dispositivi collegati: le chiavi passano da un programma all'altro senza finire su disco.
//! Il collegamento non è cifrato: va usato solo in una rete di cui ci si fida.
use crate::{config, dashboard, direct, firewall, limits, paths, qr, version};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::Cell;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};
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

#[derive(Serialize, Deserialize)]
struct Device {
    id: u64,
    #[serde(rename = "chiave")]
    key: String,
    #[serde(rename = "nome")]
    name: String,
    ip: IpAddr,
    #[serde(rename = "visto")]
    seen_at: u64,
}

/// Come una plancia chiede l'accesso a quella che lo ha: dove consegnare i dispositivi e con quale
/// codice. Se il file è vuoto chiede solo di spegnere.
#[derive(Serialize, Deserialize)]
struct Handover {
    #[serde(rename = "porta")]
    port: u16,
    #[serde(rename = "codice")]
    code: String,
    /// Non l'ha chiesto l'utente: chi sta lavorando può rifiutare.
    #[serde(rename = "con_calma")]
    gentle: bool,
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
/// L'accesso è passato a un'altra plancia: le chiavi valgono ancora, ma non qui.
static MOVED: AtomicBool = AtomicBool::new(false);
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

/// Se lo ha aperto un'altra plancia, passa a questa. Lavora a parte: la prima volta Windows
/// chiede la conferma di amministratore.
fn turn_on() -> Result<(), String> {
    if access().is_some() {
        return Ok(());
    }
    if OPENING.swap(true, Ordering::Relaxed) {
        return Err("Rispondi alla finestra di Windows.".into());
    }
    set_error(None);
    std::thread::spawn(|| {
        set_error(open(true).err());
        OPENING.store(false, Ordering::Relaxed);
    });
    Ok(())
}

/// Subentra alla plancia che ha l'accesso, se ce n'è una e se Windows non deve chiedere nulla.
pub fn succeed() -> Result<(), String> {
    if elsewhere() { open(false) } else { Err("Nessun accesso da prendere.".into()) }
}

pub fn moved() -> bool {
    MOVED.load(Ordering::Relaxed)
}

/// Aspetta che l'altra plancia, se c'è, lasci l'accesso. Restituisce i dispositivi che le erano
/// collegati: le versioni fino alla 0.7.1 si spengono e basta.
fn take_over(gentle: bool) -> Result<(File, Vec<Device>), String> {
    if let Some(f) = padlock() {
        return Ok((f, vec![]));
    }
    let error = |e: std::io::Error| e.to_string();
    let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(error)?;
    door.set_nonblocking(true).map_err(error)?;
    let request = Handover { port: door.local_addr().map_err(error)?.port(), code: dashboard::random_text(24), gentle };
    config::write_whole(&stop_file(), &json!(request).to_string()).map_err(error)?;
    let mut devices = vec![];
    for _ in 0..80 {
        std::thread::sleep(Duration::from_millis(100));
        // Chi cede consegna prima i dispositivi e poi lascia il blocco.
        let free = padlock();
        while let Ok((s, _)) = door.accept() {
            if let Some(d) = receive(s, &request.code) {
                devices = d;
            }
        }
        if let Some(f) = free {
            return Ok((f, devices));
        }
    }
    let _ = fs::remove_file(stop_file());
    Err("L'altra plancia non lascia l'accesso: chiudila e riprova.".into())
}

fn receive(s: TcpStream, code: &str) -> Option<Vec<Device>> {
    s.set_nonblocking(false).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut t = String::new();
    s.take(100_000).read_to_string(&mut t).ok()?;
    let (given, devices) = t.split_once('\n')?;
    if same(given, code) { serde_json::from_str(devices).ok() } else { None }
}

/// Risponde a chi chiede di spegnere o di subentrare.
fn yield_access() {
    let request: Option<Handover> = fs::read_to_string(stop_file()).ok().and_then(|t| serde_json::from_str(&t).ok());
    if request.as_ref().is_some_and(|h| h.gentle) && direct::working() {
        return;
    }
    let _ = fs::remove_file(stop_file());
    let Some(h) = request else { return turn_off() };
    MOVED.store(true, Ordering::Relaxed);
    if let Some(a) = access().take() {
        a.stop.store(true, Ordering::Relaxed);
        let to = SocketAddr::from((Ipv4Addr::LOCALHOST, h.port));
        if let Ok(mut s) = TcpStream::connect_timeout(&to, Duration::from_secs(2)) {
            let _ = s.write_all(format!("{}\n{}", h.code, json!(a.devices)).as_bytes());
        }
    }
}

type Stamp = (SystemTime, u64);

fn stamp(p: &std::path::Path) -> Option<Stamp> {
    let m = p.metadata().ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Il programma da cui è partita questa plancia, com'era allora.
static ORIGIN: Mutex<Option<(PathBuf, Stamp)>> = Mutex::new(None);

pub fn remember_program() {
    let mine = std::env::current_exe().ok().and_then(|p| stamp(&p).map(|s| (p, s)));
    *ORIGIN.lock().unwrap_or_else(|e| e.into_inner()) = mine;
}

/// Il programma che ha preso il posto di questo: nello stesso file, o in una versione più nuova accanto.
fn successor() -> Option<(PathBuf, Stamp)> {
    let (mine, before) = ORIGIN.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let newer = version::newest_installed().and_then(|v| Some(mine.ancestors().nth(3)?.join(v).join(mine.parent()?.file_name()?).join(mine.file_name()?)));
    let p = newer.unwrap_or(mine);
    let s = stamp(&p)?;
    (s != before).then_some((p, s))
}

/// `ask`: se manca la regola del firewall, Windows può chiedere la conferma.
fn open(ask: bool) -> Result<(), String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if access().is_some() {
        return Ok(());
    }
    let address = match trial_address() {
        Some(a) => a,
        None => {
            let address = SocketAddr::new(local_ip()?, PORT);
            firewall::open_network(&program()?, PORT, ask)?;
            address
        }
    };
    let (padlock, devices) = take_over(!ask)?;
    // Chi l'aveva prima può metterci un momento a lasciare la porta.
    let mut server = Server::http(address);
    for _ in 0..50 {
        if server.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        server = Server::http(address);
    }
    let server = Arc::new(server.map_err(|e| format!("Non riesco ad aprire la porta {}: {e}", address.port()))?);
    let address = server.server_addr().to_ip().ok_or("Indirizzo sconosciuto.")?;
    let _ = fs::remove_file(stop_file());
    let stop = Arc::new(AtomicBool::new(false));
    *access() = Some(Access { address, stop: stop.clone(), invite: None, last_id: devices.iter().map(|d| d.id).max().unwrap_or(0), devices, used_at: limits::unix_now(), _padlock: padlock });
    MOVED.store(false, Ordering::Relaxed);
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
            // Chi ha già chiesto riceve comunque una risposta. Poi la porta si libera, anche se
            // un dispositivo continua a chiedere.
            let end = Instant::now() + Duration::from_millis(300);
            while Instant::now() < end {
                if let Ok(Some(r)) = server.recv_timeout(Duration::from_millis(20)) {
                    dashboard::handle(r, address, true);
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

/// Lascia l'accesso se lo chiede un'altra plancia, avvia la versione nuova appena è installata e
/// si spegne se il PC cambia indirizzo.
fn watch(address: SocketAddr, stop: &AtomicBool) {
    let mut turns = 0;
    let (mut seen, mut tried) = (None, None);
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(500));
        turns += 1;
        if stop_file().exists() {
            yield_access();
        } else if turns % 4 == 0 && !direct::working() {
            // Due letture uguali: il file nuovo è stato copiato per intero.
            let found = successor();
            if found.is_some() && found == seen && found != tried {
                if let Some((p, _)) = &found {
                    let _ = dashboard::detached_program(p, &["plancia", dashboard::SUCCEED]);
                }
                tried = found.clone();
            }
            seen = found;
        }
        if turns % 20 == 0 && !address.ip().is_loopback() && local_ip().is_ok_and(|ip| ip != address.ip()) {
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
    a.devices.push(Device { id: a.last_id, key: key.clone(), name: device_name(agent).into(), ip, seen_at: time_now });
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
