//! Pagina di controllo, raggiungibile solo da questo PC.
//! Ogni avvio crea una chiave nuova, presente solo nel link aperto nel browser:
//! senza chiave né altri siti né altri programmi possono leggere o cambiare i parametri.
use crate::config::{self, Config};
use crate::limiti::{self, Finestra};
use crate::{aggiornamenti, coda, collegamento, consigli, conteggio, decisione, diretto, elenco, firewall, hardware, icona, istruzioni, immagini, modello, motore, registro, storia, taratura, uso, versione};
use serde_json::{Value, json};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server};

const PAGINA: &str = include_str!("plancia.html");
const CAVALIERE: &str = include_str!("../icone/cavaliere.svg");
/// La pagina chiede lo stato ogni 3 secondi, o una volta al minuto se è nascosta.
/// Se tace più a lungo è stata chiusa e il programma libera la memoria.
const SILENZIO: Duration = Duration::from_secs(150);
/// Chiudendosi, la pagina avvisa. Una breve attesa distingue la chiusura dal ricaricamento.
const DOPO_LA_CHIUSURA: Duration = Duration::from_secs(5);

fn chiave() -> &'static str {
    static K: OnceLock<String> = OnceLock::new();
    K.get_or_init(|| {
        let mut b = [0u8; 24];
        getrandom::fill(&mut b).expect("il sistema non fornisce numeri casuali");
        b.iter().map(|x| format!("{x:02x}")).collect()
    })
}

/// Avvia la plancia come programma separato, che sopravvive alla sessione di Claude.
pub fn apri_a_parte() -> Result<String, String> {
    a_parte(&["plancia"])?;
    Ok("La plancia si sta aprendo nel browser dell'utente.".into())
}

