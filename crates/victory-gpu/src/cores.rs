//! Which processors our own threads run on, where a processor has two kinds
//! of cores. `cpu_sets` and `keep_on_fast_cores` are fxceless/victory-fork's
//! (`framelog.rs`, commit 0b0074e0, GPL-3.0-or-later, as this).

/// The system's processor sets of group 0: each one's id and its efficiency
/// class (higher is faster).
fn cpu_sets() -> Vec<(u32, u8)> {
    use windows_sys::Win32::System::SystemInformation::{GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut bytes = 0u32;
    // SAFETY: a size query, then the call into a buffer of that size.
    unsafe { GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut bytes, GetCurrentProcess(), 0) };
    let mut buffer = vec![0u64; (bytes as usize).div_ceil(8).max(1)];
    // SAFETY: as above; the buffer holds `bytes` bytes, aligned for the records.
    let ok = unsafe { GetSystemCpuSetInformation(buffer.as_mut_ptr().cast(), bytes, &mut bytes, GetCurrentProcess(), 0) };
    let mut sets = Vec::new();
    let mut at = 0usize;
    while ok != 0 && at + size_of::<SYSTEM_CPU_SET_INFORMATION>() <= bytes as usize {
        // SAFETY: a record inside the buffer; each says its own size.
        let info = unsafe { &*(buffer.as_ptr().cast::<u8>().add(at).cast::<SYSTEM_CPU_SET_INFORMATION>()) };
        if info.Size == 0 {
            break;
        }
        // SAFETY: the record's type is CpuSet (the only one there is).
        let set = unsafe { &info.Anonymous.CpuSet };
        if set.Group == 0 {
            sets.push((set.Id, set.EfficiencyClass));
        }
        at += info.Size as usize;
    }
    sets
}

/// The sets of the fastest class, if there are slower ones too.
fn fast_of(sets: &[(u32, u8)]) -> Vec<u32> {
    let best = sets.iter().map(|c| c.1).max().unwrap_or(0);
    let fast: Vec<u32> = sets.iter().filter(|c| c.1 == best).map(|c| c.0).collect();
    if fast.len() == sets.len() { Vec::new() } else { fast }
}

/// `VICTORY_FAST_CORES`: 0: no thread asks; 1: the threads a frame waits for
/// one by one; 2 (the default): the threads they share their work with too;
/// 3: those that work beside the rest as well (lists translated, descriptors
/// made): more threads by then than the fast cores run at a time, while the
/// slow ones stood idle.
fn stage() -> u32 {
    static STAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *STAGE.get_or_init(|| std::env::var("VICTORY_FAST_CORES").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(2))
}

/// Asks the system to run the calling thread, which a frame waits for, on
/// the fast cores only, where the processor has two kinds. That fork's submit
/// thread was found on a slow one in 1,529 looks of 24,021. (A selection of
/// processors is a preference the scheduler keeps unless nothing of it is
/// free.) The title's threads are not asked for.
pub(crate) fn keep_on_fast_cores(what: &str) {
    ask(what, 1);
}

/// `VICTORY_OWN_CORE=<n>` (0, the default: none): the last `n` physical
/// cores (both logical processors of each) are kept for threads a frame
/// waits for, one core each, in the order of `slot`: 0 the submitting
/// thread, 1 the relay (the landing of what shaders wrote, which the title
/// waits for at its fences). Every other thread of the process, the title's
/// and the driver's too, runs on the other cores (the process' default
/// sets).
///
/// Why: in the heaviest cutscene shots 10.4 of the 16 logical processors of
/// an 8-core Ryzen were busy (profile P1, 2026-12-01), the title's threads,
/// the list translators and the streaming workers beside the submitting
/// thread, which shared its core with whatever ran on the other half of it
/// and waited to be run at all (the timeline's "woken, not running yet",
/// 8 ms of a 107 ms frame's chain). A core of its own runs it at the full
/// speed of one, at once when woken. The others lose that core.
pub(crate) fn own_core(what: &str, slot: usize) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadSelectedCpuSets};
    let Some(ids) = kept_cores().get(slot) else {
        return;
    };
    // SAFETY: this thread and ids of the system's sets.
    let ok = unsafe { SetThreadSelectedCpuSets(GetCurrentThread(), ids.as_ptr(), ids.len() as u32) } != 0;
    tracing::info!(what, ok, ids = ?ids, "the thread runs on a core of its own (VICTORY_OWN_CORE)");
}

