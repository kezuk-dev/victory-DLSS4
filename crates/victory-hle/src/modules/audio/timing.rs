//! How the sound paths keep time, and the priority of the threads that
//! feed them.
//!
//! Told every ten seconds while sound plays (`VICTORY_AUDIO_STATS=0`: not
//! told):
//! - our XMA decoding thread: its passes, the longest wait between the end
//!   of one and the start of the next, the longest pass. A 256-byte block
//!   lasts 2.7 ms of mono at 48 kHz: a ring of 16 blocks runs dry some 40 ms
//!   after the last pass that filled it;
//! - the title's takes of XMA output (command 18, sent by its mixer each
//!   tick for each voice): how many found the ring less than full (the
//!   decoder had not caught up since the last take), how many took all it
//!   held (it ran dry: the voice's sound stops until the next pass), and
//!   the longest wait between two takes while voices played (the mixer's
//!   own lateness);
//! - Opus packets decoded (`apu`: on the title's thread that queues them, or
//!   on ours, the default, `VICTORY_APU_THREAD`): their time, the longest, the
//!   longest wait between two while streams were active, and how often the
//!   title asked for a result ours had not made yet.
//!
//! `VICTORY_AUDIO_PRIORITY`:
//! - unset or `1`: our XMA decoding thread runs at time-critical priority.
//!   It has little to do but must not wait: in heavy scenes every
//!   processor is busy (the title, list translation, streaming) and a
//!   thread at normal priority could wait for tens of milliseconds;
//! - `title`: as `1`, and the title's threads that send audio commands
//!   (its mixer, its Opus feeder) are raised to "highest" if they asked for
//!   less, once, at their first command;
//! - `0`: as before (the decoding thread at normal priority).

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_TIME_CRITICAL,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Boost {
    Off,
    Decoder,
    Title,
}

pub(crate) fn parse_boost(set: Option<&str>) -> Boost {
    match set.map(str::trim) {
        Some("0") | Some("off") => Boost::Off,
        Some("title") | Some("2") => Boost::Title,
        _ => Boost::Decoder,
    }
}

pub(crate) fn boost() -> Boost {
    static SET: OnceLock<Boost> = OnceLock::new();
    *SET.get_or_init(|| parse_boost(std::env::var("VICTORY_AUDIO_PRIORITY").ok().as_deref()))
}

fn told() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_AUDIO_STATS").is_none_or(|v| v != "0"))
}

fn now_us() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

fn priority() -> i32 {
    // SAFETY: the calling thread's pseudo handle.
    unsafe { GetThreadPriority(GetCurrentThread()) }
}

/// Called first thing on our XMA decoding thread.
pub(crate) fn decoder_started() {
    raise("XMA");
    DECODER_PRIORITY.store(i64::from(priority()), Relaxed);
}

/// Called first thing on our Opus decoding thread (`VICTORY_APU_THREAD`).
pub(crate) fn apu_thread_started() {
    raise("Opus");
}

fn raise(what: &str) {
    if boost() != Boost::Off {
        // SAFETY: the calling thread's pseudo handle.
        let ok = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) } != 0;
        tracing::info!(ok, "{what} decoding thread at time-critical priority (VICTORY_AUDIO_PRIORITY)");
    }
}

thread_local! {
    /// This thread's priority after its first audio command, if it sent one.
    static SEEN: Cell<Option<i32>> = const { Cell::new(None) };
}

/// The calling title thread's priority, raised at its first audio command
/// with `VICTORY_AUDIO_PRIORITY=title`.
fn title_thread() -> i32 {
    SEEN.with(|seen| {
        if let Some(p) = seen.get() {
            return p;
        }
        let asked = priority();
        if boost() == Boost::Title && asked < THREAD_PRIORITY_HIGHEST {
            // SAFETY: the calling thread's pseudo handle.
            let ok = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) } != 0;
            tracing::info!(asked, ok, "a title thread that sends audio commands raised to highest (VICTORY_AUDIO_PRIORITY=title)");
        }
        let p = priority();
        seen.set(Some(p));
        p
    })
}

