//! Lettura dei sensori senza diritti di amministratore.
use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use sysinfo::{MINIMUM_CPU_UPDATE_INTERVAL, System};

/// Un valore assente significa che il sensore non è disponibile.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Letture {
    pub gpu_temp: Option<u32>,
    pub gpu_hotspot: Option<u32>,
    pub gpu_carico: Option<u32>,
    pub gpu_watt: Option<u32>,
    pub vram_usata_mb: Option<u32>,
    pub vram_totale_mb: Option<u32>,
    /// Quella che non è del modello locale: la calcola `motore::completa`.
    pub vram_altri_mb: Option<u32>,
    pub gioco_a_schermo_intero: bool,
    pub cpu_carico: Option<u32>,
    pub ram_libera_gb: Option<f64>,
    pub ram_totale_gb: Option<f64>,
}

fn sistema() -> Option<&'static Mutex<System>> {
    static S: OnceLock<Option<Mutex<System>>> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = System::new().ok()?;
        s.refresh_cpu_usage();
        std::thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL);
        Some(Mutex::new(s))
    })
    .as_ref()
}

pub fn leggi() -> Letture {
    let mut l = Letture::default();
    if let Some(Ok(mut s)) = sistema().map(Mutex::lock) {
        s.refresh_cpu_usage();
        s.refresh_memory();
        l.cpu_carico = Some(s.global_cpu_usage().round() as u32);
        if s.total_memory() > 0 {
            let gb = |b: u64| (b as f64 / 1_073_741_824.0 * 10.0).round() / 10.0;
            l.ram_libera_gb = Some(gb(s.available_memory()));
            l.ram_totale_gb = Some(gb(s.total_memory()));
        }
    }
    #[cfg(windows)]
    amd::aggiungi(&mut l);
    l.gioco_a_schermo_intero = schermo_intero(l.gpu_carico);
    l
}