/// `VICTORY_WIDE_BESIDE=1` (off unless asked for), with [`own_core`]: the
/// calling thread (the first helper the submitting thread spreads its
/// refreshes over) runs on the submitting thread's kept core, beside it.
///
/// Why: the kept core has two logical processors and the submitting thread
/// uses one; the helpers, on the other cores with everything else, came to
/// its refreshes 22 us after a call began instead of 11, and to 19.8 calls a
/// frame not at all (runs AF2-AF7, against 11.2 without the kept core). One
/// beside it is free whenever it is woken, and it waits awake for the next
/// work (`shadow::wide`). Whether the thread was put there.
pub(crate) fn beside_submit(what: &str) -> bool {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadSelectedCpuSets};
    if std::env::var_os("VICTORY_WIDE_BESIDE").is_none_or(|v| v != "1") {
        return false;
    }
    let Some(ids) = kept_cores().first() else {
        return false;
    };
    // SAFETY: this thread and ids of the system's sets.
    let ok = unsafe { SetThreadSelectedCpuSets(GetCurrentThread(), ids.as_ptr(), ids.len() as u32) } != 0;
    tracing::info!(what, ok, ids = ?ids, "a helper runs beside the submitting thread, on its kept core (VICTORY_WIDE_BESIDE)");
    ok
}

/// The ids of the cores' sets [`own_core`] keeps, one list per core, in slot
/// order (none without `VICTORY_OWN_CORE`). The first call keeps them: the
/// rest of the process is then run on the other cores.
fn kept_cores() -> &'static Vec<Vec<u32>> {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessDefaultCpuSets};
    static KEPT: std::sync::OnceLock<Vec<Vec<u32>>> = std::sync::OnceLock::new();
    KEPT.get_or_init(|| {
        let n = std::env::var("VICTORY_OWN_CORE").ok().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
        if n == 0 {
            return Vec::new();
        }
        let sets = cpu_sets_by_core();
        let mut cores: Vec<u8> = sets.iter().map(|s| s.1).collect();
        cores.sort_unstable();
        cores.dedup();
        // Half the cores at most are kept.
        if cores.len() < 4 {
            return Vec::new();
        }
        let n = n.min(cores.len() / 2);
        let kept_cores: Vec<u8> = cores.iter().rev().take(n).copied().collect();
        let others: Vec<u32> = sets.iter().filter(|s| !kept_cores.contains(&s.1)).map(|s| s.0).collect();
        // SAFETY: our own process and ids of the system's sets.
        let ok = unsafe { SetProcessDefaultCpuSets(GetCurrentProcess(), others.as_ptr(), others.len() as u32) } != 0;
        let kept: Vec<Vec<u32>> =
            kept_cores.iter().map(|c| sets.iter().filter(|s| s.1 == *c).map(|s| s.0).collect()).collect();
        tracing::info!(
            ok,
            kept = ?kept,
            others = others.len(),
            "cores kept for the threads a frame waits for; the rest of the process runs on the others (VICTORY_OWN_CORE)"
        );
        if ok { kept } else { Vec::new() }
    })
}

