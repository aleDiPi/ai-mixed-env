//! Che cosa contiene il file di un modello e quali file vicini lo completano.
//! Legge solo l'inizio dei file. Un file rovinato o inventato dà "non so", mai un errore.
use serde_json::Value;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

/// Architetture di modelli per immagini, come le dichiarano i file GGUF.
const IMAGES: [&str; 15] =
    ["flux", "moss_image", "sd1", "sd2", "sd3", "sdxl", "qwen_image", "lumina2", "hidream", "auraflow", "chroma", "z_image", "pixart", "cosmos", "wan"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Unknown,
    Text,
    Image,
    /// Un lettore delle descrizioni che non sa conversare.
    Encoder,
    /// Il lettore T5: sd-cli lo vuole con un'opzione sua.
    T5,
    Vae,
    Vision,
    /// Un'aggiunta a un altro modello: da sola non serve.
    Lora,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contents {
    pub kind: Kind,
    /// La misura dei vettori: quelli prodotti, o per un modello di immagini quelli che aspetta.
    pub width: Option<u64>,
    pub has_encoder: bool,
    pub has_vae: bool,
    /// Legge le descrizioni con T5 e non con un modello di testo.
    pub wants_t5: bool,
}

/// I file proposti per un modello di immagini. Vuoto: non c'è, o la scelta non è sicura.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Companions {
    pub encoder: String,
    pub vae: String,
    pub vision: String,
    pub tokenizer: String,
    pub notes: Vec<&'static str>,
}

pub fn inspect(f: &Path) -> Option<Contents> {
    let is_safetensors = f.extension().is_some_and(|e| e.eq_ignore_ascii_case("safetensors"));
    if is_safetensors { read_safetensors(f) } else { read_gguf(f) }
}

// --- Lettura ---

struct Source {
    file: BufReader<File>,
    left: u64,
}

impl Source {
    fn open(f: &Path) -> Option<Self> {
        let file = File::open(f).ok()?;
        let left = file.metadata().ok()?.len();
        Some(Source { file: BufReader::with_capacity(1 << 16, file), left })
    }

    fn take(&mut self, n: u64, most: u64) -> Option<Vec<u8>> {
        self.left = self.left.checked_sub(n).filter(|_| n <= most)?;
        let mut b = vec![0; usize::try_from(n).ok()?];
        self.file.read_exact(&mut b).ok()?;
        Some(b)
    }

