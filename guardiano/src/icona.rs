//! Icona vicino all'orologio. È l'unica parte che resta accesa: la plancia
//! parte con un clic, come programma a parte, e finisce quando si chiude la pagina.
use crate::config;
use std::fs::{self, File};

/// Ogni sessione di Claude tiene un lucchetto condiviso: quando non ce ne sono più,
/// l'icona si spegne. Così non blocca l'aggiornamento del plugin.
pub fn segna_sessione() -> Option<File> {
    let f = apri("sessioni.lock")?;
    f.try_lock_shared().ok()?;
    Some(f)
}

/// Esegue `f` se nessuna sessione di Claude è aperta.
pub fn se_ultima_sessione(f: impl FnOnce()) {
    if let Some(s) = apri("sessioni.lock")
        && s.try_lock().is_ok()
    {
        f();
    }
}

fn apri(nome: &str) -> Option<File> {
    let d = config::cartella();
    fs::create_dir_all(&d).ok()?;
    File::options().create(true).truncate(false).write(true).open(d.join(nome)).ok()
}

#[cfg(not(windows))]
pub fn avvia(_solo_con_claude: bool) -> Result<(), String> {
    Err("L'icona esiste solo su Windows.".into())
}

#[cfg(windows)]
pub use windows::avvia;

#[cfg(windows)]
mod windows {
    use super::apri;
    use crate::{config, limiti, motore, plancia, versione};
    use serde_json::Value;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const CLIC: u32 = WM_APP + 1;
    const NUOVO_STATO: u32 = WM_APP + 2;
    const APRI: usize = 1;
    const ESCI: usize = 2;
    const OGNI: Duration = Duration::from_secs(5);
    /// Dopo un arresto l'icona lo segnala per dieci minuti.
    const SEGNALA: u64 = 600;

    macro_rules! disegni {
        ($($nome:literal),*) => { [$((
            $nome,
            include_bytes!(concat!("../icone/", $nome, "-16.png")),
            include_bytes!(concat!("../icone/", $nome, "-32.png")),
        )),*] };
    }
    static DISEGNI: [(&str, &[u8], &[u8]); 5] = disegni!("equilibrio", "locale", "cloud", "aspetta", "fermato");

    static STATO: Mutex<(usize, String)> = Mutex::new((0, String::new()));
    /// Messaggio che Windows invia quando la barra delle applicazioni riparte.
    static BARRA_RIAVVIATA: AtomicU32 = AtomicU32::new(0);

    fn largo(t: &str) -> Vec<u16> {
        t.encode_utf16().chain([0]).collect()
    }

    /// Quale disegno mostrare e il testo che appare passando sopra col mouse.
    fn leggi() -> (usize, String) {
        let Ok(s) = plancia::stato() else { return (4, "Guardiano: stato non leggibile".into()) };
        let ultimo = &s["registro"][0];
        let esito = ultimo["esito"].as_str().unwrap_or("");
        let recente = ultimo["ora"].as_u64().is_some_and(|o| limiti::adesso().saturating_sub(o) < SEGNALA);
        if recente && matches!(esito, "loop" | "silenzio" | "tempo" | "hardware") {
            return (4, format!("Guardiano: modello locale fermato ({esito})"));
        }
        let scelta = s["decisione"]["scelta"].as_str().unwrap_or("");
        let n = DISEGNI.iter().position(|d| d.0 == scelta).unwrap_or(0);
        let testo = match scelta {
            "locale" => "preferisce il locale",
            "cloud" => "preferisce il cloud",
            "aspetta" => "in attesa",
            _ => "tutto bene",
        };
        let motivo = s["decisione"]["motivi"].as_array().and_then(|m| m.first()).and_then(Value::as_str);
        (n, format!("Guardiano: {testo}{}", motivo.map(|m| format!(". {m}")).unwrap_or_default()))
    }