/// `VICTORY_SUBMIT_CORE=1` (off by default): the last physical core (both
/// its logical processors) is the submitting thread's, and our threads that
/// work beside it in numbers (the list translators, the helpers its
/// refreshes and the landings share work with) run on the other cores. The
/// title's threads and the rest of the process are left as they are, unlike
/// [`own_core`], which takes the core from them too.
///
/// Why: the processor is saturated in the world (victory.exe ≈ 12.4 of 16
/// logical processors, 2026-12-09, run Z1), the eight list translators
/// alone some 5.3 (profile ZA1). With four of them instead of eight the
/// submitting thread prepared a frame in 23.7 ms instead of 30.6 (run AA3),
/// for the core it no longer shared, but the lists came late. The title's
/// main thread, the likeliest neighbour here, spends much of its frame in
/// `MWAITX` waiting for the card (profile ZA1), which leaves its core to the
/// other half.
fn submit_core() -> Option<&'static (Vec<u32>, Vec<u32>)> {
    static SETS: std::sync::OnceLock<Option<(Vec<u32>, Vec<u32>)>> = std::sync::OnceLock::new();
    SETS.get_or_init(|| {
        if std::env::var_os("VICTORY_SUBMIT_CORE").is_none_or(|v| v != "1") {
            return None;
        }
        let sets = cpu_sets_by_core();
        let last = sets.iter().map(|s| s.1).max()?;
        let cores = sets.iter().map(|s| s.1).collect::<std::collections::BTreeSet<_>>().len();
        if cores < 4 {
            return None;
        }
        let kept: Vec<u32> = sets.iter().filter(|s| s.1 == last).map(|s| s.0).collect();
        let others: Vec<u32> = sets.iter().filter(|s| s.1 != last).map(|s| s.0).collect();
        tracing::info!(?kept, others = others.len(), "a core kept for the submitting thread, away from our busy helpers (VICTORY_SUBMIT_CORE)");
        Some((kept, others))
    })
    .as_ref()
}

/// [`submit_core`]: the calling thread goes to the kept core (`submitting`)
/// or to the others.
pub(crate) fn submit_core_for(what: &str, submitting: bool) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadSelectedCpuSets};
    let Some((kept, others)) = submit_core() else {
        return;
    };
    let ids = if submitting { kept } else { others };
    // SAFETY: this thread and ids of the system's sets.
    let ok = unsafe { SetThreadSelectedCpuSets(GetCurrentThread(), ids.as_ptr(), ids.len() as u32) } != 0;
    tracing::debug!(what, submitting, ok, "the thread's processors (VICTORY_SUBMIT_CORE)");
}

/// The system's processor sets of group 0: each one's id and its physical
/// core.
fn cpu_sets_by_core() -> Vec<(u32, u8)> {
    use windows_sys::Win32::System::SystemInformation::{GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut bytes = 0u32;
    // SAFETY: a size query, then the call into a buffer of that size.
    unsafe { GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut bytes, GetCurrentProcess(), 0) };
    let mut buffer = vec![0u64; (bytes as usize).div_ceil(8).max(1)];
    // SAFETY: as above; the buffer holds `bytes` bytes, aligned for the records.
    let ok = unsafe { GetSystemCpuSetInformation(buffer.as_mut_ptr().cast(), bytes, &mut bytes, GetCurrentProcess(), 0) };
    let mut sets = Vec::new();
    let mut at = 0usize;
    while ok != 0 && at + size_of::<SYSTEM_CPU_SET_INFORMATION>() <= bytes as usize {
        // SAFETY: a record inside the buffer; each says its own size.
        let info = unsafe { &*(buffer.as_ptr().cast::<u8>().add(at).cast::<SYSTEM_CPU_SET_INFORMATION>()) };
        if info.Size == 0 {
            break;
        }
        // SAFETY: the record's type is CpuSet (the only one there is).
        let set = unsafe { &info.Anonymous.CpuSet };
        if set.Group == 0 {
            sets.push((set.Id, set.CoreIndex));
        }
        at += info.Size as usize;
    }
    sets
}

/// [`keep_on_fast_cores`] for one of the threads a submission's preparing or
/// a landing shares its work with.
pub(crate) fn keep_helper_on_fast_cores(what: &str) {
    ask(what, 2);
}

/// [`keep_on_fast_cores`] for one of many threads whose work is ahead of what
/// a frame waits for.
pub(crate) fn keep_many_on_fast_cores(what: &str) {
    ask(what, 3);
}

/// The priority our own threads that a frame waits for, and those they share
/// their work with, run at (`VICTORY_HELPER_PRIORITY=<n>`, a thread priority
/// from -2 to 2; not given: as made, normal, the submitting thread above
/// normal). A frame's timeline in the first gameplay area (run timeline,
/// 2026-11-26) had such threads woken and not running yet for 4-11 ms of its
/// chain: the listing threads up to 5.4 ms at a time, while the title's own
/// workers held every processor.
fn helper_priority() -> Option<i32> {
    static PRIORITY: std::sync::OnceLock<Option<i32>> = std::sync::OnceLock::new();
    *PRIORITY.get_or_init(|| {
        std::env::var("VICTORY_HELPER_PRIORITY").ok().and_then(|v| v.trim().parse::<i32>().ok()).map(|p| p.clamp(-2, 2))
    })
}

