//! Codice QR del link per gli altri dispositivi: si inquadra con il telefono, senza passare da una chat.
//! Una sola misura, la versione 4 con correzione L: 33 quadretti per lato, fino a 78 byte.

const SIDE: usize = 33;
const DATA: usize = 80;
const CORRECTION: usize = 20;
/// Correzione L e maschera 0, già con il loro controllo.
const FORMAT: u32 = 0b111_0111_1100_0100;

/// Una riga di 0 e 1 per ogni fila di quadretti. `None` se il testo è troppo lungo.
pub fn rows(text: &str) -> Option<Vec<String>> {
    let mut g = Grid { dark: [[false; SIDE]; SIDE], fixed: [[false; SIDE]; SIDE] };
    g.fixed_parts();
    g.fill(&codewords(text.as_bytes())?);
    Some(g.dark.iter().map(|r| r.iter().map(|d| if *d { '1' } else { '0' }).collect()).collect())
}

/// Modo a byte, lunghezza, testo, riempimento e infine la correzione degli errori.
fn codewords(text: &[u8]) -> Option<Vec<u8>> {
    if text.len() > DATA - 2 {
        return None;
    }
    // Quattro bit di modo e otto di lunghezza spostano tutto di mezzo byte.
    let mut v = vec![0x40 | (text.len() >> 4) as u8];
    let mut half = (text.len() as u8) << 4;
    for b in text {
        v.push(half | b >> 4);
        half = b << 4;
    }
    v.push(half);
    for filler in [0xEC, 0x11].into_iter().cycle().take(DATA - v.len()) {
        v.push(filler);
    }
    let correction = remainder(&v);
    v.extend(correction);
    Some(v)
}

/// Prodotto nel campo usato dai QR.
fn times(a: u8, b: u8) -> u8 {
    let mut z = 0u16;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11D);
        z ^= u16::from(b >> i & 1) * u16::from(a);
    }
    z as u8
}

fn remainder(data: &[u8]) -> Vec<u8> {
    let mut divisor = vec![0u8; CORRECTION];
    divisor[CORRECTION - 1] = 1;
    let mut root = 1;
    for _ in 0..CORRECTION {
        for i in 0..CORRECTION {
            divisor[i] = times(divisor[i], root) ^ divisor.get(i + 1).copied().unwrap_or(0);
        }
        root = times(root, 2);
    }
    let mut r = vec![0u8; CORRECTION];
    for b in data {
        let factor = b ^ r.remove(0);
        r.push(0);
        for (x, d) in r.iter_mut().zip(&divisor) {
            *x ^= times(*d, factor);
        }
    }
    r
}

struct Grid {
    dark: [[bool; SIDE]; SIDE],
    fixed: [[bool; SIDE]; SIDE],
}

impl Grid {
    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y][x] = dark;
        self.fixed[y][x] = true;
    }

    fn fixed_parts(&mut self) {
        for i in 0..SIDE {
            self.set(6, i, i % 2 == 0);
            self.set(i, 6, i % 2 == 0);
        }
        // I tre riquadri agli angoli, con il loro bordo chiaro, e quello piccolo.
        for (cx, cy) in [(3, 3), (SIDE - 4, 3), (3, SIDE - 4)] {
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let distance = x.abs_diff(cx).max(y.abs_diff(cy));
                    if distance <= 4 {
                        self.set(x, y, distance != 2 && distance != 4);
                    }
                }
            }
        }
        for y in 24..29 {
            for x in 24..29 {
                self.set(x, y, x.abs_diff(26).max(y.abs_diff(26)) != 1);
            }
        }
        let bit = |i: usize| FORMAT >> i & 1 == 1;
        for i in 0..6 {
            self.set(8, i, bit(i));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 {
            self.set(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set(SIDE - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set(8, SIDE + i - 15, bit(i));
        }
        self.set(8, SIDE - 8, true);
    }

    /// A zig-zag dal basso a destra, due colonne alla volta, saltando le parti fisse.
    fn fill(&mut self, words: &[u8]) {
        let mut bits = words.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1));
        let mut right = SIDE - 1;
        loop {
            for step in 0..SIDE {
                let y = if (right + 1) & 2 == 0 { SIDE - 1 - step } else { step };
                for x in [right, right - 1] {
                    if !self.fixed[y][x] {
                        self.dark[y][x] = bits.next().unwrap_or(false) ^ ((x + y) % 2 == 0);
                    }
                }
            }
            right = match right {
                1 => return,
                8 => 5,
                r => r - 2,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_and_limit() {
        let r = rows("http://192.168.1.10:47811/#invito=00112233445566778899aabbccddeeff").unwrap();
        assert!(r.len() == SIDE && r.iter().all(|x| x.len() == SIDE));
        assert!(r[0].starts_with("11111110") && r[0].ends_with("01111111") && r[SIDE - 1].starts_with("11111110"));
        assert!(rows(&"x".repeat(78)).is_some() && rows(&"x".repeat(79)).is_none());
    }

    #[test]
    fn correction_divides_exactly() {
        // Dati e correzione insieme danno resto zero: è ciò che controlla chi legge il codice.
        let v = codewords(b"prova").unwrap();
        assert_eq!(v.len(), DATA + CORRECTION);
        assert!(remainder(&v).iter().all(|b| *b == 0));
    }
}
