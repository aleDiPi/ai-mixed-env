//! Finto llama-server per le prove: risponde dicendo quale modello ha caricato.
use std::time::{Duration, Instant};
use tiny_http::{Method, Response, Server};

/// Se la richiesta ha lo schema di una storia, ne scrive una con le scene richieste.
fn sceneggiatura(corpo: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(corpo).ok()?;
    let quante = v["response_format"]["json_schema"]["schema"]["properties"]["scene"]["minItems"].as_u64()?;
    let segno = if corpo.contains("NORIF") { " NORIF" } else { "" };
    let scena = |i| serde_json::json!({"frase": format!("PRIVATO {i}"), "immagine": format!("scena {i}{segno}"), "personaggi": ["Ada"], "secondi": 4});
    // Dice se sono arrivate le istruzioni cambiate dall'utente e le regole fisse.
    let titolo = match (corpo.contains("ISTRUZIONI MIE"), corpo.contains("always adults")) {
        (true, true) => "Mie con regole",
        (false, true) => "Prova",
        _ => "Senza regole",
    };
    let scene: Vec<_> = (1..=quante).map(scena).collect();
    Some(serde_json::json!({"arte": "acquerello", "personaggi": [{"nome": "Ada", "aspetto": "cappotto rosso"}], "scene": scene, "titolo": titolo}).to_string())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dopo = |n: &str| a.iter().position(|x| x == n).map(|i| a[i + 1].clone()).unwrap_or_default();
    let modello = dopo("-m");
    println!("argomenti: {}", a[1..].join(" "));
    let troppo = modello.contains("piccolo") && dopo("-c") == "32768";
    if modello.contains("rotto") || troppo {
        eprintln!("errore: modello rotto");
        std::process::exit(1);
    }
    let s = Server::http(format!("127.0.0.1:{}", dopo("--port"))).unwrap();
    let nato = Instant::now();
    for mut r in s.incoming_requests() {
        // Come i modelli veri: un testo fatto di cifre vale quasi un token per carattere.
        let mut corpo = String::new();
        let _ = r.as_reader().read_to_string(&mut corpo);
        let troppo_lungo = corpo.len() as f64 * 0.87 > dopo("-c").parse().unwrap_or(8192.0);
        let nome = std::path::Path::new(&modello).file_stem().unwrap().to_string_lossy().into_owned();
        let (codice, testo) = if nato.elapsed() < Duration::from_millis(700) {
            (503, "{}".to_string())
        } else if troppo_lungo {
            (400, "exceeds the available context size".to_string())
        } else if r.method() == &Method::Post {
            // Per provare la chat: quanti messaggi ha ricevuto.
            let quanti = serde_json::from_str::<serde_json::Value>(&corpo).ok().and_then(|v| v["messages"].as_array().map(Vec::len));
            let coda = if corpo.contains("ISTRUZIONI MIE") {
                ", istruzioni mie".into()
            } else if corpo.contains("QUANTI") { format!(", {} messaggi", quanti.unwrap_or(0)) } else { String::new() };
            let testo = sceneggiatura(&corpo).unwrap_or(format!("sono {nome}{coda}"));
            let pezzo = serde_json::json!({"choices": [{"delta": {"content": testo}, "finish_reason": "stop"}], "timings": {"predicted_per_second": 50.0}});
            (200, format!("data: {pezzo}\n\ndata: [DONE]\n\n"))
        } else if r.url() == "/props" {
            (200, format!("{{\"default_generation_settings\":{{\"n_ctx\":{}}}}}", dopo("-c")))
        } else {
            (200, format!("{{\"data\":[{{\"id\":\"{nome}\"}}]}}"))
        };
        let _ = r.respond(Response::from_string(testo).with_status_code(codice));
    }
}
