//! Riconosce un testo che si ripete mentre viene generato. Nessuna AI: solo confronti.
use std::collections::HashSet;

const MIN_TOTAL: usize = 400;
const MIN_WITHOUT_LETTERS: usize = 1500;

/// La coda del testo è lo stesso blocco ripetuto? (blocchi da 1 a 600 caratteri)
fn periodic_tail(t: &[char], times: usize) -> Option<String> {
    let n = t.len();
    if n < MIN_TOTAL {
        return None;
    }
    for p in 1..=600.min(n / times) {
        let equal_ones = (p..n).rev().take_while(|&i| t[i] == t[i - p]).count();
        let total = equal_ones + p;
        if equal_ones == 0 || total < MIN_TOTAL || total / p < times {
            continue;
        }
        // Righe di separazione e spazi sono innocui fino a un certo punto.
        if !t[n - p..].iter().any(|c| c.is_alphanumeric()) && total < MIN_WITHOUT_LETTERS {
            continue;
        }
        return Some(format!("lo stesso blocco di {p} caratteri è ripetuto {} volte", total / p));
    }
    None
}

/// Nelle ultime 500 parole, quante sequenze di 8 parole sono diverse tra loro?
/// Coglie i giri lunghi, dove si ripetono interi paragrafi.
fn little_novelty(queue: &str, minimum: usize) -> Option<String> {
    let words: Vec<&str> = queue.split_whitespace().collect();
    let words = &words[words.len().checked_sub(500)?..];
    let total = words.len() - 7;
    let different: HashSet<&[&str]> = words.windows(8).collect();
    let share = different.len() * 100 / total;
    (share < minimum).then(|| format!("solo il {share}% del testo recente è nuovo"))
}

/// La stessa frase con un numero che cambia: "1. Ricontrollo il file. 2. Ricontrollo…".
/// Vale solo per la prosa: nel codice le righe numerate sono normali.
fn numbered_sentence(queue: &str, times: usize) -> Option<String> {
    let mut text = String::with_capacity(queue.len());
    for c in queue.chars() {
        if !c.is_ascii_digit() {
            text.push(c);
        } else if !text.ends_with('0') {
            text.push('0');
        }
    }
    let rows: Vec<&str> = text.split(['\n', '.']).map(str::trim).filter(|r| r.len() > 1).collect();
    let last_one = rows.iter().rev().nth(1)?;
    let equal_ones = rows.iter().rev().skip(1).take_while(|r| r == &last_one).count();
    let prose = last_one.split_whitespace().filter(|p| p.chars().all(char::is_alphabetic)).count() >= 4
        && !last_one.contains(['=', '(', '{', '<', '|', ';', '"', '/', '_', '#', '[']);
    (prose && equal_ones >= times * 2).then(|| format!("la stessa frase numerata è ripetuta {equal_ones} volte"))
}

pub fn find_model(text: &str, times: u32, min_novelty: u32) -> Option<String> {
    let started = text.char_indices().rev().nth(7999).map_or(0, |(i, _)| i);
    let queue = &text[started..];
    let characters: Vec<char> = queue.chars().collect();
    let last_ones = &characters[characters.len().saturating_sub(6000)..];
    periodic_tail(last_ones, times as usize)
        .or_else(|| little_novelty(queue, min_novelty as usize))
        .or_else(|| numbered_sentence(queue, times as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_loops() {
        assert!(find_model(&"Aspetta, ricontrollo. ".repeat(30), 6, 30).is_some());
        assert!(find_model(&"è".repeat(500), 6, 30).is_some());
        let paragraph: String = (0..120).map(|i| format!("parola{} ", i * 7919 % 997)).collect();
        assert!(find_model(&paragraph.repeat(5), 6, 30).is_some());
    }

    #[test]
    fn recognizes_the_numbered_sentence() {
        for model in ["N. Ricontrollo il file ancora una volta.\n", "Riga N: ricontrollo il file ancora una volta\n"] {
            let t = |n| (1..=n).map(|i| model.replace('N', &i.to_string())).collect::<String>();
            assert!(find_model(&t(20), 6, 30).is_some(), "{model}");
            assert!(find_model(&t(8), 6, 30).is_none(), "{model}");
        }
        let catalog: String = (0..40).map(|i| format!("{i}. Il passo numero {i} riguarda la parte {}\n", "abc".repeat(i))).collect();
        assert!(find_model(&catalog, 6, 30).is_none());
    }

    #[test]
    fn normal_text_and_separators_pass() {
        let rows: String = (0..200).map(|i| format!("let x{i} = calcola({});\n", i * i)).collect();
        assert!(find_model(&rows, 6, 30).is_none());
        assert!(find_model(&"-".repeat(800), 6, 30).is_none());
        assert!(find_model("", 6, 30).is_none());
    }

    /// Falsi allarmi su file veri: GUARDIANO_CORPUS è un elenco di file.
    #[test]
    fn no_false_alarm_on_the_corpus() {
        let Ok(catalog) = std::env::var("GUARDIANO_CORPUS") else { return };
        let (mut read_items, mut false_ones) = (0, 0);
        for f in std::fs::read_to_string(catalog).unwrap().lines() {
            let Ok(t) = std::fs::read_to_string(f) else { continue };
            let t: String = t.chars().take(8000).collect();
            read_items += 1;
            let mut points = (400..=t.len()).step_by(80).filter(|&i| t.is_char_boundary(i));
            if let Some(m) = points.find_map(|end_pos| find_model(&t[..end_pos], 6, 30)) {
                println!("falso allarme: {f}: {m}");
                false_ones += 1;
            }
        }
        println!("{false_ones} falsi allarmi su {read_items} file");
        // Le tabelle di dati tutti uguali sono indistinguibili da un loop.
        assert!(false_ones * 200 <= read_items, "più dello 0,5% di falsi allarmi");
    }
}
