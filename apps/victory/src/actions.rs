//! What a multiplayer server asks of the game (`victory_gpu::net::set_actions`): move the player
//! (`/rejoindre`, an extension's `player.teleport`, the server console's `tp`), set the clock and the
//! weather for everyone (`time`, `weather`, `server.time`, `server.weather`). Made by the game's own
//! functions, on the game's own update, for the one build they were found in (taken from ReVictory-RDNA3,
//! `crates/victory-hle/src/title_cheats.rs` and `bench.rs`, same build):
//!
//! - `+0x2E5B80(phase, closure)` hands a closure to the calling thread's task queue `phase`. Its entry is
//!   detoured: while something waits, the first of the game's threads that calls it and has its task
//!   queues (the table at +0x1400 of its thread-local block) hands ours to queue 4, the one the game's own
//!   cheats go to; the closure then does what waits, between two steps of the game's update. When nothing
//!   waits the detour costs an atomic load.
//! - Teleport: `CEntity::SetMatrix` (vtable +0x170; a call of it at +0x33BD001 is compared) on the
//!   player's vehicle, else the ped, the position packed by sector; with no height given, the ground's
//!   (`+0xFDBA70(x, y)`) or the player's own.
//! - Clock: `+0x1AB9B20(hour, minute, 0)`.
//! - Weather: `+0x2371E60(index, lock)`, the index found by the name's hash (joaat) in the weather table
//!   (count at +0xAB45E80, entries of 0x38 bytes from [+0xAB45EB8]); locked, so that every player keeps
//!   the server's.
//!
//! Every function's first bytes are compared before anything is hooked; on another build or other code,
//! nothing is, and the console says the game cannot do it. `VICTORY_NET_ACTIONS=0` turns it all off.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use victory_gpu::net::{self, Pose, Tone};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::pose::{PLAYER_PED, PLAYER_VEHICLE, pointer, read, unpack};

const RUN_IN_PHASE: usize = 0x2E_5B80;
/// The task queue the game's cheats go to.
const PHASE: i32 = 4;
/// `[+0xAB56E40 + phase * 4]`: the queue a phase without one of its own uses.
const PHASE_FALLBACK: usize = 0xAB5_6E40;
/// Copies a closure's 4-byte capture; `ret`.
const COPY_U32: usize = 0x13B_41F0;
const NOTHING: usize = 0x4380;
const SET_CLOCK_EXACT: usize = 0x1AB_9B20;
const WEATHER_SET_IMMEDIATE: usize = 0x237_1E60;
const WEATHER_FIND_BY_HASH: usize = 0x1CD_5210;
const WEATHER_COUNT: usize = 0xAB4_5E80;
const WEATHER_TABLE: usize = 0xAB4_5EB8;
const WEATHER_STRIDE: usize = 0x38;
const GET_GROUND_Z: usize = 0x0FD_BA70;
/// A call of `CEntity::SetMatrix` through the vtable, compared to know the slot.
const SET_MATRIX_CALL: usize = 0x33B_D001;
const SET_MATRIX_SLOT: usize = 0x170;
/// How far past the image's start its code may lie (a function pointer read from a vtable is checked).
const IMAGE_SPAN: usize = 0x1000_0000;
/// The task queue function's first instructions, moved by the detour: `push r14 ; push rsi ; push rdi ;
/// push rbx`.
const RUN_IN_PHASE_ENTRY: [u8; 5] = [0x41, 0x56, 0x56, 0x57, 0x53];