pub fn a_parte(argomenti: &[&str]) -> Result<(), String> {
    let io = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut c = Command::new(io);
    c.args(argomenti).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Restare nella cartella del progetto impedirebbe a Windows di spostarla o eliminarla.
    let casa = config::cartella();
    if std::fs::create_dir_all(&casa).is_ok() {
        c.current_dir(casa);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c.spawn().map_err(|e| format!("Non riesco ad avviare il Guardiano: {e}"))?;
    Ok(())
}

fn apri_browser(url: &str) {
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

pub fn avvia() -> Result<(), String> {
    let s = Server::http("127.0.0.1:0").map_err(|e| format!("Non riesco ad aprire la plancia: {e}"))?;
    let porta = s.server_addr().to_ip().ok_or("porta sconosciuta")?.port();
    let url = format!("http://127.0.0.1:{porta}/#{}", chiave());
    println!("Plancia aperta: {url}\nChiudi questa finestra per spegnerla.");
    apri_browser(&url);
    let _ = firewall::avvia("verifica".into());
    std::thread::spawn(conteggio::segui);
    std::thread::spawn(limiti::segui);
    std::thread::spawn(aggiornamenti::segui);
    // Finché è aperta conta come una sessione: può accendere un modello e lo spegne da sola.
    let sessione = icona::segna_sessione();
    std::thread::spawn(motore::sorveglia);
    let mut attesa = SILENZIO;
    while let Ok(Some(r)) = s.recv_timeout(attesa) {
        attesa = if r.url() == "/api/chiusa" { DOPO_LA_CHIUSURA } else { SILENZIO };
        gestisci(r, porta);
    }
    diretto::concludi();
    drop(sessione);
    icona::se_ultima_sessione(motore::chiudi);
    Ok(())
}

fn testata(r: &Request, nome: &'static str) -> Option<String> {
    r.headers().iter().find(|h| h.field.equiv(nome)).map(|h| h.value.to_string())
}

fn gestisci(mut r: Request, porta: u16) {
    let host = format!("127.0.0.1:{porta}");
    let via = r.url().to_string();
    // Il controllo di Host blocca i siti che si fingono questo indirizzo.
    let (codice, tipo, testo) = if testata(&r, "Host").as_deref() != Some(&host) {
        (403, "text/plain", b"Indirizzo non consentito".to_vec())
    } else if r.method() == &Method::Get && via == "/" {
        (200, "text/html", PAGINA.replacen("<!--cavaliere-->", CAVALIERE, 1).into_bytes())
    } else if testata(&r, "X-Guardiano").as_deref() != Some(chiave()) {
        (403, "text/plain", "Chiave non valida: riapri la plancia".into())
    } else {
        let mut corpo = String::new();
        let _ = r.as_reader().take(1_000_000).read_to_string(&mut corpo);
        let esito = if via == "/api/immagine" && r.method() == &Method::Get {
            diretto::ultima().map(|b| (200, "image/png", b))
        } else if let Some(n) = via.strip_prefix("/api/storia/") {
            storia::immagine(n).map(|b| (200, "image/png", b))
        } else {
            api(r.method(), &via, &corpo).map(|v| (200, "application/json", v.to_string().into_bytes()))
        };
        esito.unwrap_or_else(|e| (400, "text/plain", e.into_bytes()))
    };
    let mut risposta = Response::from_data(testo).with_status_code(codice);
    for (n, v) in [
        ("Content-Type", format!("{tipo}; charset=utf-8")),
        ("Cache-Control", "no-store".into()),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Referrer-Policy", "no-referrer".into()),
        ("Content-Security-Policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; img-src data: blob:; form-action 'none'; base-uri 'none'; frame-ancestors 'none'".into()),
    ] {
        if let Ok(h) = Header::from_bytes(n, v) {
            risposta.add_header(h);
        }
    }
    let _ = r.respond(risposta);
}

fn api(metodo: &Method, via: &str, corpo: &str) -> Result<Value, String> {
    let leggi = || serde_json::from_str::<Value>(corpo).map_err(|e| format!("Dati non validi: {e}"));
    match (metodo, via) {
        (Method::Get, "/api/stato") => stato(),
        (Method::Get, "/api/config") => {
            let (c, _) = leggi_o_predefinita();
            Ok(json!({"config": c, "consigli": consigli::per_questo_pc(&c), "tetti": consigli::tetti(&c)}))
        }
        (Method::Post, "/api/config") => {
            let c: Config = serde_json::from_value(leggi()?).map_err(|e| format!("Dati non validi: {e}"))?;
            config::scrivi(&c)?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/limiti") => {
            let v = leggi()?;
            let ora = limiti::adesso();
            let f = |nome: &str, massimo: f64| -> Result<Option<Finestra>, String> {
                let Some(percento) = v[nome]["percento"].as_f64() else { return Ok(None) };
                let ore = v[nome]["ore"].as_f64().unwrap_or(massimo);
                if !(0.0..=100.0).contains(&percento) || !(0.0..=massimo).contains(&ore) {
                    return Err(format!("Percentuale tra 0 e 100, ore tra 0 e {massimo}."));
                }
                Ok(Some(Finestra { percento, azzeramento: ora + (ore * 3600.0) as u64, letto: ora, fonte: "a mano".into() }))
            };
            let (cinque_ore, settimana) = (f("cinque_ore", 5.0)?, f("settimana", 168.0)?);
            limiti::cambia(|l| {
                l.cinque_ore = cinque_ore.or(l.cinque_ore.take());
                l.settimana = settimana.or(l.settimana.take());
            })?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/coda") => {
            coda::annulla(leggi()?["annulla"].as_u64().ok_or("Manca il numero.")?)?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/token") => {
            let v = leggi()?;
            let da = |n: &str| v[n].as_u64().ok_or("Manca l'inizio del periodo.");
            let (oggi, settimana) = (da("oggi")?, da("settimana")?);
            let mut s = conteggio::stato(oggi, settimana);
            s["immagini"] = registro::immagini(oggi, settimana);
            Ok(s)
        }
        (Method::Post, "/api/firewall") => {
            firewall::avvia(leggi()?["azione"].as_str().unwrap_or("").into())?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/taratura") => {
            match leggi()?["azione"].as_str() {
                Some("ferma") => taratura::ferma()?,
                Some(quale) => {
                    config::leggi()?.scegli(quale, elenco::Tipo::Testo)?;
                    a_parte(&["taratura", quale])?;
                }
                None => return Err("Azione sconosciuta".into()),
            }
            Ok(json!({"ok": true}))
        }
        (Method::Get, "/api/istruzioni") => Ok(istruzioni::elenco()),
        (Method::Post, "/api/istruzioni") => istruzioni::salva(leggi()?),
        (Method::Get, "/api/diretto") => Ok(diretto::stato()),
        (Method::Post, "/api/scalda") => diretto::scalda(),
        (Method::Post, "/api/traduci") => diretto::traduci(leggi()?),
        (Method::Post, "/api/chat") => diretto::chat(leggi()?),
        (Method::Post, "/api/immagine") => diretto::immagine(leggi()?),
        (Method::Get, "/api/storia") => Ok(storia::stato()),
        (Method::Post, "/api/storia") => storia::crea(leggi()?),
        (Method::Post, "/api/prosegui") => storia::prosegui(),
        (Method::Post, "/api/scena") => storia::rifai(leggi()?),
        (Method::Post, "/api/cerca") => elenco::cerca(leggi()?["percorso"].as_str().unwrap_or("")),
        (Method::Post, "/api/ferma") => {
            diretto::ferma();
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/collegamento") => {
            collegamento::crea(false)?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/aggiorna") => {
            aggiornamenti::avvia()?;
            Ok(json!({"ok": true}))
        }
        (Method::Post, "/api/chiusa") => Ok(json!({"ok": true})),
        _ => Err("Richiesta sconosciuta".into()),
    }
}

/// Un file rovinato non deve impedire di aprire la plancia e correggerlo.
fn leggi_o_predefinita() -> (Config, Option<String>) {
    match config::leggi() {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(e)),
    }
}

pub fn stato() -> Result<Value, String> {
    let (c, errore) = leggi_o_predefinita();
    let in_uso = modello::prendi_turno()?.is_none();
    let mut l = hardware::leggi();
    let lim = limiti::leggi();
    let acceso = modello::pronto(&c);
    motore::completa(&mut l, acceso.is_ok());
    let mut d = decisione::decidi(&c, &l, &lim, in_uso);
    let (livello, uso) = motore::prossimo(&c, &d);
    let v = uso::applica(&c, uso, c.per_livello(livello));
    // La plancia mostra solo ciò che si può fare con i modelli presenti.
    let azioni = json!({"chat": acceso.is_ok() || motore::gestito(&c), "immagine": immagini::installato(&c)});
    let modello = match acceso {
        Ok((nome, contesto)) => json!({"nome": nome, "contesto": contesto, "in_uso": in_uso, "file": motore::caricato()}),
        Err(_) if motore::gestito(&c) => json!({"riposo": true, "in_uso": in_uso}),
        Err(e) => {
            d.senza_modello(&e);
            json!({"errore": e})
        }
    };
    if let Some(e) = errore {
        d.scelta = decisione::Scelta::Cloud;
        d.motivi = vec![e, "Conferma una modifica qualsiasi per ripartire dai valori predefiniti".into()];
    }
    Ok(json!({
        "decisione": d, "hardware": l, "limiti": lim, "modello": modello,
        "scrive": c.per_scrivere(), "legge": c.per_leggere(),
        "uso": {"attivo": uso, "contesto": v.contesto, "max_token": v.max_token, "spegni_dopo_min": v.spegni_dopo_min},
        "versione": versione::QUESTA, "versione_nuova": versione::piu_nuova_installata(),
        "versione_pubblicata": versione::pubblicata(), "aggiornamenti": aggiornamenti::stato(),
        "registro": registro::ultimi(12), "ora": limiti::adesso(), "firewall": firewall::ultimo(),
        "azioni": azioni, "diretto": diretto::stato(), "collegamento": collegamento::presente(), "windows": cfg!(windows),
        "coda": coda::stato(), "taratura": taratura::stato(&c, in_uso), "token_s": modello::velocita_attuale().filter(|_| in_uso),
    }))
}