const PASSES: usize = 0;
const PASS_GAP_MOST: usize = 1;
const PASS_GAPS_LONG: usize = 2;
const PASS_MOST: usize = 3;
const TAKES: usize = 4;
const TAKES_NOT_FULL: usize = 5;
const TAKES_DRY: usize = 6;
const TAKE_GAP_MOST: usize = 7;
const TAKE_GAPS_LONG: usize = 8;
const OPUS: usize = 9;
const OPUS_US: usize = 10;
const OPUS_MOST: usize = 11;
const OPUS_GAP_MOST: usize = 12;
const OPUS_GAPS_LONG: usize = 13;
const OPUS_PENDING: usize = 14;
const COUNTS: usize = 15;

static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];
/// When the last pass ended, the last take, the last Opus packet (µs).
static LAST_PASS: AtomicU64 = AtomicU64::new(0);
static LAST_TAKE: AtomicU64 = AtomicU64::new(0);
static LAST_OPUS: AtomicU64 = AtomicU64::new(0);
static LAST_TOLD: AtomicU64 = AtomicU64::new(0);
/// XMA voices enabled, Opus streams active.
pub(crate) static VOICES: AtomicI64 = AtomicI64::new(0);
pub(crate) static STREAMS: AtomicI64 = AtomicI64::new(0);
static DECODER_PRIORITY: AtomicI64 = AtomicI64::new(i64::MIN);
/// The lowest and highest priority of the title's threads that sent takes
/// and Opus packets.
static TAKE_PRIORITY: [AtomicI64; 2] = [AtomicI64::new(i64::MAX), AtomicI64::new(i64::MIN)];
static OPUS_PRIORITY: [AtomicI64; 2] = [AtomicI64::new(i64::MAX), AtomicI64::new(i64::MIN)];

/// A wait over this is counted apart (µs): passes, takes, Opus packets.
const PASS_LONG: u64 = 10_000;
const TAKE_LONG: u64 = 30_000;
const OPUS_LONG: u64 = 50_000;

fn note_gap(last: &AtomicU64, now: u64, active: bool, most: usize, long: usize, over: u64) {
    let before = last.swap(now, Relaxed);
    if active && before != 0 {
        let gap = now.saturating_sub(before);
        COUNT[most].fetch_max(gap, Relaxed);
        COUNT[long].fetch_add(u64::from(gap > over), Relaxed);
    }
}

/// A pass of our decoding thread began; returns its start for [`pass_ended`].
pub(crate) fn pass_began() -> u64 {
    let now = now_us();
    let before = LAST_PASS.load(Relaxed);
    if VOICES.load(Relaxed) > 0 && before != 0 {
        let gap = now.saturating_sub(before);
        COUNT[PASS_GAP_MOST].fetch_max(gap, Relaxed);
        COUNT[PASS_GAPS_LONG].fetch_add(u64::from(gap > PASS_LONG), Relaxed);
    }
    now
}

pub(crate) fn pass_ended(began: u64) {
    let now = now_us();
    LAST_PASS.store(now, Relaxed);
    if VOICES.load(Relaxed) > 0 {
        COUNT[PASSES].fetch_add(1, Relaxed);
        COUNT[PASS_MOST].fetch_max(now.saturating_sub(began), Relaxed);
    }
    tell(now);
}

/// The title took `blocks` of a ring of `size` that held `held`.
pub(crate) fn take(size: u32, held: u32, blocks: u32, ended: bool) {
    let p = i64::from(title_thread());
    TAKE_PRIORITY[0].fetch_min(p, Relaxed);
    TAKE_PRIORITY[1].fetch_max(p, Relaxed);
    let now = now_us();
    note_gap(&LAST_TAKE, now, VOICES.load(Relaxed) > 0, TAKE_GAP_MOST, TAKE_GAPS_LONG, TAKE_LONG);
    COUNT[TAKES].fetch_add(1, Relaxed);
    COUNT[TAKES_NOT_FULL].fetch_add(u64::from(held < size), Relaxed);
    COUNT[TAKES_DRY].fetch_add(u64::from(!ended && blocks > 0 && blocks >= held && held < size), Relaxed);
    tell(now);
}

