//! Finto Claude Code per le prove: risponde a /usage e all'aggiornamento del plugin, con le opzioni che il Guardiano deve usare.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let pulito = std::env::vars().all(|(n, _)| !n.starts_with("ANTHROPIC_") && n != "CLAUDECODE");
    if a == ["-p", "/usage", "--safe-mode", "--no-session-persistence"] && pulito && std::env::var("TZ").is_ok_and(|t| t == "UTC") {
        println!("Current session: 44% used · resets Jan 1, 2099, 9pm (UTC)\nCurrent week (all models): 91% used · resets Jan 1, 2099, 9pm (UTC)");
    } else if a == ["plugin", "update", "--json", "team@mio"] && pulito {
        println!("{{\"outcome\":\"ok\",\"updateOutcome\":\"up_to_date\"}}");
    } else {
        println!("Not logged in");
    }
}
