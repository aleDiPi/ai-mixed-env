//! Finto sd-cli per le prove: mostra la barra dei passi e salva la descrizione al posto dell'immagine.
use std::io::Write;
use std::time::Duration;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let after = |n: &str| a.iter().position(|x| x == n).map(|i| a[i + 1].clone()).unwrap_or_default();
    let text = std::fs::read_to_string(after("--prompt-file")).unwrap();
    println!("[I] loading");
    let is_broken = text.contains("solo-rotto") && after("--sigmas") == "0.1,0";
    if is_broken || text.contains("rotta") || text.contains("NORIF") && !after("--ref-image").is_empty() {
        eprintln!("[E] errore: descrizione rotta");
        std::process::exit(1);
    }
    let steps: u32 = after("--steps").parse().unwrap();
    for i in 1..=steps {
        std::thread::sleep(Duration::from_millis(400));
        print!("\r  |===>   | {i}/{steps} -   3.92s/it - ETA 00:58\x1b[K");
        std::io::stdout().flush().unwrap();
    }
    let before = std::fs::read(after("--ref-image")).map(|b| format!(" [prima: {}]", String::from_utf8_lossy(&b))).unwrap_or_default();
    let vision = if a.iter().any(|x| x == "--llm_vision") { " con visione" } else { "" };
    let chunks = if after("--segmented-compute") == "on" { " a pezzi" } else { "" };
    let tokenizer = if after("--tokenizer").is_empty() { "" } else { " con tokenizer" };
    let loras = if after("--lora-model-dir").is_empty() { "" } else { " con lora" };
    std::fs::write(after("-o"), format!("{text} {}x{} seme {}{}{before}{vision}{chunks}{tokenizer}{loras}", after("-W"), after("-H"), after("-s"), after("--sigmas"))).unwrap();
}
