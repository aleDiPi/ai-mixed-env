//! Icona vicino all'orologio. È l'unica parte che resta accesa: la plancia
//! parte con un clic, come programma a parte, e finisce quando si chiude la pagina.
use crate::config;
use std::fs::{self, File};

/// Ogni sessione di Claude tiene un lucchetto condiviso: quando non ce ne sono più,
/// l'icona si spegne. Così non blocca l'aggiornamento del plugin.
pub fn mark_session() -> Option<File> {
    let f = open_item("sessioni.lock")?;
    f.try_lock_shared().ok()?;
    Some(f)
}

/// Esegue `f` se nessuna sessione di Claude è aperta.
pub fn if_last_session(f: impl FnOnce()) {
    if let Some(s) = open_item("sessioni.lock")
        && s.try_lock().is_ok()
    {
        f();
    }
}

fn open_item(name: &str) -> Option<File> {
    let d = config::folder();
    fs::create_dir_all(&d).ok()?;
    File::options().create(true).truncate(false).write(true).open(d.join(name)).ok()
}

#[cfg(not(windows))]
pub fn run(_only_with_claude: bool) -> Result<(), String> {
    Err("L'icona esiste solo su Windows.".into())
}

#[cfg(windows)]
pub use windows::run;

#[cfg(windows)]
mod windows {
    use super::open_item;
    use crate::{config, limits, engine, dashboard, version};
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

    const CLICK: u32 = WM_APP + 1;
    const NEW_STATE: u32 = WM_APP + 2;
    const OPEN: usize = 1;
    const EXIT: usize = 2;
    const EVERY: Duration = Duration::from_secs(5);
    /// Dopo un arresto l'icona lo segnala per dieci minuti.
    const SIGNAL_FOR: u64 = 600;

    macro_rules! drawings {
        ($($name:literal),*) => { [$((
            $name,
            include_bytes!(concat!("../icone/", $name, "-16.png")),
            include_bytes!(concat!("../icone/", $name, "-32.png")),
        )),*] };
    }
    static DRAWINGS: [(&str, &[u8], &[u8]); 5] = drawings!("equilibrio", "locale", "cloud", "aspetta", "fermato");

    static STATE: Mutex<(usize, String)> = Mutex::new((0, String::new()));
    /// Messaggio che Windows invia quando la barra delle applicazioni riparte.
    static TASKBAR_RESTARTED: AtomicU32 = AtomicU32::new(0);

    fn wide(t: &str) -> Vec<u16> {
        t.encode_utf16().chain([0]).collect()
    }

    /// Quale disegno mostrare e il testo che appare passando sopra col mouse.
    fn read_current() -> (usize, String) {
        let Ok(s) = dashboard::state() else { return (4, "Guardiano: stato non leggibile".into()) };
        let last_item = &s["registro"][0];
        let outcome = last_item["esito"].as_str().unwrap_or("");
        let recent = last_item["ora"].as_u64().is_some_and(|o| limits::unix_now().saturating_sub(o) < SIGNAL_FOR);
        if recent && matches!(outcome, "loop" | "silenzio" | "tempo" | "hardware") {
            return (4, format!("Guardiano: modello locale fermato ({outcome})"));
        }
        let choice = s["decisione"]["scelta"].as_str().unwrap_or("");
        let n = DRAWINGS.iter().position(|d| d.0 == choice).unwrap_or(0);
        let text = match choice {
            "locale" => "preferisce il locale",
            "cloud" => "preferisce il cloud",
            "aspetta" => "in attesa",
            _ => "tutto bene",
        };
        let reason = s["decisione"]["motivi"].as_array().and_then(|m| m.first()).and_then(Value::as_str);
        (n, format!("Guardiano: {text}{}", reason.map(|m| format!(". {m}")).unwrap_or_default()))
    }

