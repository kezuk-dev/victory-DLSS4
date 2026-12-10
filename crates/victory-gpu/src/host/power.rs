//! What the card draws from the wall, and why it does not draw more: read
//! through the driver's management library (`nvml.dll` in System32, NVIDIA
//! cards only) on a thread of its own every half second, for the F3 panel and
//! the frame-rate line (`VICTORY_POWER=0`: not read).
//!
//! Why: the card's own counters said "busy" 92-100% of the frame while it
//! drew 55-69 W of its 160 (nvidia-smi, runs V1 and X1 of 2026-12-08/09):
//! busy by the clock, idle in its cores. Whether it waits on the bus, on
//! barriers of ours, or is held by a clock limit is what the reasons it gives
//! for its clocks, its load and the bus's traffic say.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// The latest reading ([`Reading`]), each field an atomic: written by the
/// reading thread, read by anyone.
static LAST: [AtomicU64; FIELDS] = [const { AtomicU64::new(0) }; FIELDS];
/// Since the last frame-rate line: readings, and their fields summed.
static SUMS: [AtomicU64; FIELDS + 1] = [const { AtomicU64::new(0) }; FIELDS + 1];
/// The throttle reasons seen since the last frame-rate line, or-ed.
static REASONS_SEEN: AtomicU64 = AtomicU64::new(0);

const FIELDS: usize = 11;
const MILLIWATTS: usize = 0;
const LIMIT_MILLIWATTS: usize = 1;
const LOAD: usize = 2;
const MEMORY_LOAD: usize = 3;
const GRAPHICS_MHZ: usize = 4;
const MEMORY_MHZ: usize = 5;
const REASONS: usize = 6;
const PCIE_RX_KBS: usize = 7;
const PCIE_TX_KBS: usize = 8;
const PSTATE: usize = 9;
const CELSIUS: usize = 10;

/// One reading of the card.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Reading {
    /// Watts drawn (averaged over the half second where the driver counts
    /// energy, else as it said at the time).
    pub watts: f64,
    /// The limit the driver holds it to.
    pub limit: f64,
    /// Percent of the time a kernel ran, and the memory controller was busy.
    pub load: u32,
    pub memory_load: u32,
    pub graphics_mhz: u32,
    pub memory_mhz: u32,
    /// `nvmlClocksThrottleReasons` bits.
    pub reasons: u64,
    /// The bus's traffic, megabytes a second, to the card and from it.
    pub pcie_rx: f64,
    pub pcie_tx: f64,
    pub pstate: u32,
    pub celsius: u32,
}

impl Reading {
    /// Percent of its limit.
    pub(crate) fn share(&self) -> f64 {
        if self.limit > 0.0 { 100.0 * self.watts / self.limit } else { 0.0 }
    }
}

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_POWER").is_none_or(|v| v != "0"))
}

/// The latest reading, if the card can be read.
pub(crate) fn latest() -> Option<Reading> {
    start();
    let get = |i: usize| LAST[i].load(Relaxed);
    if get(LIMIT_MILLIWATTS) == 0 {
        return None;
    }
    Some(Reading {
        watts: get(MILLIWATTS) as f64 / 1e3,
        limit: get(LIMIT_MILLIWATTS) as f64 / 1e3,
        load: get(LOAD) as u32,
        memory_load: get(MEMORY_LOAD) as u32,
        graphics_mhz: get(GRAPHICS_MHZ) as u32,
        memory_mhz: get(MEMORY_MHZ) as u32,
        reasons: get(REASONS),
        pcie_rx: get(PCIE_RX_KBS) as f64 / 1e3,
        pcie_tx: get(PCIE_TX_KBS) as f64 / 1e3,
        pstate: get(PSTATE) as u32,
        celsius: get(CELSIUS) as u32,
    })
}

/// The reasons the driver gives for holding the clocks, in words.
pub(crate) fn reasons_text(bits: u64) -> String {
    const NAMES: [(u64, &str); 9] = [
        (0x1, "idle"),
        (0x2, "application clocks"),
        (0x4, "power limit"),
        (0x8, "hardware slowdown"),
        (0x10, "sync boost"),
        (0x20, "thermal (software)"),
        (0x40, "thermal (hardware)"),
        (0x80, "power brake"),
        (0x100, "display clock"),
    ];
    let words: Vec<&str> = NAMES.iter().filter(|(bit, _)| bits & bit != 0).map(|(_, name)| *name).collect();
    if words.is_empty() { "none (at its boost clock)".to_owned() } else { words.join(", ") }
}

/// The main reason, in capitals for the panel's plain box (no other glyphs).
pub(crate) fn reasons_short(bits: u64) -> &'static str {
    // The one that holds hardest first.
    const ORDER: [(u64, &str); 9] = [
        (0x80, "POWER BRAKE"),
        (0x40, "HOT HW"),
        (0x8, "HW SLOWDOWN"),
        (0x20, "HOT"),
        (0x4, "POWER LIMIT"),
        (0x2, "APP CLOCKS"),
        (0x100, "DISPLAY CLOCK"),
        (0x10, "SYNC BOOST"),
        (0x1, "IDLE"),
    ];
    ORDER.iter().find(|(bit, _)| bits & bit != 0).map_or("FULL CLOCK", |(_, name)| name)
}