fn ask(what: &str, from: u32) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, SetThreadSelectedCpuSets};
    if let Some(priority) = helper_priority() {
        // SAFETY: this thread's own priority.
        let set = unsafe { SetThreadPriority(GetCurrentThread(), priority) } != 0;
        tracing::debug!(what, priority, set, "the thread's priority (VICTORY_HELPER_PRIORITY)");
    }
    if stage() < from {
        return;
    }
    static FAST: std::sync::OnceLock<(Vec<u32>, usize)> = std::sync::OnceLock::new();
    let (fast, of) = FAST.get_or_init(|| {
        let sets = cpu_sets();
        (fast_of(&sets), sets.len())
    });
    // All alike (or nothing known): nothing to ask for.
    if fast.is_empty() {
        return;
    }
    // SAFETY: our own thread and a list of the system's own set ids.
    let ok = unsafe { SetThreadSelectedCpuSets(GetCurrentThread(), fast.as_ptr(), fast.len() as u32) };
    if ok == 0 {
        tracing::warn!(what, error = %std::io::Error::last_os_error(), "the thread could not be kept on the fast cores");
    } else {
        tracing::info!(what, fast = fast.len(), of, "the thread is kept on the fast cores (VICTORY_FAST_CORES=0: not)");
    }
}

/// Whether the threads the submitting thread waits for run at its priority
/// (`VICTORY_HELPER_PRIORITY`, on unless `0`; `VICTORY_AB` can flip it while
/// the title runs): above normal, ahead of the title's threads and of the
/// threads that translate lists. They are the threads that spread its work
/// (`shadow::wide`, the pools of `land`), the one that makes the heaps'
/// records and the one that passes over the heap's views beside the lists.
///
/// On a processor with six cores (i5-12400F, 12 threads) the title's threads
/// and eight translating lists kept every core busy, and the submitting
/// thread (above normal since `queue::behind`) stood waiting for helpers at
/// normal priority that were not running. Measured with `VICTORY_AB` in one
/// run (run10, Series S at 540p, medians of 5-second windows in the world,
/// off / on): 8.6 / 9.6 fps, refreshes 23.1 / 17.6 ms a frame, waiting for
/// the heaps' records 6.2 / 2.5 ms, the card idle behind the submitting
/// thread 24.7 / 13.2 ms. Lowering the translating threads below normal as
/// well made each list call about 5 % slower, with no clear gain of its own.
fn helpers_raised() -> bool {
    crate::toggled!("VICTORY_HELPER_PRIORITY")
}

/// A helper's priority ([`helpers_raised`]). [`Self::keep`] is called before
/// each piece of work; it asks the system only when the switch has changed.
pub(crate) struct Priority {
    applied: Option<bool>,
}

impl Priority {
    pub(crate) fn new() -> Self {
        let mut priority = Self { applied: None };
        priority.keep();
        priority
    }

    pub(crate) fn keep(&mut self) {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_NORMAL,
        };
        let on = helpers_raised();
        if self.applied == Some(on) {
            return;
        }
        let priority = if on { THREAD_PRIORITY_ABOVE_NORMAL } else { THREAD_PRIORITY_NORMAL };
        // SAFETY: our own thread.
        unsafe { SetThreadPriority(GetCurrentThread(), priority) };
        self.applied = Some(on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_cores_are_those_of_the_best_class_if_there_is_a_worse_one() {
        assert_eq!(fast_of(&[(256, 1), (257, 1), (258, 0)]), [256, 257]);
        assert!(fast_of(&[(256, 0), (257, 0)]).is_empty());
        assert!(fast_of(&[]).is_empty());
        assert!(!cpu_sets().is_empty());
        std::thread::spawn(|| keep_on_fast_cores("test")).join().unwrap();
    }
}