/// Code of the game's, compared before anything is hooked: what, where, its first bytes (hex).
const CHECKS: [(&str, usize, &str); 8] = [
    ("task queue", RUN_IN_PHASE, "41565657534883ec484889d78b05"),
    ("closure copy", COPY_U32, "4885c974048b028901c3"),
    ("empty function", NOTHING, "c3"),
    (
        "set clock",
        SET_CLOCK_EXACT,
        "5657534883ec50c5fc100591320a094589c14189d089ca488d742430488d0d8d320a09488d3d76320a09c5fc1106c744242000000000c5f877e8c21b4003c605",
    ),
    (
        "set weather",
        WEATHER_SET_IMMEDIATE,
        "56574883ec28390d14407d08764f89d689cfe8c9eaffff89f289f9c70543437d080000000083e202d1eae851e8a1ffc5f057c9b9ffffffff41b001893def427d08893ded427d08893d1f437d08e8feefffff4080e601408835ef427d084883c4285f5ec3",
    ),
    (
        "weather table",
        WEATHER_FIND_BY_HASH,
        "8b05be0ce7084885c0741d488b15b60ce7084531c042390cc27505428b4cc20449ffc04c39c075ed8b15420ce708b8ffffffff4885d2741b4c8b0d690ce7084531c0413909740d49ffc04983c1384c39c275efc34489c0c3",
    ),
    (
        "ground height",
        GET_GROUND_Z,
        "41565657534881ec080e0000c578298424f00d0000c5f829bc24e00d0000c5f829b424d00d0000c4637921c110c4e339",
    ),
    ("entity set matrix", SET_MATRIX_CALL, "488b03488d56104889d941b00141b101c644242001ff9070010000"),
];

/// Weather names of the game's family, to say which this build has when a name is not found.
const KNOWN_WEATHERS: [&str; 22] = [
    "EXTRASUNNY", "CLEAR", "CLOUDS", "SMOG", "FOGGY", "OVERCAST", "RAIN", "THUNDER", "CLEARING", "NEUTRAL", "SNOW", "BLIZZARD",
    "SNOWLIGHT", "SUNNY", "HIGHPRESSURE", "MISTY", "DRIZZLE", "SHOWER", "HURRICANE", "TROPICALSTORM", "SQUALL", "GALE",
];

#[derive(Debug)]
enum Action {
    Teleport(Pose),
    Clock(u32, u32),
    Weather(String),
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
/// Something waits for the game's update.
static WAITING: AtomicBool = AtomicBool::new(false);
static QUEUE: Mutex<VecDeque<Action>> = Mutex::new(VecDeque::new());

/// The image's bytes at `at`, `n` of them, if readable.
fn bytes(at: usize, n: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; n];
    let mut done = 0usize;
    // SAFETY: the kernel copies at most `n` bytes into `out`, and fails cleanly if they cannot be read.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), n, &mut done) };
    (ok != 0 && done == n).then_some(out)
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2).filter_map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()).collect()
}