/// The reasons in French, for the panel's card.
pub(crate) fn reasons_fr(bits: u64) -> String {
    const NAMES: [(u64, &str); 9] = [
        (0x1, "inactivité"),
        (0x2, "fréquences imposées"),
        (0x4, "limite de puissance"),
        (0x8, "ralentissement matériel"),
        (0x10, "boost synchronisé"),
        (0x20, "température"),
        (0x40, "température (matériel)"),
        (0x80, "frein d'alimentation"),
        (0x100, "fréquence d'affichage"),
    ];
    let words: Vec<&str> = NAMES.iter().filter(|(bit, _)| bits & bit != 0).map(|(_, name)| *name).collect();
    if words.is_empty() { "rien (fréquence maximale)".to_owned() } else { words.join(", ") }
}

/// Starts the reading thread once.
fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        if !on() {
            return;
        }
        let made = std::thread::Builder::new().name("victory-power".into()).spawn(|| {
            let Some(nvml) = Nvml::load() else {
                tracing::info!("the card's power is not read: no NVIDIA management library (nvml.dll) or no NVIDIA card");
                return;
            };
            nvml.run();
        });
        if let Err(e) = made {
            tracing::warn!(error = %e, "no thread to read the card's power");
        }
    });
}

/// For the frame-rate line: the readings since the last one, averaged.
pub(crate) fn line() {
    start();
    let n = SUMS[FIELDS].swap(0, Relaxed);
    let sums: Vec<u64> = (0..FIELDS).map(|i| SUMS[i].swap(0, Relaxed)).collect();
    let seen = REASONS_SEEN.swap(0, Relaxed);
    if n == 0 {
        return;
    }
    let avg = |i: usize| sums[i] as f64 / n as f64;
    let (watts, limit) = (avg(MILLIWATTS) / 1e3, avg(LIMIT_MILLIWATTS) / 1e3);
    tracing::info!(
        "the card's power: {watts:.0} W of {limit:.0} W ({:.0}% of its limit), load {:.0}%, memory controller {:.0}%, \
         graphics {:.0} MHz, memory {:.0} MHz, bus {:.0} MB/s to the card and {:.0} MB/s back, P{:.0}, {:.0} C; \
         clocks held by: {} ({n} readings)",
        if limit > 0.0 { 100.0 * watts / limit } else { 0.0 },
        avg(LOAD),
        avg(MEMORY_LOAD),
        avg(GRAPHICS_MHZ),
        avg(MEMORY_MHZ),
        avg(PCIE_RX_KBS) / 1e3,
        avg(PCIE_TX_KBS) / 1e3,
        avg(PSTATE),
        avg(CELSIUS),
        reasons_text(seen),
    );
}

type Device = *mut std::ffi::c_void;
type Ret = i32;

#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: u32,
    memory: u32,
}

/// The library's functions this reads with.
struct Nvml {
    device: Device,
    power: unsafe extern "C" fn(Device, *mut u32) -> Ret,
    energy: Option<unsafe extern "C" fn(Device, *mut u64) -> Ret>,
    limit: unsafe extern "C" fn(Device, *mut u32) -> Ret,
    utilization: unsafe extern "C" fn(Device, *mut Utilization) -> Ret,
    clock: unsafe extern "C" fn(Device, u32, *mut u32) -> Ret,
    reasons: Option<unsafe extern "C" fn(Device, *mut u64) -> Ret>,
    pcie: Option<unsafe extern "C" fn(Device, u32, *mut u32) -> Ret>,
    pstate: Option<unsafe extern "C" fn(Device, *mut u32) -> Ret>,
    temperature: Option<unsafe extern "C" fn(Device, u32, *mut u32) -> Ret>,
}

// SAFETY: the library's handles may be used from any thread; only the
// reading thread uses these.
unsafe impl Send for Nvml {}

