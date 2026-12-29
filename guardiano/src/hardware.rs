//! Lettura dei sensori senza diritti di amministratore.
use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use sysinfo::{MINIMUM_CPU_UPDATE_INTERVAL, System};

/// Un valore assente significa che il sensore non è disponibile.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Readings {
    pub gpu_temp: Option<u32>,
    pub gpu_hotspot: Option<u32>,
    #[serde(rename = "gpu_carico")]
    pub gpu_load: Option<u32>,
    pub gpu_watt: Option<u32>,
    #[serde(rename = "vram_usata_mb")]
    pub used_vram_mb: Option<u32>,
    #[serde(rename = "vram_totale_mb")]
    pub total_vram_mb: Option<u32>,
    /// Quella che non è del modello locale: la calcola `engine::complete`.
    #[serde(rename = "vram_altri_mb")]
    pub others_vram_mb: Option<u32>,
    #[serde(rename = "gioco_a_schermo_intero")]
    pub fullscreen_game: bool,
    #[serde(rename = "cpu_carico")]
    pub cpu_load: Option<u32>,
    #[serde(rename = "ram_libera_gb")]
    pub free_ram_gb: Option<f64>,
    #[serde(rename = "ram_totale_gb")]
    pub total_ram_gb: Option<f64>,
}

fn system() -> Option<&'static Mutex<System>> {
    static S: OnceLock<Option<Mutex<System>>> = OnceLock::new();
    S.get_or_init(|| {
        let mut s = System::new().ok()?;
        s.refresh_cpu_usage();
        std::thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL);
        Some(Mutex::new(s))
    })
    .as_ref()
}

pub fn read_current() -> Readings {
    let mut l = Readings::default();
    if let Some(Ok(mut s)) = system().map(Mutex::lock) {
        s.refresh_cpu_usage();
        s.refresh_memory();
        l.cpu_load = Some(s.global_cpu_usage().round() as u32);
        if s.total_memory() > 0 {
            let gb = |b: u64| (b as f64 / 1_073_741_824.0 * 10.0).round() / 10.0;
            l.free_ram_gb = Some(gb(s.available_memory()));
            l.total_ram_gb = Some(gb(s.total_memory()));
        }
    }
    #[cfg(windows)]
    amd::add_item(&mut l);
    l.fullscreen_game = fullscreen(l.gpu_load);
    l
}