/// Called before a title thread's audio command that is not a take, so
/// that `VICTORY_AUDIO_PRIORITY=title` raises it too.
pub(crate) fn command() {
    title_thread();
}

/// An Opus packet decoded in `us` on the title's thread.
pub(crate) fn opus(began: u64) {
    let p = i64::from(title_thread());
    OPUS_PRIORITY[0].fetch_min(p, Relaxed);
    OPUS_PRIORITY[1].fetch_max(p, Relaxed);
    let now = now_us();
    note_gap(&LAST_OPUS, began, STREAMS.load(Relaxed) > 0, OPUS_GAP_MOST, OPUS_GAPS_LONG, OPUS_LONG);
    COUNT[OPUS].fetch_add(1, Relaxed);
    let took = now.saturating_sub(began);
    COUNT[OPUS_US].fetch_add(took, Relaxed);
    COUNT[OPUS_MOST].fetch_max(took, Relaxed);
    tell(now);
}

/// For [`opus`]: now, in its clock.
pub(crate) fn opus_began() -> u64 {
    now_us()
}

/// The title asked for a result that our thread has not made yet.
pub(crate) fn opus_pending() {
    COUNT[OPUS_PENDING].fetch_add(1, Relaxed);
}

fn priorities(p: &[AtomicI64; 2]) -> String {
    match (p[0].load(Relaxed), p[1].load(Relaxed)) {
        (i64::MAX, _) => "none".into(),
        (a, b) if a == b => a.to_string(),
        (a, b) => format!("{a} to {b}"),
    }
}

fn tell(now: u64) {
    const EVERY: u64 = 10_000_000;
    let last = LAST_TOLD.load(Relaxed);
    if last == 0 {
        LAST_TOLD.store(now, Relaxed);
        return;
    }
    if now.saturating_sub(last) < EVERY || LAST_TOLD.compare_exchange(last, now, Relaxed, Relaxed).is_err() {
        return;
    }
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].swap(0, Relaxed));
    if !told() || c[PASSES] + c[TAKES] + c[OPUS] == 0 {
        return;
    }
    let ms = |us: u64| us as f64 / 1000.0;
    let seconds = now.saturating_sub(last) as f64 / 1e6;
    let decoder = match DECODER_PRIORITY.load(Relaxed) {
        i64::MIN => "not started".to_string(),
        p => p.to_string(),
    };
    tracing::info!(
        "sound in the last {seconds:.0} s: our XMA decoding {} passes, the longest wait between two {:.1} ms, {} over {} ms, \
         the longest pass {:.1} ms (priority {decoder}); the title's takes of XMA output {}, {} found the ring less than \
         full, {} took all it held (ran dry), the longest wait between two {:.1} ms, {} over {} ms (threads of priority {}); \
         {} Opus packets decoded in {:.1} ms, the longest {:.1} ms, the longest wait between two {:.1} ms, {} over {} ms \
         (threads of priority {}), {} asks for a result not made yet (VICTORY_AUDIO_PRIORITY={:?}, VICTORY_APU_THREAD)",
        c[PASSES],
        ms(c[PASS_GAP_MOST]),
        c[PASS_GAPS_LONG],
        PASS_LONG / 1000,
        ms(c[PASS_MOST]),
        c[TAKES],
        c[TAKES_NOT_FULL],
        c[TAKES_DRY],
        ms(c[TAKE_GAP_MOST]),
        c[TAKE_GAPS_LONG],
        TAKE_LONG / 1000,
        priorities(&TAKE_PRIORITY),
        c[OPUS],
        ms(c[OPUS_US]),
        ms(c[OPUS_MOST]),
        ms(c[OPUS_GAP_MOST]),
        c[OPUS_GAPS_LONG],
        OPUS_LONG / 1000,
        priorities(&OPUS_PRIORITY),
        c[OPUS_PENDING],
        boost(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_priority_switch_reads_as_documented() {
        assert_eq!(parse_boost(None), Boost::Decoder);
        assert_eq!(parse_boost(Some("1")), Boost::Decoder);
        assert_eq!(parse_boost(Some("0")), Boost::Off);
        assert_eq!(parse_boost(Some(" title ")), Boost::Title);
    }
}