/// Windows sa se c'è un programma a schermo intero. Un video lo è anche lui:
/// conta solo se la scheda video lavora davvero.
#[cfg(windows)]
fn schermo_intero(gpu_carico: Option<u32>) -> bool {
    use windows_sys::Win32::UI::Shell::{QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    const GPU_AL_LAVORO: u32 = 25;
    let mut s = 0;
    // SAFETY: scrive solo nella variabile passata.
    if unsafe { SHQueryUserNotificationState(&mut s) } != 0 {
        return false;
    }
    s == QUNS_RUNNING_D3D_FULL_SCREEN || (s == QUNS_BUSY && gpu_carico.is_some_and(|g| g >= GPU_AL_LAVORO))
}

#[cfg(not(windows))]
fn schermo_intero(_gpu_carico: Option<u32>) -> bool {
    false
}

/// Media di tre letture: un picco di un istante non conta come carico.
pub fn leggi_media() -> Letture {
    let mut letture = vec![leggi()];
    for _ in 0..2 {
        std::thread::sleep(Duration::from_millis(300));
        letture.push(leggi());
    }
    let media = |f: fn(&Letture) -> Option<u32>| {
        let v: Vec<u32> = letture.iter().filter_map(f).collect();
        (!v.is_empty()).then(|| v.iter().sum::<u32>() / v.len() as u32)
    };
    Letture {
        gpu_carico: media(|l| l.gpu_carico),
        cpu_carico: media(|l| l.cpu_carico),
        ..letture[2].clone()
    }
}

/// Schede AMD, tramite la libreria ADL installata con il driver.
/// https://github.com/GPUOpen-LibrariesAndSDKs/display-library
#[cfg(windows)]
mod amd {
    use super::Letture;
    use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
    use std::ffi::{c_int, c_void};
    use std::ptr::null_mut;
    use std::sync::{Mutex, OnceLock};

    // Posizioni di ADLSensorType in adl_defines.h
    const TEMP_EDGE: usize = 8;
    const CARICO_GFX: usize = 19;
    const WATT: usize = 23;
    const TEMP_HOTSPOT: usize = 27;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Sensore {
        presente: c_int,
        valore: c_int,
    }

    #[repr(C)]
    struct Uscita {
        dimensione: c_int,
        sensori: [Sensore; 256],
    }

    type Crea = unsafe extern "C" fn(unsafe extern "system" fn(c_int) -> *mut c_void, c_int, *mut *mut c_void) -> c_int;
    type Quante = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
    type Interroga = unsafe extern "C" fn(*mut c_void, c_int, *mut Uscita) -> c_int;
    type Vram = unsafe extern "C" fn(*mut c_void, c_int, *mut c_int) -> c_int;

    type Memoria = unsafe extern "C" fn(*mut c_void, c_int, *mut [i64; 64]) -> c_int;

    unsafe extern "C" {
        fn malloc(n: usize) -> *mut c_void;
    }

    unsafe extern "system" fn alloca(n: c_int) -> *mut c_void {
        unsafe { malloc(n.max(0) as usize) }
    }

    struct Adl {
        _libreria: Library,
        contesto: *mut c_void,
        scheda: c_int,
        interroga: Interroga,
        vram: Option<Vram>,
        vram_totale_mb: Option<u32>,
    }
    // SAFETY: il contesto si usa sempre dietro il Mutex, da un thread alla volta.
    unsafe impl Send for Adl {}

    fn uscita_vuota() -> Uscita {
        Uscita {
            dimensione: size_of::<Uscita>() as c_int,
            sensori: [Sensore { presente: 0, valore: 0 }; 256],
        }
    }

    fn apri() -> Option<Adl> {
        // SAFETY: le firme seguono adl_sdk.h; la DLL si cerca solo in System32
        // e resta caricata finché esistono le funzioni prese da essa.
        unsafe {
            let lib = Library::load_with_flags("atiadlxx.dll", LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let crea = *lib.get::<Crea>(b"ADL2_Main_Control_Create\0").ok()?;
            let quante = *lib.get::<Quante>(b"ADL2_Adapter_NumberOfAdapters_Get\0").ok()?;
            let interroga = *lib.get::<Interroga>(b"ADL2_New_QueryPMLogData_Get\0").ok()?;
            // ADL2_Adapter_VRAMUsage_Get sulla RX 6800 dà valori più grandi della memoria installata.
            let vram = lib.get::<Vram>(b"ADL2_Adapter_DedicatedVRAMUsage_Get\0").ok().map(|f| *f);
            let mut contesto = null_mut();
            if crea(alloca, 1, &mut contesto) != 0 {
                return None;
            }
            let mut n = 0;
            if quante(contesto, &mut n) != 0 {
                return None;
            }
            // La prima scheda che riporta la temperatura.
            let scheda = (0..n).find(|&i| {
                let mut u = uscita_vuota();
                interroga(contesto, i, &mut u) == 0 && u.sensori[TEMP_EDGE].presente != 0
            })?;
            // ADLMemoryInfo comincia con la memoria in byte e occupa 272 byte: qui ce n'è di più.
            let mut info = [0i64; 64];
            let vram_totale_mb = lib
                .get::<Memoria>(b"ADL2_Adapter_MemoryInfo_Get\0")
                .ok()
                .filter(|f| f(contesto, scheda, &mut info) == 0)
                .and_then(|_| u32::try_from(info[0] / 1_048_576).ok())
                .filter(|&mb| mb > 0);
            Some(Adl { _libreria: lib, contesto, scheda, interroga, vram, vram_totale_mb })
        }
    }

    pub fn aggiungi(l: &mut Letture) {
        static ADL: OnceLock<Option<Mutex<Adl>>> = OnceLock::new();
        let Some(m) = ADL.get_or_init(|| apri().map(Mutex::new)) else { return };
        let Ok(a) = m.lock() else { return };
        let mut u = uscita_vuota();
        // SAFETY: contesto e scheda sono quelli verificati in apri().
        if unsafe { (a.interroga)(a.contesto, a.scheda, &mut u) } == 0 {
            let v = |i: usize| {
                let s = u.sensori[i];
                (s.presente != 0).then(|| u32::try_from(s.valore).ok()).flatten()
            };
            l.gpu_temp = v(TEMP_EDGE);
            l.gpu_hotspot = v(TEMP_HOTSPOT);
            l.gpu_carico = v(CARICO_GFX);
            l.gpu_watt = v(WATT);
        }
        l.vram_totale_mb = a.vram_totale_mb;
        if let Some(f) = a.vram {
            let mut mb = 0;
            // SAFETY: come sopra.
            if unsafe { f(a.contesto, a.scheda, &mut mb) } == 0 {
                l.vram_usata_mb = u32::try_from(mb).ok();
            }
        }
    }
}
