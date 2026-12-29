//! Finto llama-server per le prove: risponde dicendo quale modello ha caricato.
use std::time::{Duration, Instant};
use tiny_http::{Method, Response, Server};

/// Se la richiesta ha lo schema di una storia, ne scrive una con le scene richieste.
fn screenplay(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let how_many = v["response_format"]["json_schema"]["schema"]["properties"]["scene"]["minItems"].as_u64()?;
    let mark = if body.contains("NORIF") { " NORIF" } else { "" };
    let scene_image = |i| serde_json::json!({"frase": format!("PRIVATO {i}"), "immagine": format!("scena {i}{mark}"), "personaggi": ["Ada"], "secondi": 4});
    // Dice se sono arrivate le istruzioni cambiate dall'utente e le regole fisse.
    let title = match (body.contains("ISTRUZIONI MIE"), body.contains("always adults")) {
        (true, true) => "Mie con regole",
        (false, true) => "Prova",
        _ => "Senza regole",
    };
    let scenes: Vec<_> = (1..=how_many).map(scene_image).collect();
    Some(serde_json::json!({"arte": "acquerello", "personaggi": [{"nome": "Ada", "aspetto": "cappotto rosso"}], "scene": scenes, "titolo": title}).to_string())
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let after = |n: &str| a.iter().position(|x| x == n).map(|i| a[i + 1].clone()).unwrap_or_default();
    let model = after("-m");
    println!("argomenti: {}", a[1..].join(" "));
    let too_much = model.contains("piccolo") && after("-c") == "32768";
    if model.contains("rotto") || too_much {
        eprintln!("errore: modello rotto");
        std::process::exit(1);
    }
    let s = Server::http(format!("127.0.0.1:{}", after("--port"))).unwrap();
    let born_at = Instant::now();
    for mut r in s.incoming_requests() {
        // Come i modelli veri: un testo fatto di cifre vale quasi un token per carattere.
        let mut body = String::new();
        let _ = r.as_reader().read_to_string(&mut body);
        let too_long = body.len() as f64 * 0.87 > after("-c").parse().unwrap_or(8192.0);
        let name = std::path::Path::new(&model).file_stem().unwrap().to_string_lossy().into_owned();
        let (code, text) = if born_at.elapsed() < Duration::from_millis(700) {
            (503, "{}".to_string())
        } else if too_long {
            (400, "exceeds the available context size".to_string())
        } else if r.method() == &Method::Post {
            // Per provare la chat: quanti messaggi ha ricevuto.
            let count_shared = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["messages"].as_array().map(Vec::len));
            let queue = if body.contains("ISTRUZIONI MIE") {
                ", istruzioni mie".into()
            } else if body.contains("QUANTI") { format!(", {} messaggi", count_shared.unwrap_or(0)) } else { String::new() };
            let text = screenplay(&body).unwrap_or(format!("sono {name}{queue}"));
            let chunk = serde_json::json!({"choices": [{"delta": {"content": text}, "finish_reason": "stop"}], "timings": {"predicted_per_second": 50.0}});
            (200, format!("data: {chunk}\n\ndata: [DONE]\n\n"))
        } else if r.url() == "/props" {
            (200, format!("{{\"default_generation_settings\":{{\"n_ctx\":{}}}}}", after("-c")))
        } else {
            (200, format!("{{\"data\":[{{\"id\":\"{name}\"}}]}}"))
        };
        let _ = r.respond(Response::from_string(text).with_status_code(code));
    }
}