/// The game's case-insensitive name hash (Jenkins one-at-a-time).
fn joaat(s: &str) -> u32 {
    let mut h = 0u32;
    for b in s.bytes() {
        h = h.wrapping_add(u32::from(b.to_ascii_lowercase()));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// Packs a world position into the sector form of an entity's matrix (column 3).
fn pack(x: f32, y: f32, z: f32) -> [f32; 4] {
    let sx = (x / 32.0).trunc().clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
    let sy = (y / 32.0).trunc().clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
    let bits = u32::from(sx as u16) | (u32::from(sy as u16) << 16);
    [x - f32::from(sx) * 32.0, y - f32::from(sy) * 32.0, z, f32::from_bits(bits)]
}

/// An entity's matrix as `SetMatrix` takes it: right, forward, up, the packed position.
#[repr(C, align(16))]
struct Mat34([[f32; 4]; 4]);

impl Mat34 {
    /// Facing `heading` (degrees, 0 north, counter-clockwise) at the place, the fourth floats of the
    /// first three columns (the engine's own) kept.
    fn placed(mut self, x: f32, y: f32, z: f32, heading: f32) -> Mat34 {
        let (s, c) = heading.to_radians().sin_cos();
        self.0[0] = [c, s, 0.0, self.0[0][3]];
        self.0[1] = [-s, c, 0.0, self.0[1][3]];
        self.0[2] = [0.0, 0.0, 1.0, self.0[2][3]];
        self.0[3] = pack(x, y, z);
        self
    }
}

fn ask(action: Action) -> Result<(), String> {
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if queue.len() >= 16 {
        queue.pop_front();
    }
    queue.push_back(action);
    WAITING.store(true, Ordering::Release);
    Ok(())
}

fn teleport(pose: Pose) -> Result<(), String> {
    ask(Action::Teleport(pose))
}

fn clock(hour: u32, minute: u32) -> Result<(), String> {
    ask(Action::Clock(hour % 24, minute % 60))
}

fn weather(name: &str) -> Result<(), String> {
    ask(Action::Weather(name.to_owned()))
}

/// Whether this thread of the game's has its task queues (the one for [`PHASE`], or the one it falls
/// back to): one that does not would run a closure at once, wherever it is.
fn thread_has_queues(base: usize) -> bool {
    let tls: usize;
    // SAFETY: reads the thread's TLS array pointer (gs:[0x58] on x64 Windows).
    unsafe { std::arch::asm!("mov {}, qword ptr gs:[0x58]", out(reg) tls, options(nostack, readonly, preserves_flags)) };
    let index = victory_loader::image_tls_index() as usize;
    let word = |at: usize| read::<8>(at).map(usize::from_le_bytes);
    let ready = || -> Option<bool> {
        let block = pointer(tls + index * 8)?;
        let initialised = read::<1>(block + 8)?[0] != 0;
        let queues = pointer(block + 0x1400)?;
        let mut queue = word(queues + PHASE as usize * 8)?;
        if queue == 0 {
            let other = read::<4>(base + PHASE_FALLBACK + PHASE as usize * 4).map(i32::from_le_bytes)?;
            if (0..32).contains(&other) {
                queue = word(queues + other as usize * 8)?;
            }
        }
        Some(initialised && queue != 0)
    };
    tls != 0 && ready().unwrap_or(false)
}

/// A closure as the game's task queue takes it.
#[repr(C)]
struct Closure {
    data: *const u8,
    invoke: usize,
    manage: usize,
    finish: usize,
}

type RunInPhase = extern "system" fn(u64, u64, u64, u64) -> u64;

fn original() -> RunInPhase {
    // SAFETY: set by the detour before the first call can reach the hook; the function as it was.
    unsafe { std::mem::transmute::<usize, RunInPhase>(ORIGINAL.load(Ordering::Acquire)) }
}

/// The game's task queue function, ours first (same arguments, its result passed back).
extern "system" fn queue_hook(phase: u64, closure: u64, r8: u64, r9: u64) -> u64 {
    if WAITING.load(Ordering::Relaxed) {
        call_in();
    }
    original()(phase, closure, r8, r9)
}

fn call_in() {
    thread_local! {
        static INSIDE: Cell<bool> = const { Cell::new(false) };
    }
    if INSIDE.with(|i| i.replace(true)) {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        let base = BASE.load(Ordering::Relaxed);
        if thread_has_queues(base) && WAITING.swap(false, Ordering::AcqRel) {
            let ticket = 0u32;
            let closure = Closure {
                data: (&raw const ticket).cast(),
                invoke: run as *const () as usize,
                manage: base + COPY_U32,
                finish: base + NOTHING,
            };
            // The queue copies the 4-byte capture before it returns.
            original()(PHASE as u64, &raw const closure as u64, 0, 0);
        }
    });
    INSIDE.with(|i| i.set(false));
}

/// On the game's update: what waits.
extern "system" fn run(_ticket: *const u32) {
    let _ = std::panic::catch_unwind(|| {
        let base = BASE.load(Ordering::Relaxed);
        let todo: Vec<Action> = QUEUE.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
        for action in todo {
            let what = format!("{action:?}");
            match apply(base, action) {
                Ok(done) => tracing::info!(%what, %done, "multiplayer: made by the game"),
                Err(why) => {
                    tracing::warn!(%what, %why, "multiplayer: not made");
                    net::say(format!("Le jeu n'a pas pu le faire : {why}"), Tone::Bad);
                }
            }
        }
    });
}

fn apply(base: usize, action: Action) -> Result<String, String> {
    match action {
        Action::Clock(hour, minute) => {
            type SetClock = unsafe extern "system" fn(u32, u32, u32);
            // SAFETY: compared at install; on the game's update.
            unsafe { std::mem::transmute::<usize, SetClock>(base + SET_CLOCK_EXACT)(hour, minute, 0) };
            Ok(format!("clock {hour:02}:{minute:02}"))
        }
        Action::Weather(name) => {
            let index = weather_index(base, &name)?;
            type SetWeather = unsafe extern "system" fn(u32, u32);
            // SAFETY: compared at install; the index is in the table; bit 0: locked.
            unsafe { std::mem::transmute::<usize, SetWeather>(base + WEATHER_SET_IMMEDIATE)(index, 1) };
            Ok(format!("weather {name} (#{index})"))
        }
        Action::Teleport(p) => place(base, p),
    }
}

fn weather_index(base: usize, name: &str) -> Result<u32, String> {
    let count = read::<4>(base + WEATHER_COUNT).map(u32::from_le_bytes).unwrap_or(0).min(128);
    let table = pointer(base + WEATHER_TABLE).ok_or("pas encore de table des météos")?;
    let hash_at = |i: u32| read::<4>(table + i as usize * WEATHER_STRIDE).map(u32::from_le_bytes);
    if let Ok(i) = name.parse::<u32>() {
        return if i < count { Ok(i) } else { Err(format!("météo n°{i} : le jeu en a {count}")) };
    }
    let want = joaat(name);
    if let Some(i) = (0..count).find(|&i| hash_at(i) == Some(want)) {
        return Ok(i);
    }
    let here: Vec<String> = (0..count).filter_map(hash_at).filter_map(|h| KNOWN_WEATHERS.iter().find(|n| joaat(n) == h)).map(|n| n.to_lowercase()).collect();
    Err(format!("météo « {name} » inconnue de ce jeu (connues : {} ; ou un numéro de 0 à {})", here.join(", "), count.saturating_sub(1)))
}

fn place(base: usize, p: Pose) -> Result<String, String> {
    let ped = pointer(base + PLAYER_PED).ok_or("pas encore de personnage")?;
    let vehicle = pointer(base + PLAYER_VEHICLE);
    let entity = vehicle.unwrap_or(ped);
    let raw = read::<64>(entity + 0x40).ok_or("position illisible")?;
    let f = |i: usize| f32::from_le_bytes([raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]]);
    let now = Mat34([[f(0), f(1), f(2), f(3)], [f(4), f(5), f(6), f(7)], [f(8), f(9), f(10), f(11)], [f(12), f(13), f(14), f(15)]]);
    let (_, _, here_z) = unpack(now.0[3]);
    let set_matrix = pointer(entity).and_then(|vtable| pointer(vtable + SET_MATRIX_SLOT)).ok_or("fonction de placement illisible")?;
    if !(base..base + IMAGE_SPAN).contains(&set_matrix) {
        return Err("fonction de placement hors du jeu".to_owned());
    }
    // No height given (a place of the web page's map): the ground's, else the player's own.
    let z = if p.z != 0.0 {
        p.z
    } else {
        type GroundZ = unsafe extern "system" fn(f32, f32) -> f32;
        // SAFETY: compared at install; on the game's update.
        let ground = unsafe { std::mem::transmute::<usize, GroundZ>(base + GET_GROUND_Z)(p.x, p.y) };
        if ground.is_finite() && ground != 0.0 && (-200.0..3000.0).contains(&ground) { ground + 1.0 } else { here_z + 1.0 }
    };
    let to = now.placed(p.x, p.y, z, p.heading);
    type SetMatrix = unsafe extern "system" fn(usize, *const Mat34, u8, u8, u8);
    // SAFETY: the live player ped or vehicle on the game's update; its vtable's slot, as the game calls
    // it at `SET_MATRIX_CALL` (compared at install); a 16-byte aligned matrix.
    unsafe { std::mem::transmute::<usize, SetMatrix>(set_matrix)(entity, &to, 1, 1, 1) };
    Ok(format!("{} to ({:.1}, {:.1}, {z:.1})", if vehicle.is_some() { "vehicle" } else { "ped" }, p.x, p.y))
}