impl Nvml {
    fn load() -> Option<Nvml> {
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
        let dll: Vec<u16> = "nvml.dll".encode_utf16().chain([0]).collect();
        // SAFETY: a NUL-terminated name; System32 only (the driver puts it there).
        let module = unsafe { LoadLibraryExW(dll.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return None;
        }
        // SAFETY: a loaded module and NUL-terminated names; the types are the
        // library's (nvml.h).
        unsafe {
            let find = |name: &std::ffi::CStr| GetProcAddress(module, name.as_ptr().cast());
            let init: unsafe extern "C" fn() -> Ret = std::mem::transmute(find(c"nvmlInit_v2")?);
            let by_index: unsafe extern "C" fn(u32, *mut Device) -> Ret =
                std::mem::transmute(find(c"nvmlDeviceGetHandleByIndex_v2")?);
            if init() != 0 {
                return None;
            }
            let mut device: Device = std::ptr::null_mut();
            if by_index(0, &mut device) != 0 || device.is_null() {
                return None;
            }
            let power: unsafe extern "C" fn(Device, *mut u32) -> Ret =
                std::mem::transmute(find(c"nvmlDeviceGetPowerUsage")?);
            let limit: unsafe extern "C" fn(Device, *mut u32) -> Ret =
                std::mem::transmute(find(c"nvmlDeviceGetEnforcedPowerLimit")?);
            let utilization: unsafe extern "C" fn(Device, *mut Utilization) -> Ret =
                std::mem::transmute(find(c"nvmlDeviceGetUtilizationRates")?);
            let clock: unsafe extern "C" fn(Device, u32, *mut u32) -> Ret =
                std::mem::transmute(find(c"nvmlDeviceGetClockInfo")?);
            Some(Nvml {
                device,
                power,
                energy: find(c"nvmlDeviceGetTotalEnergyConsumption").map(|f| std::mem::transmute(f)),
                limit,
                utilization,
                clock,
                reasons: find(c"nvmlDeviceGetCurrentClocksEventReasons")
                    .or_else(|| find(c"nvmlDeviceGetCurrentClocksThrottleReasons"))
                    .map(|f| std::mem::transmute(f)),
                pcie: find(c"nvmlDeviceGetPcieThroughput").map(|f| std::mem::transmute(f)),
                pstate: find(c"nvmlDeviceGetPerformanceState").map(|f| std::mem::transmute(f)),
                temperature: find(c"nvmlDeviceGetTemperature").map(|f| std::mem::transmute(f)),
            })
        }
    }

    /// Reads every half second for as long as the process runs.
    fn run(self) {
        const EVERY: Duration = Duration::from_millis(500);
        let mut energy_was: Option<(u64, Instant)> = None;
        let mut said = false;
        loop {
            let began = Instant::now();
            let mut r = [0u64; FIELDS];
            // SAFETY: the library's functions on its device, with room for
            // each answer.
            unsafe {
                let mut v = 0u32;
                if (self.limit)(self.device, &mut v) == 0 {
                    r[LIMIT_MILLIWATTS] = u64::from(v);
                }
                // Energy over the half second where the driver counts it: an
                // average, not the moment's draw.
                let mut joules_milli = 0u64;
                let averaged = self.energy.is_some_and(|f| f(self.device, &mut joules_milli) == 0).then_some(joules_milli);
                let now = Instant::now();
                r[MILLIWATTS] = match (averaged, energy_was) {
                    (Some(e), Some((was, at))) if e >= was && now > at => {
                        ((e - was) as f64 / (now - at).as_secs_f64()).round() as u64
                    }
                    _ => {
                        let mut mw = 0u32;
                        if (self.power)(self.device, &mut mw) == 0 { u64::from(mw) } else { 0 }
                    }
                };
                energy_was = averaged.map(|e| (e, now));
                let mut u = Utilization::default();
                if (self.utilization)(self.device, &mut u) == 0 {
                    (r[LOAD], r[MEMORY_LOAD]) = (u64::from(u.gpu), u64::from(u.memory));
                }
                if (self.clock)(self.device, 0, &mut v) == 0 {
                    r[GRAPHICS_MHZ] = u64::from(v);
                }
                if (self.clock)(self.device, 2, &mut v) == 0 {
                    r[MEMORY_MHZ] = u64::from(v);
                }
                let mut bits = 0u64;
                if self.reasons.is_some_and(|f| f(self.device, &mut bits) == 0) {
                    r[REASONS] = bits;
                }
                // (Each of these two counts the bus over some 20 ms.)
                if let Some(f) = self.pcie {
                    if f(self.device, 1, &mut v) == 0 {
                        r[PCIE_RX_KBS] = u64::from(v);
                    }
                    if f(self.device, 0, &mut v) == 0 {
                        r[PCIE_TX_KBS] = u64::from(v);
                    }
                }
                if self.pstate.is_some_and(|f| f(self.device, &mut v) == 0) {
                    r[PSTATE] = u64::from(v);
                }
                if self.temperature.is_some_and(|f| f(self.device, 0, &mut v) == 0) {
                    r[CELSIUS] = u64::from(v);
                }
            }
            for (i, value) in r.iter().enumerate() {
                LAST[i].store(*value, Relaxed);
                if i != REASONS {
                    SUMS[i].fetch_add(*value, Relaxed);
                }
            }
            REASONS_SEEN.fetch_or(r[REASONS], Relaxed);
            SUMS[FIELDS].fetch_add(1, Relaxed);
            if !said {
                said = true;
                tracing::info!(
                    limit_w = r[LIMIT_MILLIWATTS] as f64 / 1e3,
                    took_us = began.elapsed().as_micros() as u64,
                    energy = self.energy.is_some(),
                    "the card's power is read every half second (VICTORY_POWER=0: not)"
                );
            }
            std::thread::sleep(EVERY.saturating_sub(began.elapsed()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_told_in_words() {
        assert_eq!(reasons_text(0), "none (at its boost clock)");
        assert_eq!(reasons_text(0x4 | 0x1), "idle, power limit");
    }

    #[test]
    fn a_share_of_nothing_is_nothing() {
        assert_eq!(Reading::default().share(), 0.0);
        let r = Reading { watts: 80.0, limit: 160.0, ..Default::default() };
        assert_eq!(r.share(), 50.0);
    }
}