    fn figure(n: usize) -> HICON {
        static ICONS: OnceLock<[usize; 5]> = OnceLock::new();
        ICONS.get_or_init(|| {
            // SAFETY: i dati sono PNG completi inclusi nel programma.
            unsafe {
                let side = GetSystemMetrics(SM_CXSMICON);
                DRAWINGS.map(|(_, small_one, large)| {
                    let png = if side <= 16 { small_one } else { large };
                    CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x0003_0000, side, side, 0) as usize
                })
            }
        })[n] as HICON
    }

    fn refresh(window: HWND, action: u32) -> bool {
        let Ok(state) = STATE.lock() else { return false };
        // SAFETY: la struttura ammette tutti zeri; la dimensione è quella dichiarata.
        unsafe {
            let mut d: NOTIFYICONDATAW = std::mem::zeroed();
            d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            d.hWnd = window;
            d.uID = 1;
            d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            d.uCallbackMessage = CLICK;
            d.hIcon = figure(state.0);
            // L'ultimo posto resta zero: il testo è sempre terminato.
            let places = d.szTip.len() - 1;
            for (place, c) in d.szTip[..places].iter_mut().zip(state.1.encode_utf16()) {
                *place = c;
            }
            Shell_NotifyIconW(action, &d) != 0
        }
    }

    fn menu(window: HWND) {
        // SAFETY: chiamate documentate, sul thread che possiede la finestra.
        unsafe {
            let m = CreatePopupMenu();
            AppendMenuW(m, MF_STRING, OPEN, wide("Apri la plancia").as_ptr());
            AppendMenuW(m, MF_STRING, EXIT, wide("Chiudi l'icona").as_ptr());
            SetMenuDefaultItem(m, OPEN as u32, 0);
            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            // Senza questo il menu non si chiude cliccando altrove.
            SetForegroundWindow(window);
            let choice = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, window, null());
            DestroyMenu(m);
            match choice as usize {
                OPEN => drop(dashboard::open_detached()),
                EXIT => drop(DestroyWindow(window)),
                _ => {}
            }
        }
    }

    unsafe extern "system" fn events(window: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            CLICK if l as u32 == WM_LBUTTONUP => drop(dashboard::open_detached()),
            CLICK if l as u32 == WM_RBUTTONUP => menu(window),
            NEW_STATE => drop(refresh(window, NIM_MODIFY)),
            WM_DESTROY => {
                refresh(window, NIM_DELETE);
                // SAFETY: chiude il ciclo dei messaggi di questo thread.
                unsafe { PostQuitMessage(0) };
            }
            m if m != 0 && m == TASKBAR_RESTARTED.load(Ordering::Relaxed) => drop(refresh(window, NIM_ADD)),
            // SAFETY: comportamento predefinito di Windows.
            _ => return unsafe { DefWindowProcW(window, m, w, l) },
        }
        0
    }

    /// Chi ha l'icona vi scrive la propria versione. Prima della 0.4.0 il file non c'era.
    fn mark() -> std::path::PathBuf {
        config::folder().join("icona.versione")
    }

    /// Dopo un aggiornamento l'icona vecchia aprirebbe ancora la plancia vecchia: le chiede
    /// di chiudersi e ne prende il posto. Vero se il posto è libero.
    fn replaces(single: &std::fs::File) -> bool {
        let its_own = std::fs::read_to_string(mark()).unwrap_or_default();
        if !version::oldest(&its_own, version::CURRENT) {
            return false;
        }
        let name = wide("GuardianoIcona");
        // SAFETY: cerca la finestra dell'icona e le invia il messaggio di chiusura.
        unsafe {
            let f = FindWindowW(name.as_ptr(), name.as_ptr());
            if f.is_null() || PostMessageW(f, WM_CLOSE, 0, 0) == 0 {
                return false;
            }
        }
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            if single.try_lock().is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    pub fn run(only_with_claude: bool) -> Result<(), String> {
        let single = open_item("icona.lock").ok_or("cartella del Guardiano non scrivibile")?;
        if single.try_lock().is_err() && !replaces(&single) {
            return Ok(()); // C'è già un'icona, non più vecchia di questa.
        }
        let _ = std::fs::write(mark(), version::CURRENT);
        let sessions = open_item("sessioni.lock").ok_or("cartella del Guardiano non scrivibile")?;
        *STATE.lock().unwrap() = read_current();
        // SAFETY: classe e finestra nascosta create e usate su questo thread.
        unsafe {
            let name = wide("GuardianoIcona");
            let module = GetModuleHandleW(null());
            let mut class: WNDCLASSW = std::mem::zeroed();
            class.lpfnWndProc = Some(events);
            class.hInstance = module;
            class.lpszClassName = name.as_ptr();
            RegisterClassW(&class);
            TASKBAR_RESTARTED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
            let f = CreateWindowExW(0, name.as_ptr(), name.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), module, null());
            if f.is_null() {
                return Err("Windows non ha creato la finestra dell'icona.".into());
            }
            println!("Icona {}", if refresh(f, NIM_ADD) { "pronta" } else { "in attesa della barra" });
            let window = f as usize;
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(EVERY);
                    // Il lucchetto riesce solo se nessuna sessione di Claude è aperta.
                    if only_with_claude && sessions.try_lock().is_ok() {
                        // Se una sessione è stata chiusa di colpo, il modello è rimasto acceso.
                        engine::close();
                        PostMessageW(window as HWND, WM_CLOSE, 0, 0);
                        return;
                    }
                    let new_one = read_current();
                    let mut s = STATE.lock().unwrap();
                    if *s != new_one {
                        *s = new_one;
                        drop(s);
                        PostMessageW(window as HWND, NEW_STATE, 0, 0);
                    }
                }
            });
            let mut m: MSG = std::mem::zeroed();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        let _ = std::fs::remove_file(mark());
        drop(single);
        Ok(())
    }
}
