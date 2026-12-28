//! Riconosce un testo che si ripete mentre viene generato. Nessuna AI: solo confronti.
use std::collections::HashSet;

const MIN_TOTALE: usize = 400;
const MIN_SENZA_LETTERE: usize = 1500;

/// La coda del testo è lo stesso blocco ripetuto? (blocchi da 1 a 600 caratteri)
fn coda_periodica(t: &[char], volte: usize) -> Option<String> {
    let n = t.len();
    if n < MIN_TOTALE {
        return None;
    }
    for p in 1..=600.min(n / volte) {
        let uguali = (p..n).rev().take_while(|&i| t[i] == t[i - p]).count();
        let totale = uguali + p;
        if uguali == 0 || totale < MIN_TOTALE || totale / p < volte {
            continue;
        }
        // Righe di separazione e spazi sono innocui fino a un certo punto.
        if !t[n - p..].iter().any(|c| c.is_alphanumeric()) && totale < MIN_SENZA_LETTERE {
            continue;
        }
        return Some(format!("lo stesso blocco di {p} caratteri è ripetuto {} volte", totale / p));
    }
    None
}

/// Nelle ultime 500 parole, quante sequenze di 8 parole sono diverse tra loro?
/// Coglie i giri lunghi, dove si ripetono interi paragrafi.
fn poche_novita(coda: &str, minima: usize) -> Option<String> {
    let parole: Vec<&str> = coda.split_whitespace().collect();
    let parole = &parole[parole.len().checked_sub(500)?..];
    let totale = parole.len() - 7;
    let diverse: HashSet<&[&str]> = parole.windows(8).collect();
    let quota = diverse.len() * 100 / totale;
    (quota < minima).then(|| format!("solo il {quota}% del testo recente è nuovo"))
}

/// La stessa frase con un numero che cambia: "1. Ricontrollo il file. 2. Ricontrollo…".
/// Vale solo per la prosa: nel codice le righe numerate sono normali.
fn frase_numerata(coda: &str, volte: usize) -> Option<String> {
    let mut testo = String::with_capacity(coda.len());
    for c in coda.chars() {
        if !c.is_ascii_digit() {
            testo.push(c);
        } else if !testo.ends_with('0') {
            testo.push('0');
        }
    }
    let righe: Vec<&str> = testo.split(['\n', '.']).map(str::trim).filter(|r| r.len() > 1).collect();
    let ultima = righe.iter().rev().nth(1)?;
    let uguali = righe.iter().rev().skip(1).take_while(|r| r == &ultima).count();
    let prosa = ultima.split_whitespace().filter(|p| p.chars().all(char::is_alphabetic)).count() >= 4
        && !ultima.contains(['=', '(', '{', '<', '|', ';', '"', '/', '_', '#', '[']);
    (prosa && uguali >= volte * 2).then(|| format!("la stessa frase numerata è ripetuta {uguali} volte"))
}

pub fn trova(testo: &str, volte: u32, novita_minima: u32) -> Option<String> {
    let inizio = testo.char_indices().rev().nth(7999).map_or(0, |(i, _)| i);
    let coda = &testo[inizio..];
    let caratteri: Vec<char> = coda.chars().collect();
    let ultimi = &caratteri[caratteri.len().saturating_sub(6000)..];
    coda_periodica(ultimi, volte as usize)
        .or_else(|| poche_novita(coda, novita_minima as usize))
        .or_else(|| frase_numerata(coda, volte as usize))
}

#[cfg(test)]
mod prove {
    use super::*;

    #[test]
    fn riconosce_i_loop() {
        assert!(trova(&"Aspetta, ricontrollo. ".repeat(30), 6, 30).is_some());
        assert!(trova(&"è".repeat(500), 6, 30).is_some());
        let paragrafo: String = (0..120).map(|i| format!("parola{} ", i * 7919 % 997)).collect();
        assert!(trova(&paragrafo.repeat(5), 6, 30).is_some());
    }

    #[test]
    fn riconosce_la_frase_numerata() {
        for modello in ["N. Ricontrollo il file ancora una volta.\n", "Riga N: ricontrollo il file ancora una volta\n"] {
            let t = |n| (1..=n).map(|i| modello.replace('N', &i.to_string())).collect::<String>();
            assert!(trova(&t(20), 6, 30).is_some(), "{modello}");
            assert!(trova(&t(8), 6, 30).is_none(), "{modello}");
        }
        let elenco: String = (0..40).map(|i| format!("{i}. Il passo numero {i} riguarda la parte {}\n", "abc".repeat(i))).collect();
        assert!(trova(&elenco, 6, 30).is_none());
    }

    #[test]
    fn testo_normale_e_separatori_passano() {
        let righe: String = (0..200).map(|i| format!("let x{i} = calcola({});\n", i * i)).collect();
        assert!(trova(&righe, 6, 30).is_none());
        assert!(trova(&"-".repeat(800), 6, 30).is_none());
        assert!(trova("", 6, 30).is_none());
    }

    /// Falsi allarmi su file veri: GUARDIANO_CORPUS è un elenco di file.
    #[test]
    fn nessun_falso_allarme_sul_corpus() {
        let Ok(elenco) = std::env::var("GUARDIANO_CORPUS") else { return };
        let (mut letti, mut falsi) = (0, 0);
        for f in std::fs::read_to_string(elenco).unwrap().lines() {
            let Ok(t) = std::fs::read_to_string(f) else { continue };
            let t: String = t.chars().take(8000).collect();
            letti += 1;
            let mut punti = (400..=t.len()).step_by(80).filter(|&i| t.is_char_boundary(i));
            if let Some(m) = punti.find_map(|fine| trova(&t[..fine], 6, 30)) {
                println!("falso allarme: {f}: {m}");
                falsi += 1;
            }
        }
        println!("{falsi} falsi allarmi su {letti} file");
        // Le tabelle di dati tutti uguali sono indistinguibili da un loop.
        assert!(falsi * 200 <= letti, "più dello 0,5% di falsi allarmi");
    }
}