/// For the build these places are known in, when its code is as expected (and `VICTORY_NET_ACTIONS` is
/// not `0`): the task queue's detour, and the actions given to the multiplayer client. Before the title
/// runs.
pub fn install(hash: &str, base: usize) {
    if hash != crate::pose::BUILD || std::env::var_os("VICTORY_NET_ACTIONS").is_some_and(|v| v == "0") {
        return;
    }
    for (what, at, code) in CHECKS {
        let want = hex(code);
        if bytes(base + at, want.len()).as_deref() != Some(want.as_slice()) {
            tracing::warn!(what, at = %format_args!("{at:#x}"), "multiplayer: the title's code is not as expected; the server cannot move the player nor set the time or weather");
            return;
        }
    }
    BASE.store(base, Ordering::Release);
    // SAFETY: the function's entry, compared above (whole instructions, no branch to them); the hook has
    // its signature (four registers in, rax out) and lives as long as the process; the title runs nothing yet.
    let hooked = unsafe { victory_loader::detour::detour(base + RUN_IN_PHASE, &RUN_IN_PHASE_ENTRY, &[], queue_hook as *const () as usize, &ORIGINAL) };
    match hooked {
        Ok(()) => {
            net::set_actions(net::Actions { teleport: Some(teleport), clock: Some(clock), weather: Some(weather) });
            tracing::info!("multiplayer: the server can move the player and set the time and weather (on the game's task queue 4)");
        }
        Err(e) => tracing::warn!(error = %e, "multiplayer: the task queue cannot be hooked; no teleport, time nor weather from the server"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_hash_as_the_game_does() {
        // Known RAGE hashes.
        assert_eq!(joaat("EXTRASUNNY"), joaat("extrasunny"));
        assert_eq!(joaat("adder"), 0xB779_A091);
    }

    #[test]
    fn places_pack_back_and_turn_the_right_way() {
        for (x, y) in [(101.5, -33.0), (-1300.25, 400.0), (0.5, 0.5), (-0.5, -31.9)] {
            let (ux, uy, uz) = unpack(pack(x, y, 12.0));
            assert!((ux - x).abs() < 1e-3 && (uy - y).abs() < 1e-3 && uz == 12.0, "{x} {y} -> {ux} {uy}");
        }
        let m = Mat34([[0.0, 0.0, 0.0, 7.0], [0.0; 4], [0.0; 4], [0.0; 4]]).placed(10.0, 20.0, 3.0, 90.0);
        // Facing west (90°): forward (-1, 0), right (0, 1)… then north; the engine's fourth float kept.
        assert!((m.0[1][0] + 1.0).abs() < 1e-6 && m.0[1][1].abs() < 1e-6);
        assert!(m.0[0][0].abs() < 1e-6 && (m.0[0][1] - 1.0).abs() < 1e-6 && m.0[0][3] == 7.0);
        assert!(CHECKS.iter().all(|(_, _, h)| h.len() % 2 == 0 && hex(h).len() * 2 == h.len()));
        assert!(hex(CHECKS[0].2).starts_with(&RUN_IN_PHASE_ENTRY));
    }

    #[test]
    fn what_is_asked_waits_for_the_game() {
        WAITING.store(false, Ordering::Relaxed);
        clock(25, 61).unwrap();
        assert!(WAITING.load(Ordering::Relaxed));
        let queued: Vec<String> = QUEUE.lock().unwrap().drain(..).map(|a| format!("{a:?}")).collect();
        assert_eq!(queued, ["Clock(1, 1)"]);
    }
}