/// Windows sa se c'è un programma a schermo intero. Un video lo è anche lui:
/// conta solo se la scheda video lavora davvero.
#[cfg(windows)]
fn fullscreen(gpu_load: Option<u32>) -> bool {
    use windows_sys::Win32::UI::Shell::{QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    const GPU_WORKING: u32 = 25;
    let mut s = 0;
    // SAFETY: scrive solo nella variabile passata.
    if unsafe { SHQueryUserNotificationState(&mut s) } != 0 {
        return false;
    }
    s == QUNS_RUNNING_D3D_FULL_SCREEN || (s == QUNS_BUSY && gpu_load.is_some_and(|g| g >= GPU_WORKING))
}

#[cfg(not(windows))]
fn fullscreen(_gpu_load: Option<u32>) -> bool {
    false
}

/// Media di tre letture: un picco di un istante non conta come carico.
pub fn read_average() -> Readings {
    let mut readings = vec![read_current()];
    for _ in 0..2 {
        std::thread::sleep(Duration::from_millis(300));
        readings.push(read_current());
    }
    let average = |f: fn(&Readings) -> Option<u32>| {
        let v: Vec<u32> = readings.iter().filter_map(f).collect();
        (!v.is_empty()).then(|| v.iter().sum::<u32>() / v.len() as u32)
    };
    Readings {
        gpu_load: average(|l| l.gpu_load),
        cpu_load: average(|l| l.cpu_load),
        ..readings[2].clone()
    }
}

/// Schede AMD, tramite la libreria ADL installata con il driver.
/// https://github.com/GPUOpen-LibrariesAndSDKs/display-library
#[cfg(windows)]
mod amd {
    use super::Readings;
    use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
    use std::ffi::{c_int, c_void};
    use std::ptr::null_mut;
    use std::sync::{Mutex, OnceLock};

    // Posizioni di ADLSensorType in adl_defines.h
    const TEMP_EDGE: usize = 8;
    const GFX_LOAD: usize = 19;
    const WATT: usize = 23;
    const TEMP_HOTSPOT: usize = 27;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Sensor {
        present: c_int,
        setting: c_int,
    }

    #[repr(C)]
    struct Output {
        size: c_int,
        sensors: [Sensor; 256],
    }

    type Create = unsafe extern "C" fn(unsafe extern "system" fn(c_int) -> *mut c_void, c_int, *mut *mut c_void) -> c_int;
    type HowMany = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
    type Query = unsafe extern "C" fn(*mut c_void, c_int, *mut Output) -> c_int;
    type Vram = unsafe extern "C" fn(*mut c_void, c_int, *mut c_int) -> c_int;

    type EngineMemory = unsafe extern "C" fn(*mut c_void, c_int, *mut [i64; 64]) -> c_int;

    unsafe extern "C" {
        fn malloc(n: usize) -> *mut c_void;
    }

    unsafe extern "system" fn allocate(n: c_int) -> *mut c_void {
        unsafe { malloc(n.max(0) as usize) }
    }

    struct Adl {
        _library: Library,
        context: *mut c_void,
        card: c_int,
        query: Query,
        vram: Option<Vram>,
        total_vram_mb: Option<u32>,
    }
    // SAFETY: il contesto si usa sempre dietro il Mutex, da un thread alla volta.
    unsafe impl Send for Adl {}

    fn empty_output() -> Output {
        Output {
            size: size_of::<Output>() as c_int,
            sensors: [Sensor { present: 0, setting: 0 }; 256],
        }
    }

    fn open_item() -> Option<Adl> {
        // SAFETY: le firme seguono adl_sdk.h; la DLL si cerca solo in System32
        // e resta caricata finché esistono le funzioni prese da essa.
        unsafe {
            let lib = Library::load_with_flags("atiadlxx.dll", LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let create_new_item = *lib.get::<Create>(b"ADL2_Main_Control_Create\0").ok()?;
            let how_many = *lib.get::<HowMany>(b"ADL2_Adapter_NumberOfAdapters_Get\0").ok()?;
            let query = *lib.get::<Query>(b"ADL2_New_QueryPMLogData_Get\0").ok()?;
            // ADL2_Adapter_VRAMUsage_Get sulla RX 6800 dà valori più grandi della memoria installata.
            let vram = lib.get::<Vram>(b"ADL2_Adapter_DedicatedVRAMUsage_Get\0").ok().map(|f| *f);
            let mut context = null_mut();
            if create_new_item(allocate, 1, &mut context) != 0 {
                return None;
            }
            let mut n = 0;
            if how_many(context, &mut n) != 0 {
                return None;
            }
            // La prima scheda che riporta la temperatura.
            let card = (0..n).find(|&i| {
                let mut u = empty_output();
                query(context, i, &mut u) == 0 && u.sensors[TEMP_EDGE].present != 0
            })?;
            // ADLMemoryInfo comincia con la memoria in byte e occupa 272 byte: qui ce n'è di più.
            let mut info = [0i64; 64];
            let total_vram_mb = lib
                .get::<EngineMemory>(b"ADL2_Adapter_MemoryInfo_Get\0")
                .ok()
                .filter(|f| f(context, card, &mut info) == 0)
                .and_then(|_| u32::try_from(info[0] / 1_048_576).ok())
                .filter(|&mb| mb > 0);
            Some(Adl { _library: lib, context, card, query, vram, total_vram_mb })
        }
    }

    pub fn add_item(l: &mut Readings) {
        static ADL: OnceLock<Option<Mutex<Adl>>> = OnceLock::new();
        let Some(m) = ADL.get_or_init(|| open_item().map(Mutex::new)) else { return };
        let Ok(a) = m.lock() else { return };
        let mut u = empty_output();
        // SAFETY: contesto e scheda sono quelli verificati in apri().
        if unsafe { (a.query)(a.context, a.card, &mut u) } == 0 {
            let v = |i: usize| {
                let s = u.sensors[i];
                (s.present != 0).then(|| u32::try_from(s.setting).ok()).flatten()
            };
            l.gpu_temp = v(TEMP_EDGE);
            l.gpu_hotspot = v(TEMP_HOTSPOT);
            l.gpu_load = v(GFX_LOAD);
            l.gpu_watt = v(WATT);
        }
        l.total_vram_mb = a.total_vram_mb;
        if let Some(f) = a.vram {
            let mut mb = 0;
            // SAFETY: come sopra.
            if unsafe { f(a.context, a.card, &mut mb) } == 0 {
                l.used_vram_mb = u32::try_from(mb).ok();
            }
        }
    }
}
