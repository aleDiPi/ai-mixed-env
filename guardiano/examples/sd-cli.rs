//! Finto sd-cli per le prove: mostra la barra dei passi e salva la descrizione al posto dell'immagine.
use std::io::Write;
use std::time::Duration;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dopo = |n: &str| a.iter().position(|x| x == n).map(|i| a[i + 1].clone()).unwrap_or_default();
    let testo = std::fs::read_to_string(dopo("--prompt-file")).unwrap();
    println!("[I] loading");
    if testo.contains("rotta") || testo.contains("NORIF") && !dopo("--ref-image").is_empty() {
        eprintln!("[E] errore: descrizione rotta");
        std::process::exit(1);
    }
    let passi: u32 = dopo("--steps").parse().unwrap();
    for i in 1..=passi {
        std::thread::sleep(Duration::from_millis(400));
        print!("\r  |===>   | {i}/{passi} -   3.92s/it - ETA 00:58\x1b[K");
        std::io::stdout().flush().unwrap();
    }
    let prima = std::fs::read_to_string(dopo("--ref-image")).map(|t| format!(" [prima: {t}]")).unwrap_or_default();
    let visione = if a.iter().any(|x| x == "--llm_vision") { " con visione" } else { "" };
    let pezzi = if dopo("--segmented-compute") == "on" { " a pezzi" } else { "" };
    std::fs::write(dopo("-o"), format!("{testo} {}x{} seme {}{}{prima}{visione}{pezzi}", dopo("-W"), dopo("-H"), dopo("-s"), dopo("--sigmas"))).unwrap();
}
