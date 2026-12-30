//! Quanto costa creare un'immagine: tempi delle fasi, memoria e scheda video.
use crate::hardware::Readings;
use serde::Serialize;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

const INTERVAL: Duration = Duration::from_millis(500);

/// Durata delle fasi in secondi. None se non si può sapere.
#[derive(Debug, Default, PartialEq)]
struct Phases {
    prepare: Option<f64>,
    per_step: Option<f64>,
    finish: Option<f64>,
}

/// `steps`: passo completato e secondi dall'avvio, in ordine crescente. `total`: durata totale.
/// Il primo passo finisce quando compare: la sua durata si ricava dagli altri, il resto è preparazione.
fn phases(steps: &[(u32, f64)], total: f64) -> Phases {
    let (Some(first), Some(last)) = (steps.first(), steps.last()) else { return Phases::default() };
    let finish = Some((total - last.1).max(0.0));
    if last.0 <= first.0 {
        return Phases { finish, ..Default::default() };
    }
    let per_step = (last.1 - first.1) / f64::from(last.0 - first.0);
    Phases { prepare: Some((first.1 - per_step * f64::from(first.0)).max(0.0)), per_step: Some(per_step), finish }
}

/// Un valore assente significa che il PC non lo sa misurare.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Measures {
    #[serde(rename = "secondi")]
    pub seconds: f64,
    #[serde(rename = "secondi_preparazione")]
    pub prepare: Option<f64>,
    #[serde(rename = "secondi_passo")]
    pub per_step: Option<f64>,
    #[serde(rename = "secondi_finitura")]
    pub finish: Option<f64>,
    #[serde(rename = "passi")]
    pub steps: u32,
    pub ram_max_gb: Option<f64>,
    #[serde(rename = "ram_tetto_gb")]
    pub ram_cap_gb: f64,
    /// Oltre a quella già occupata prima di partire.
    #[serde(rename = "vram_modello_mb")]
    pub model_vram_mb: Option<u32>,
    #[serde(rename = "vram_prima_mb")]
    pub vram_before_mb: Option<u32>,
    #[serde(rename = "vram_totale_mb")]
    pub total_vram_mb: Option<u32>,
    #[serde(rename = "gpu_carico")]
    pub gpu_load: Option<u32>,
    #[serde(rename = "cpu_carico")]
    pub cpu_load: Option<u32>,
    pub gpu_watt: Option<u32>,
    #[serde(rename = "energia_wh")]
    pub energy_wh: Option<f64>,
    pub gpu_temp_max: Option<u32>,
    pub gpu_hotspot_max: Option<u32>,
    #[serde(rename = "disco_gb")]
    pub disk_gb: f64,
    /// La memoria video non bastava per tenere tutto insieme.
    #[serde(rename = "a_pezzi")]
    pub segmented: bool,
}

/// Legge i sensori mentre il programma lavora.
pub struct Meter {
    started: Instant,
    last_one: Option<Instant>,
    pid: Pid,
    system: Option<System>,
    ram: u64,
    vram_before: Option<u32>,
    readings: Vec<Readings>,
}

impl Meter {
    /// `before`: i sensori letti prima di avviare il programma.
    pub fn start(pid: u32, before: &Readings) -> Meter {
        Meter { started: Instant::now(), last_one: None, pid: Pid::from_u32(pid), system: System::new().ok(), ram: 0, vram_before: before.used_vram_mb, readings: vec![] }
    }

    /// Da chiamare spesso: legge solo quando è ora.
    pub fn tick(&mut self, read: impl FnOnce() -> Readings) {
        if self.last_one.is_some_and(|t| t.elapsed() < INTERVAL) {
            return;
        }
        self.last_one = Some(Instant::now());
        if let Some(s) = &mut self.system {
            s.refresh_processes_specifics(ProcessesToUpdate::Some(&[self.pid]), true, ProcessRefreshKind::nothing().with_memory());
            self.ram = self.ram.max(s.process(self.pid).map_or(0, |p| p.memory()));
        }
        self.readings.push(read());
    }

    pub fn finish(self, steps: &[(u32, Instant)]) -> Measures {
        let seconds = self.started.elapsed().as_secs_f64();
        let times: Vec<(u32, f64)> = steps.iter().map(|(n, t)| (*n, t.saturating_duration_since(self.started).as_secs_f64())).collect();
        let p = phases(&times, seconds);
        let values = |f: fn(&Readings) -> Option<u32>| self.readings.iter().filter_map(f).collect::<Vec<u32>>();
        let highest = |f| values(f).into_iter().max();
        let average = |f| {
            let v = values(f);
            (!v.is_empty()).then(|| (f64::from(v.iter().sum::<u32>()) / v.len() as f64).round() as u32)
        };
        // La memoria del modello precedente può liberarsi con un attimo di ritardo: conta il valore più basso.
        let before = self.vram_before.into_iter().chain(values(|l| l.used_vram_mb)).min();
        let watt = average(|l| l.gpu_watt);
        Measures {
            seconds,
            prepare: p.prepare,
            per_step: p.per_step,
            finish: p.finish,
            ram_max_gb: (self.ram > 0).then_some(self.ram as f64 / 1_073_741_824.0),
            model_vram_mb: highest(|l| l.used_vram_mb).zip(before).map(|(h, b)| h - b),
            vram_before_mb: before,
            total_vram_mb: highest(|l| l.total_vram_mb),
            gpu_load: average(|l| l.gpu_load),
            cpu_load: average(|l| l.cpu_load),
            gpu_watt: watt,
            energy_wh: watt.map(|w| f64::from(w) * seconds / 3600.0),
            gpu_temp_max: highest(|l| l.gpu_temp),
            gpu_hotspot_max: highest(|l| l.gpu_hotspot),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_time_into_phases() {
        let p = |prepare, per_step, finish| Phases { prepare, per_step, finish };
        assert_eq!(phases(&[], 10.0), Phases::default());
        assert_eq!(phases(&[(1, 5.0)], 10.0), p(None, None, Some(5.0)));
        assert_eq!(phases(&[(1, 15.0)], 10.0), p(None, None, Some(0.0)));
        assert_eq!(phases(&[(2, 5.0), (2, 8.0)], 10.0), p(None, None, Some(2.0)));
        assert_eq!(phases(&[(3, 1.0), (5, 3.0)], 10.0), p(Some(0.0), Some(1.0), Some(7.0)));
        assert_eq!(phases(&[(1, 12.0), (2, 14.0), (4, 18.0)], 20.0), p(Some(10.0), Some(2.0), Some(2.0)));
    }

    #[test]
    fn counts_only_the_memory_added_by_the_model() {
        let l = |mb, watt, temp| Readings { used_vram_mb: Some(mb), gpu_watt: Some(watt), gpu_temp: Some(temp), ..Default::default() };
        let mut m = Meter::start(std::process::id(), &l(3000, 0, 0));
        for x in [l(2000, 100, 50), l(9000, 200, 70), l(8000, 300, 60)] {
            m.last_one = None;
            m.tick(|| x);
        }
        // Prima dell'intervallo non rilegge.
        m.tick(|| l(20000, 999, 99));
        let r = m.finish(&[]);
        assert_eq!((r.vram_before_mb, r.model_vram_mb, r.gpu_watt, r.gpu_temp_max), (Some(2000), Some(7000), Some(200), Some(70)));
        assert_eq!((r.cpu_load, r.gpu_load, r.per_step), (None, None, None));
        assert!(r.ram_max_gb.is_some_and(|gb| gb > 0.0));
    }
}