    fn figura(n: usize) -> HICON {
        static ICONE: OnceLock<[usize; 5]> = OnceLock::new();
        ICONE.get_or_init(|| {
            // SAFETY: i dati sono PNG completi inclusi nel programma.
            unsafe {
                let lato = GetSystemMetrics(SM_CXSMICON);
                DISEGNI.map(|(_, piccolo, grande)| {
                    let png = if lato <= 16 { piccolo } else { grande };
                    CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x0003_0000, lato, lato, 0) as usize
                })
            }
        })[n] as HICON
    }

    fn aggiorna(finestra: HWND, azione: u32) -> bool {
        let Ok(stato) = STATO.lock() else { return false };
        // SAFETY: la struttura ammette tutti zeri; la dimensione è quella dichiarata.
        unsafe {
            let mut d: NOTIFYICONDATAW = std::mem::zeroed();
            d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            d.hWnd = finestra;
            d.uID = 1;
            d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            d.uCallbackMessage = CLIC;
            d.hIcon = figura(stato.0);
            // L'ultimo posto resta zero: il testo è sempre terminato.
            let posti = d.szTip.len() - 1;
            for (posto, c) in d.szTip[..posti].iter_mut().zip(stato.1.encode_utf16()) {
                *posto = c;
            }
            Shell_NotifyIconW(azione, &d) != 0
        }
    }

    fn menu(finestra: HWND) {
        // SAFETY: chiamate documentate, sul thread che possiede la finestra.
        unsafe {
            let m = CreatePopupMenu();
            AppendMenuW(m, MF_STRING, APRI, largo("Apri la plancia").as_ptr());
            AppendMenuW(m, MF_STRING, ESCI, largo("Chiudi l'icona").as_ptr());
            SetMenuDefaultItem(m, APRI as u32, 0);
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            // Senza questo il menu non si chiude cliccando altrove.
            SetForegroundWindow(finestra);
            let scelta = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, finestra, null());
            DestroyMenu(m);
            match scelta as usize {
                APRI => drop(plancia::apri_a_parte()),
                ESCI => drop(DestroyWindow(finestra)),
                _ => {}
            }
        }
    }

    unsafe extern "system" fn eventi(finestra: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            CLIC if l as u32 == WM_LBUTTONUP => drop(plancia::apri_a_parte()),
            CLIC if l as u32 == WM_RBUTTONUP => menu(finestra),
            NUOVO_STATO => drop(aggiorna(finestra, NIM_MODIFY)),
            WM_DESTROY => {
                aggiorna(finestra, NIM_DELETE);
                // SAFETY: chiude il ciclo dei messaggi di questo thread.
                unsafe { PostQuitMessage(0) };
            }
            m if m != 0 && m == BARRA_RIAVVIATA.load(Ordering::Relaxed) => drop(aggiorna(finestra, NIM_ADD)),
            // SAFETY: comportamento predefinito di Windows.
            _ => return unsafe { DefWindowProcW(finestra, m, w, l) },
        }
        0
    }

    /// Chi ha l'icona vi scrive la propria versione. Prima della 0.4.0 il file non c'era.
    fn segno() -> std::path::PathBuf {
        config::cartella().join("icona.versione")
    }

    /// Dopo un aggiornamento l'icona vecchia aprirebbe ancora la plancia vecchia: le chiede
    /// di chiudersi e ne prende il posto. Vero se il posto è libero.
    fn sostituisce(unica: &std::fs::File) -> bool {
        let sua = std::fs::read_to_string(segno()).unwrap_or_default();
        if !versione::piu_vecchia(&sua, versione::QUESTA) {
            return false;
        }
        let nome = largo("GuardianoIcona");
        // SAFETY: cerca la finestra dell'icona e le invia il messaggio di chiusura.
        unsafe {
            let f = FindWindowW(nome.as_ptr(), nome.as_ptr());
            if f.is_null() || PostMessageW(f, WM_CLOSE, 0, 0) == 0 {
                return false;
            }
        }
        let inizio = Instant::now();
        while inizio.elapsed() < Duration::from_secs(10) {
            if unica.try_lock().is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    pub fn avvia(solo_con_claude: bool) -> Result<(), String> {
        let unica = apri("icona.lock").ok_or("cartella del Guardiano non scrivibile")?;
        if unica.try_lock().is_err() && !sostituisce(&unica) {
            return Ok(()); // C'è già un'icona, non più vecchia di questa.
        }
        let _ = std::fs::write(segno(), versione::QUESTA);
        let sessioni = apri("sessioni.lock").ok_or("cartella del Guardiano non scrivibile")?;
        *STATO.lock().unwrap() = leggi();
        // SAFETY: classe e finestra nascosta create e usate su questo thread.
        unsafe {
            let nome = largo("GuardianoIcona");
            let modulo = GetModuleHandleW(null());
            let mut classe: WNDCLASSW = std::mem::zeroed();
            classe.lpfnWndProc = Some(eventi);
            classe.hInstance = modulo;
            classe.lpszClassName = nome.as_ptr();
            RegisterClassW(&classe);
            BARRA_RIAVVIATA.store(RegisterWindowMessageW(largo("TaskbarCreated").as_ptr()), Ordering::Relaxed);
            let f = CreateWindowExW(0, nome.as_ptr(), nome.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), modulo, null());
            if f.is_null() {
                return Err("Windows non ha creato la finestra dell'icona.".into());
            }
            println!("Icona {}", if aggiorna(f, NIM_ADD) { "pronta" } else { "in attesa della barra" });
            let finestra = f as usize;
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(OGNI);
                    // Il lucchetto riesce solo se nessuna sessione di Claude è aperta.
                    if solo_con_claude && sessioni.try_lock().is_ok() {
                        // Se una sessione è stata chiusa di colpo, il modello è rimasto acceso.
                        motore::chiudi();
                        PostMessageW(finestra as HWND, WM_CLOSE, 0, 0);
                        return;
                    }
                    let nuovo = leggi();
                    let mut s = STATO.lock().unwrap();
                    if *s != nuovo {
                        *s = nuovo;
                        drop(s);
                        PostMessageW(finestra as HWND, NUOVO_STATO, 0, 0);
                    }
                }
            });
            let mut m: MSG = std::mem::zeroed();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        let _ = std::fs::remove_file(segno());
        drop(unica);
        Ok(())
    }
}