    fn skip(&mut self, n: u64) -> Option<()> {
        self.left = self.left.checked_sub(n)?;
        self.file.seek_relative(i64::try_from(n).ok()?).ok()
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4, 4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8, 8)?.try_into().ok()?))
    }

    fn text(&mut self) -> Option<String> {
        let n = self.u64()?;
        String::from_utf8(self.take(n, 1 << 16)?).ok()
    }

    fn skip_value(&mut self, category: u32) -> Option<()> {
        match category {
            0 | 1 | 7 => self.skip(1),
            2 | 3 => self.skip(2),
            4..=6 => self.skip(4),
            10..=12 => self.skip(8),
            8 => {
                let n = self.u64()?;
                self.skip(n)
            }
            9 => {
                let (inner, n) = (self.u32()?, self.u64()?);
                match inner {
                    0 | 1 | 7 => self.skip(n),
                    2 | 3 => self.skip(n.checked_mul(2)?),
                    4..=6 => self.skip(n.checked_mul(4)?),
                    10..=12 => self.skip(n.checked_mul(8)?),
                    // Ogni testo occupa almeno la sua lunghezza: un numero inventato finisce col file.
                    8 => (0..n).try_for_each(|_| self.skip_value(8)),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

fn read_gguf(f: &Path) -> Option<Contents> {
    let mut s = Source::open(f)?;
    if s.take(4, 4)? != b"GGUF" {
        return None;
    }
    s.u32()?; // versione
    let (tensors, keys) = (s.u64()?, s.u64()?);
    let (mut architecture, mut widths) = (String::new(), vec![]);
    for _ in 0..keys {
        let (key, category) = (s.text()?, s.u32()?);
        if key == "general.architecture" && category == 8 {
            architecture = s.text()?;
        } else if category == 4 && (key.ends_with(".embedding_length") || key == "clip.vision.projection_dim") {
            widths.push((key, u64::from(s.u32()?)));
        } else {
            s.skip_value(category)?;
        }
    }
    let mut parts = Parts::default();
    for _ in 0..tensors {
        let name = s.text()?;
        let sizes = s.u32()?;
        let mut first_size = None;
        for _ in 0..sizes {
            let n = s.u64()?;
            first_size = first_size.or(Some(n));
        }
        s.skip(12)?; // tipo e posizione
        parts.see(&name, first_size);
    }
    let of_key = |k: &str| widths.iter().find(|(name, _)| name == k).map(|(_, n)| *n);
    let own_width = if architecture == "clip" { of_key("clip.vision.projection_dim") } else { of_key(&format!("{architecture}.embedding_length")) };
    Some(parts.conclude(&architecture, own_width))
}

fn read_safetensors(f: &Path) -> Option<Contents> {
    let mut s = Source::open(f)?;
    let n = s.u64()?;
    let v: Value = serde_json::from_slice(&s.take(n, 100 << 20)?).ok()?;
    let mut parts = Parts::default();
    for (name, x) in v.as_object()?.iter().filter(|(k, _)| *k != "__metadata__") {
        // Qui le misure sono scritte al contrario rispetto ai GGUF.
        parts.see(name, x["shape"].as_array().and_then(|a| a.last()).and_then(Value::as_u64));
    }
    Some(parts.conclude("", None))
}

/// Che cosa dicono i nomi dei pezzi di cui è fatto il modello.
#[derive(Default)]
struct Parts {
    lora: bool,
    image: bool,
    text: bool,
    encoder: bool,
    vae: bool,
    has_encoder: bool,
    has_vae: bool,
    t5: bool,
    wants_t5: bool,
    expected_width: Option<u64>,
}

impl Parts {
    fn see(&mut self, name: &str, first_size: Option<u64>) {
        self.lora |= [".lora_A", ".lora_B", ".lora_up.", ".lora_down.", ".lora.up.", ".lora.down."].iter().any(|x| name.contains(x));
        let any = |l: &[&str]| l.iter().any(|x| name.starts_with(x));
        self.image |= any(&["model.diffusion_model.", "double_blocks.", "single_blocks.", "transformer_blocks.", "joint_blocks.", "input_blocks.", "noise_refiner.", "context_refiner."]);
        self.text |= any(&["token_embd.", "blk."]);
        self.encoder |= any(&["model.layers.", "model.language_model.", "text_model."]);
        self.t5 |= name.starts_with("encoder.block.");
        self.wants_t5 |= name.strip_prefix("model.diffusion_model.").unwrap_or(name).starts_with("distilled_guidance_layer.");
        self.has_encoder |= any(&["cond_stage_model.", "conditioner.", "text_encoders."]);
        self.has_vae |= name.starts_with("first_stage_model.");
        self.vae |= ["encoder.", "decoder."].iter().filter_map(|x| name.strip_prefix(x)).any(|r| ["conv_in", "conv1", "up", "down", "middle"].iter().any(|x| r.starts_with(x)));
        let entry = ["txt_in.weight", "txt_in.in_layer.weight", "context_embedder.weight", "context_embedder.linear_1.weight", "cap_embedder.1.weight"];
        if self.expected_width.is_none() && entry.iter().filter_map(|x| name.strip_suffix(x)).any(|r| r.is_empty() || r.ends_with('.')) {
            self.expected_width = first_size;
        }
    }

    fn conclude(self, architecture: &str, own_width: Option<u64>) -> Contents {
        let kind = if self.lora {
            Kind::Lora
        } else if architecture == "clip" {
            Kind::Vision
        } else if self.t5 || architecture.starts_with("t5") {
            Kind::T5
        } else if self.image || IMAGES.contains(&architecture) {
            Kind::Image
        } else if self.text || !architecture.is_empty() {
            Kind::Text
        } else if self.encoder {
            Kind::Encoder
        } else if self.vae {
            Kind::Vae
        } else {
            Kind::Unknown
        };
        let width = if kind == Kind::Image { self.expected_width } else { own_width };
        Contents { kind, width, has_encoder: self.has_encoder, has_vae: self.has_vae, wants_t5: self.wants_t5 }
    }
}

// --- File vicini ---

/// Certi modelli usano più strati del lettore insieme: aspettano un multiplo della sua misura.
fn fits(expected: u64, width: u64) -> bool {
    width > 0 && expected.is_multiple_of(width) && expected / width <= 12
}

/// I file che completano il modello di immagini `f`, tra quelli già letti.
/// Guarda solo nella sua cartella e in quelle dentro: altrove sarebbero di un altro modello.
pub fn companions(f: &Path, model: &Contents, others: &[(PathBuf, Contents)]) -> Companions {
    let home = f.parent().unwrap_or(f);
    let near: Vec<_> = others.iter().filter(|(p, _)| p != f && p.starts_with(home)).collect();
    // Con altri modelli di immagini nella stessa cartella non si sa di chi sono i file.
    let shared = near.iter().any(|(p, c)| c.kind == Kind::Image && p.parent() == Some(home));
    let only = |l: Vec<&(PathBuf, Contents)>| match l.as_slice() {
        [one] => Some((one.0.display().to_string(), one.1.width)),
        _ => None,
    };
    let mut r = Companions::default();
    let mut encoder_width = None;
    if !model.has_encoder {
        let list = near.iter().copied().filter(|(_, c)| match (c.kind, model.width, c.width) {
            (Kind::T5, ..) => model.wants_t5,
            _ if model.wants_t5 => false,
            (Kind::Text, Some(expected), Some(w)) => fits(expected, w),
            // Senza misure ci si fida solo di un file che non può essere altro.
            (Kind::Encoder, ..) => true,
            _ => false,
        });
        match only(list.collect()) {
            Some((file, width)) => (r.encoder, encoder_width) = (file, width),
            None => r.notes.push("Lettore delle descrizioni da indicare a mano"),
        }
    }
    if !model.has_vae {
        match only(near.iter().copied().filter(|(_, c)| c.kind == Kind::Vae).collect()) {
            Some((file, _)) if !shared => r.vae = file,
            _ => r.notes.push("Decodificatore da indicare a mano"),
        }
    }
    let vision = near.iter().copied().filter(|(_, c)| c.kind == Kind::Vision && encoder_width.is_some() && c.width == encoder_width);
    r.vision = only(vision.collect()).map_or(String::new(), |(file, _)| file);
    r.tokenizer = tokenizer(home);
    r
}

/// Il tokenizer.json nella cartella del modello o in una dentro, se è uno solo.
fn tokenizer(home: &Path) -> String {
    let inside = fs::read_dir(home).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
    let found: Vec<PathBuf> = std::iter::once(home.to_path_buf()).chain(inside).map(|d| d.join("tokenizer.json")).filter(|f| f.is_file()).collect();
    if let [one] = found.as_slice() { one.display().to_string() } else { String::new() }
}

/// Tutti i file di modelli nella cartella del modello e in quelle dentro.
pub fn around(f: &Path) -> Vec<(PathBuf, Contents)> {
    let mut found = vec![];
    let mut to_view: Vec<_> = f.parent().map(|d| (d.to_path_buf(), 0)).into_iter().collect();
    while let Some((d, level)) = to_view.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let (Ok(t), p) = (e.file_type(), e.path()) else { continue };
            if t.is_dir() && level < 2 {
                to_view.push((p, level + 1));
            } else if t.is_file() && found.len() < 100 && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gguf") || x.eq_ignore_ascii_case("safetensors")) {
                found.extend(inspect(&p).map(|c| (p, c)));
            }
        }
    }
    found
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Un GGUF senza dati: architettura, misura e pezzi con la loro prima dimensione.
    pub fn gguf(architecture: &str, width: u32, parts: &[(&str, u64)]) -> Vec<u8> {
        let text = |b: &mut Vec<u8>, t: &str| {
            b.extend((t.len() as u64).to_le_bytes());
            b.extend(t.as_bytes());
        };
        let mut b = b"GGUF".to_vec();
        b.extend(3u32.to_le_bytes());
        b.extend((parts.len() as u64).to_le_bytes());
        b.extend((if architecture.is_empty() { 1u64 } else { 3 }).to_le_bytes());
        // Un elenco di testi, come il vocabolario: va saltato.
        text(&mut b, "tokenizer.ggml.tokens");
        b.extend(9u32.to_le_bytes());
        b.extend(8u32.to_le_bytes());
        b.extend(2u64.to_le_bytes());
        text(&mut b, "a");
        text(&mut b, "però");
        if !architecture.is_empty() {
            text(&mut b, "general.architecture");
            b.extend(8u32.to_le_bytes());
            text(&mut b, architecture);
            text(&mut b, &if architecture == "clip" { "clip.vision.projection_dim".into() } else { format!("{architecture}.embedding_length") });
            b.extend(4u32.to_le_bytes());
            b.extend(width.to_le_bytes());
        }
        for (name, n) in parts {
            text(&mut b, name);
            b.extend(2u32.to_le_bytes());
            b.extend(n.to_le_bytes());
            b.extend(7u64.to_le_bytes());
            b.extend([0; 12]);
        }
        b
    }

    pub fn safetensors(parts: &[(&str, u64)]) -> Vec<u8> {
        let j: serde_json::Map<_, _> = parts.iter().map(|(k, n)| (k.to_string(), serde_json::json!({"dtype": "F32", "shape": [7, n], "data_offsets": [0, 0]}))).collect();
        let j = serde_json::to_vec(&j).unwrap();
        [&(j.len() as u64).to_le_bytes()[..], &j].concat()
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("file-modelli-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("altri")).unwrap();
        d
    }

    #[test]
    fn reads_what_a_file_contains() {
        let d = folder("contenuto");
        let see = |n: &str, b: Vec<u8>| {
            fs::write(d.join(n), b).unwrap();
            inspect(&d.join(n)).map(|c| (c.kind, c.width))
        };
        assert_eq!(see("a.gguf", gguf("qwen3", 4096, &[("token_embd.weight", 4096)])), Some((Kind::Text, Some(4096))));
        assert_eq!(see("b.gguf", gguf("clip", 2560, &[("v.blk.0.attn_q.weight", 1)])), Some((Kind::Vision, Some(2560))));
        // Senza architettura: decidono i nomi dei pezzi.
        assert_eq!(see("c.gguf", gguf("", 0, &[("model.diffusion_model.txt_in.in_layer.weight", 4096)])), Some((Kind::Image, Some(4096))));
        assert_eq!(see("d.safetensors", safetensors(&[("decoder.conv_in.weight", 3)])), Some((Kind::Vae, None)));
        assert_eq!(see("e.safetensors", safetensors(&[("double_blocks.0.x", 3), ("txt_in.weight", 7680)])), Some((Kind::Image, Some(7680))));
        assert_eq!(see("g.gguf", gguf("", 0, &[("cap_embedder.1.weight", 2560), ("noise_refiner.0.x", 3)])), Some((Kind::Image, Some(2560))));
        assert_eq!(see("f.safetensors", safetensors(&[("encoder.block.0.x", 3)])), Some((Kind::T5, None)));
        assert_eq!(see("i.safetensors", safetensors(&[("layers.0.proj.q.lora_A", 3)])), Some((Kind::Lora, None)));
        assert_eq!(see("l.gguf", gguf("", 0, &[("model.diffusion_model.layers.0.q.lora_B.weight", 3)])), Some((Kind::Lora, None)));
        assert_eq!(see("h.gguf", gguf("t5encoder", 4096, &[("enc.blk.0.attn_k.weight", 4096)])), Some((Kind::T5, Some(4096))));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn damaged_files_are_unknown() {
        let d = folder("rovinati");
        let f = d.join("x.gguf");
        let whole = gguf("qwen3", 4096, &[("token_embd.weight", 4096)]);
        for n in 0..whole.len() {
            fs::write(&f, &whole[..n]).unwrap();
            assert_eq!(inspect(&f), None, "{n}");
        }
        // Quantità inventate: niente attese e niente memoria occupata.
        for at in [8, 16, 24] {
            let mut b = whole.clone();
            b[at..at + 8].fill(0xff);
            fs::write(&f, b).unwrap();
            assert_eq!(inspect(&f), None);
        }
        let f = d.join("x.safetensors");
        for b in [vec![], vec![0xff; 8], [&9u64.to_le_bytes()[..], b"non json!"].concat()] {
            fs::write(&f, b).unwrap();
            assert_eq!(inspect(&f), None);
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn proposes_only_files_that_fit() {
        let d = folder("vicini");
        let model = d.join("m.gguf");
        let write = |n: &str, b: Vec<u8>| fs::write(d.join(n), b).unwrap();
        let propose = || companions(&model, &inspect(&model).unwrap(), &around(&model));
        let path = |n: &str| d.join(n).display().to_string();
        write("m.gguf", gguf("", 0, &[("model.diffusion_model.txt_in.weight", 20480)]));
        assert_eq!(propose().notes.len(), 2);
        write("altri/giusto.gguf", gguf("qwen3vl", 2560, &[("token_embd.weight", 2560)]));
        write("altri/sbagliato.gguf", gguf("qwen3", 3000, &[("token_embd.weight", 3000)]));
        write("altri/ae.safetensors", safetensors(&[("decoder.conv_in.weight", 3)]));
        write("altri/mmproj-altro.gguf", gguf("clip", 4096, &[]));
        let r = propose();
        assert_eq!((r.encoder, r.vae, r.vision.as_str(), r.notes.len()), (path("altri/giusto.gguf").replace('/', std::path::MAIN_SEPARATOR_STR), path("altri/ae.safetensors").replace('/', std::path::MAIN_SEPARATOR_STR), "", 0));
        write("altri/mmproj.gguf", gguf("clip", 2560, &[]));
        assert!(propose().vision.ends_with("mmproj.gguf"));
        assert_eq!(propose().tokenizer, "");
        write("altri/tokenizer.json", b"{}".to_vec());
        assert!(propose().tokenizer.ends_with("tokenizer.json"));
        write("tokenizer.json", b"{}".to_vec());
        assert_eq!(propose().tokenizer, "");
        for n in ["altri/tokenizer.json", "tokenizer.json"] {
            fs::remove_file(d.join(n)).unwrap();
        }
        // Due possibili: sceglie l'utente.
        write("altri/pure.gguf", gguf("llama", 2560, &[("token_embd.weight", 2560)]));
        write("altri/ae2.safetensors", safetensors(&[("decoder.conv_in.weight", 3)]));
        let r = propose();
        assert_eq!((r.encoder.as_str(), r.vae.as_str(), r.vision.as_str(), r.notes.len()), ("", "", "", 2));
        // Chi legge con T5 prende solo quello, e gli altri non lo prendono mai.
        write("altri/t5.gguf", gguf("t5encoder", 4096, &[]));
        assert_eq!(propose().encoder, "");
        write("m.gguf", gguf("", 0, &[("distilled_guidance_layer.x", 64), ("double_blocks.0.x", 1), ("txt_in.weight", 2560)]));
        assert!(propose().encoder.ends_with("t5.gguf"));
        // Un modello che contiene già tutto non chiede nulla.
        write("m.gguf", gguf("", 0, &[("model.diffusion_model.x", 1), ("first_stage_model.x", 1), ("cond_stage_model.x", 1)]));
        assert_eq!(propose(), Companions::default());
        fs::remove_dir_all(d).unwrap();
    }
}
