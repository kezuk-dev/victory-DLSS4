//! A sampling profiler for every build (`VICTORY_PROFILE=<from s>,<seconds>[,<file>]`):
//! from so many seconds after the first present on, for so many seconds,
//! every 2 ms each thread of the process that ran since the last look is
//! stopped for a moment, its registers and the top of its stack copied, and
//! let go; the copy is unwound afterwards (nothing is unwound while a thread
//! is stopped, so no lock it holds is waited for). Each look counts the
//! processor cycles the thread used since the last one, for the function it
//! is in (self) and for every function of ours on its stack (inclusive).
//! At the end a text file says, per kind of thread (its name without the
//! number), where the processor time went, in milliseconds per frame.
//!
//! `VICTORY_PROFILE_WALL=<kind>[,<kind>...]` (`victory-submit` unless
//! given; `-`: none): those kinds of threads are looked at every time,
//! running or not, and each look counts the time since the last one, in a
//! group of their own (`<kind> (wall)`, not counted as processor time):
//! where their time goes, waits included. The submitting thread is what the
//! title waits for at its presents, and it computes for some 40 ms of a
//! 67 ms frame (profile P2): the rest is what it waits for.
//!
//! `VICTORY_PROFILE_RUNNING=1`: a look counts only if it caught the thread
//! running (not parked in one of the system's waits, [`parked_at`]), for the
//! time since the last sweep (in a call of the system's, [`in_system_call`],
//! only for the cycles it used): the processor time of each place without the
//! bias of counting a thread's work for the wait it went to afterwards.
//!
//! Why: the timeline (`crate::timeline`) names our spans, not what inside
//! them costs, and needs a diagnostics build, whose code is not the one
//! played. This reads the release build itself, with its symbols (the PDB
//! the build leaves beside the executable).

use std::collections::HashMap;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_FULL_AMD64, GetThreadContext, IMAGE_RUNTIME_FUNCTION_ENTRY, RtlLookupFunctionEntry,
    RtlVirtualUnwind, SYMBOL_INFOW, SYMOPT_DEFERRED_LOADS, SYMOPT_LOAD_LINES, SYMOPT_UNDNAME, SymFromAddrW,
    SymInitializeW, SymSetOptions, UNW_FLAG_NHANDLER,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, GetThreadDescription, OpenThread, ResumeThread,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryThreadCycleTime(thread: HANDLE, cycles: *mut u64) -> i32;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationThread(
        thread: HANDLE,
        class: i32,
        out: *mut std::ffi::c_void,
        len: u32,
        returned: *mut u32,
    ) -> i32;
}

/// Bytes of a stack copied at each look: the frames of ours above the
/// thread's place are within this nearly always.
const STACK: usize = 96 << 10;
/// Zeros behind the copy: unwinding a frame that goes past its end reads
/// there (the return address it takes), not in what lies after a buffer of
/// `STACK` bytes. Run P12 stopped at its first looks so: a read 14 KB past
/// the copy, in heap memory reserved and not committed.
const SLACK: usize = 1 << 20;
/// Frames unwound at most.
const DEPTH: usize = 96;
/// Between two looks.
const EVERY: std::time::Duration = std::time::Duration::from_millis(2);

struct Asked {
    from: f64,
    seconds: f64,
    file: std::path::PathBuf,
}

fn asked() -> Option<&'static Asked> {
    static ASKED: OnceLock<Option<Asked>> = OnceLock::new();
    ASKED
        .get_or_init(|| {
            let text = std::env::var("VICTORY_PROFILE").ok()?;
            let mut parts = text.splitn(3, ',').map(str::trim);
            let from = parts.next()?.parse::<f64>().ok()?;
            let seconds = parts.next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(10.0).clamp(1.0, 600.0);
            let file = match parts.next().filter(|f| !f.is_empty()) {
                Some(f) => std::path::PathBuf::from(f),
                None => std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                    .join("victory")
                    .join(format!("profile-{from}.txt")),
            };
            Some(Asked { from, seconds, file })
        })
        .as_ref()
}

/// The kinds of threads looked at by the clock too (`VICTORY_PROFILE_WALL`).
fn wall_kinds() -> Vec<String> {
    match std::env::var("VICTORY_PROFILE_WALL") {
        Ok(v) if v.trim() == "-" => Vec::new(),
        Ok(v) if !v.trim().is_empty() => v.split(',').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect(),
        _ => vec!["victory-submit".to_string()],
    }
}

/// The group a thread's looks by the clock go in.
fn wall_group(kind: &str, id: u32) -> String {
    // The title's threads have no names: each its own, by its number.
    if kind.starts_with('(') { format!("{kind} #{id} (wall)") } else { format!("{kind} (wall)") }
}

/// At every present: starts the profiler the first time, if it is asked for.
pub(crate) fn presented() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let Some(asked) = asked() else {
            return;
        };
        let started = std::time::Instant::now();
        if let Err(e) = std::thread::Builder::new().name("victory-profile".into()).spawn(move || run(asked, started)) {
            tracing::warn!(error = %e, "the profiler could not start (VICTORY_PROFILE)");
        }
    });
}

/// A thread looked at.
struct Thread {
    handle: HANDLE,
    group: String,
    cycles: u64,
    /// Its stack's ends (lowest, highest).
    stack: (usize, usize),
}

/// What was counted, by kind of thread.
#[derive(Default)]
struct Group {
    cycles: u64,
    looks: u64,
    /// For a group by the clock: the processor cycles its threads used.
    used: u64,
    /// By function start (or address outside our image): cycles in it, and
    /// with it on the stack.
    functions: HashMap<u64, (u64, u64)>,
    /// By exact place: cycles there.
    places: HashMap<u64, u64>,
    /// By the functions on the stack, the place's first (at most
    /// [`CHAIN`]): cycles.
    stacks: HashMap<Vec<u64>, u64>,
}

/// Functions of a stack kept for the chains of the report.
const CHAIN: usize = 10;

/// The name a thread's kind goes by: its name without the number at its end.
fn group_of(name: &str) -> String {
    let trimmed = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches(['-', ' ', '_', '#']);
    if trimmed.is_empty() { "(no name: the title's)".to_string() } else { trimmed.to_string() }
}

fn description(handle: HANDLE) -> String {
    let mut text: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: a handle of ours; the text is the system's, freed as asked.
    unsafe {
        if GetThreadDescription(handle, &mut text) < 0 || text.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *text.add(n) != 0 {
            n += 1;
        }
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        windows_sys::Win32::Foundation::LocalFree(text.cast());
        name
    }
}

/// The ends of the thread's stack, from its environment block.
fn stack_of(handle: HANDLE) -> Option<(usize, usize)> {
    #[repr(C)]
    struct Basic {
        exit: i32,
        teb: usize,
        client: [usize; 2],
        affinity: usize,
        priority: i32,
        base_priority: i32,
    }
    // SAFETY: plain data filled by the system.
    let mut basic: Basic = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out buffer of its size.
    let status = unsafe {
        NtQueryInformationThread(handle, 0, (&raw mut basic).cast(), size_of::<Basic>() as u32, std::ptr::null_mut())
    };
    if status < 0 || basic.teb == 0 {
        return None;
    }
    // SAFETY: the environment block of a thread of this process: its
    // stack's base and limit are its second and third words.
    let (base, limit) = unsafe { (*((basic.teb + 8) as *const usize), *((basic.teb + 16) as *const usize)) };
    (limit < base).then_some((limit, base))
}

/// The threads of the process now, but this one (those already known kept).
fn threads(known: &mut Vec<(u32, Thread)>) {
    // SAFETY: a snapshot of our own process, walked with a sized entry.
    unsafe {
        let own = GetCurrentProcessId();
        let me = GetCurrentThreadId();
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap.is_null() || snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return;
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut more = Thread32First(snap, &mut entry) != 0;
        while more {
            let id = entry.th32ThreadID;
            if entry.th32OwnerProcessID == own && id != me && !known.iter().any(|k| k.0 == id) {
                let handle = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, id);
                if !handle.is_null() {
                    if let Some(stack) = stack_of(handle) {
                        let mut cycles = 0;
                        QueryThreadCycleTime(handle, &mut cycles);
                        let group = group_of(&description(handle));
                        known.push((id, Thread { handle, group, cycles, stack }));
                    } else {
                        CloseHandle(handle);
                    }
                }
            }
            more = Thread32Next(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
}

#[repr(C, align(16))]
struct Aligned(CONTEXT);

/// Stops the thread, copies its registers and the top of its stack into
/// `copy`, lets it go. Returns the context and the bytes copied.
fn look(t: &Thread, copy: &mut [u8]) -> Option<(Aligned, usize)> {
    // SAFETY: zeroed is a valid context; the thread is another one of this
    // process, stopped while its context and stack are read (nothing here
    // allocates or locks meanwhile), and the stack is read inside its ends.
    unsafe {
        let mut context = Aligned(std::mem::zeroed());
        context.0.ContextFlags = CONTEXT_FULL_AMD64;
        if SuspendThread(t.handle) == u32::MAX {
            return None;
        }
        let known = GetThreadContext(t.handle, &mut context.0) != 0;
        let mut n = 0;
        let sp = context.0.Rsp as usize;
        if known && sp >= t.stack.0 && sp < t.stack.1 {
            n = (t.stack.1 - sp).min(STACK.min(copy.len()));
            std::ptr::copy_nonoverlapping(sp as *const u8, copy.as_mut_ptr(), n);
        }
        ResumeThread(t.handle);
        (known && n > 0).then_some((context, n))
    }
}

/// The return addresses of the copied stack, the place first, unwound in
/// the copy: the stack pointer and a frame register that points into the
/// copied part are moved there; unwinding stops where it would leave it.
fn unwind(context: &mut Aligned, copy: &[u8], n: usize, frames: &mut Vec<(u64, u64)>) {
    let original = context.0.Rsp as usize;
    let here = copy.as_ptr() as usize;
    let moved = |v: u64| -> Option<u64> {
        let v = v as usize;
        (v >= original && v < original + n).then(|| (v - original + here) as u64)
    };
    let inside = |v: u64| (v as usize) >= here && (v as usize) < here + n;
    context.0.Rsp = (here) as u64;
    if let Some(bp) = moved(context.0.Rbp) {
        context.0.Rbp = bp;
    }
    frames.clear();
    for depth in 0..DEPTH {
        let rip = context.0.Rip;
        if rip == 0 {
            break;
        }
        let mut base = 0u64;
        // SAFETY: a lookup in the loaded images' tables (the thread runs on).
        let entry = unsafe { RtlLookupFunctionEntry(rip, &mut base, std::ptr::null_mut()) };
        let start = if entry.is_null() {
            rip
        } else {
            // SAFETY: the entry the system found.
            base + u64::from(unsafe { (*entry).BeginAddress })
        };
        frames.push((rip, start));
        if entry.is_null() {
            // A leaf without a table entry: its return address is on top.
            if depth > 0 || !inside(context.0.Rsp) || !inside(context.0.Rsp + 8) {
                break;
            }
            // SAFETY: inside the copy.
            context.0.Rip = unsafe { *(context.0.Rsp as *const u64) };
            context.0.Rsp += 8;
            continue;
        }
        // A function with a frame register: it must point into the copy.
        // SAFETY: the unwind data of an entry of a loaded image.
        let frame_register = unsafe {
            let info = (base + u64::from((*entry).Anonymous.UnwindData)) as *const u8;
            *info.add(3) & 0x0f
        };
        if frame_register != 0 {
            let reg = match frame_register {
                5 => &mut context.0.Rbp,
                3 => &mut context.0.Rbx,
                6 => &mut context.0.Rsi,
                7 => &mut context.0.Rdi,
                12 => &mut context.0.R12,
                13 => &mut context.0.R13,
                14 => &mut context.0.R14,
                15 => &mut context.0.R15,
                _ => break,
            };
            if !inside(*reg) {
                match moved(*reg) {
                    Some(v) => *reg = v,
                    None => break,
                }
            }
        }
        if !inside(context.0.Rsp) {
            break;
        }
        let mut data = std::ptr::null_mut();
        let mut establisher = 0u64;
        // SAFETY: the entry found for `rip`; the context's stack is the copy.
        unsafe {
            RtlVirtualUnwind(
                UNW_FLAG_NHANDLER,
                base,
                rip,
                entry as *const IMAGE_RUNTIME_FUNCTION_ENTRY,
                &mut context.0,
                &mut data,
                &mut establisher,
                std::ptr::null_mut(),
            );
        }
        if !inside(context.0.Rsp.saturating_sub(8)) {
            // The return address it took lay past the copy.
            break;
        }
    }
}

/// The processor's cycle counter per second (`QueryThreadCycleTime` counts it).
fn cycles_per_second() -> f64 {
    // SAFETY: reads the counter.
    let a = unsafe { core::arch::x86_64::_rdtsc() };
    let t = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_millis(100));
    // SAFETY: as above.
    let b = unsafe { core::arch::x86_64::_rdtsc() };
    (b - a) as f64 / t.elapsed().as_secs_f64()
}

fn run(asked: &'static Asked, started: std::time::Instant) {
    let wait = std::time::Duration::from_secs_f64(asked.from).saturating_sub(started.elapsed());
    std::thread::sleep(wait);
    let hz = cycles_per_second();
    tracing::info!(file = %asked.file.display(), seconds = asked.seconds, "the profile begins (VICTORY_PROFILE)");
    let mut known: Vec<(u32, Thread)> = Vec::new();
    threads(&mut known);
    let mut groups: HashMap<String, Group> = HashMap::new();
    let mut copy = vec![0u8; STACK + SLACK];
    let mut frames: Vec<(u64, u64)> = Vec::with_capacity(DEPTH);
    let mut seen: Vec<u64> = Vec::with_capacity(DEPTH);
    let began = std::time::Instant::now();
    let first_frame = crate::frame::current();
    let mut listed = std::time::Instant::now();
    let mut looks = 0u64;
    let wall = wall_kinds();
    let running = std::env::var_os("VICTORY_PROFILE_RUNNING").is_some_and(|v| v == "1");
    if running {
        parked_at(0);
    }
    let mut last_sweep = std::time::Instant::now();
    while began.elapsed().as_secs_f64() < asked.seconds {
        let sweep = std::time::Instant::now();
        // The clock's time since the last sweep, in cycles.
        let ticked = (sweep.duration_since(last_sweep).as_secs_f64() * hz) as u64;
        last_sweep = sweep;
        if listed.elapsed().as_secs() >= 1 {
            threads(&mut known);
            listed = std::time::Instant::now();
        }
        for (id, t) in &mut known {
            let mut now = 0;
            // SAFETY: a handle of ours.
            if unsafe { QueryThreadCycleTime(t.handle, &mut now) } == 0 {
                continue;
            }
            let used = now.saturating_sub(t.cycles);
            t.cycles = now;
            let by_clock = wall.contains(&t.group);
            // Not run since the last look (a woken thread's own wake-up
            // costs some thousands of cycles).
            if used < 20_000 && !by_clock {
                continue;
            }
            let Some((mut context, n)) = look(t, &mut copy) else {
                continue;
            };
            looks += 1;
            unwind(&mut context, &copy, n, &mut frames);
            // With `VICTORY_PROFILE_RUNNING=1`: only a thread caught running
            // counts, for the time since the last sweep.
            let parked = running && frames.first().is_some_and(|&(rip, _)| parked_at(rip));
            if used >= 20_000 && !parked {
                // (Caught in a call of the system's: maybe waiting inside it, as
                // a read of a file does; only the cycles it used count.)
                let weight = match frames.first() {
                    _ if !running => used,
                    Some(&(rip, _)) if in_system_call(rip) => used.min(ticked),
                    _ => ticked,
                };
                count(groups.entry(t.group.clone()).or_default(), &frames, &mut seen, weight);
            }
            if by_clock {
                let g = groups.entry(wall_group(&t.group, *id)).or_default();
                g.used += used;
                count(g, &frames, &mut seen, ticked);
            }
        }
        std::thread::sleep(EVERY.saturating_sub(sweep.elapsed()));
    }
    let seconds = began.elapsed().as_secs_f64();
    let frames_seen = crate::frame::current().saturating_sub(first_frame).max(1);
    for (_, t) in known {
        // SAFETY: handles of ours.
        unsafe { CloseHandle(t.handle) };
    }
    let text = report(&groups, hz, seconds, frames_seen, looks);
    match std::fs::write(&asked.file, text) {
        Ok(()) => tracing::info!(file = %asked.file.display(), looks, "the profile is written (VICTORY_PROFILE)"),
        Err(e) => tracing::warn!(file = %asked.file.display(), error = %e, "the profile could not be written"),
    }
}

/// Whether a thread stopped at `rip` is parked: in one of the system's
/// calls that wait (the place right after the call's `syscall`, in its
/// stub). Such a look is not counted with `VICTORY_PROFILE_RUNNING=1`.
///
/// Why: a look counts the cycles a thread used since the last one for where
/// it is now, and a thread that worked and then went to wait is found
/// waiting: its work was counted for the wait (149 ms a frame of the title's
/// threads "in" `NtWaitForSingleObject`, profile P3). Counting looks that
/// catch a thread running, each for the time between looks, is unbiased.
fn parked_at(rip: u64) -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    static STUBS: OnceLock<Vec<u64>> = OnceLock::new();
    let stubs = STUBS.get_or_init(|| {
        let mut stubs = Vec::new();
        for (module, names) in [
            (
                c"ntdll.dll",
                &[
                    c"NtWaitForSingleObject",
                    c"NtWaitForMultipleObjects",
                    c"NtWaitForAlertByThreadId",
                    c"NtDelayExecution",
                    c"NtRemoveIoCompletion",
                    c"NtRemoveIoCompletionEx",
                    c"NtWaitForWorkViaWorkerFactory",
                    c"NtSignalAndWaitForSingleObject",
                    c"NtWaitForKeyedEvent",
                    c"NtReplyWaitReceivePort",
                    c"NtAlpcSendWaitReceivePort",
                ][..],
            ),
            (
                c"win32u.dll",
                &[
                    c"NtUserMsgWaitForMultipleObjectsEx",
                    c"NtUserGetMessage",
                    c"NtUserWaitMessage",
                    c"NtGdiDdDDIWaitForSynchronizationObjectFromCpu",
                    c"NtGdiDdDDIWaitForVerticalBlankEvent2",
                ][..],
            ),
        ] {
            // SAFETY: plain lookups of loaded modules' exports.
            unsafe {
                let handle = GetModuleHandleA(module.as_ptr().cast());
                if handle.is_null() {
                    continue;
                }
                for name in names {
                    if let Some(at) = GetProcAddress(handle, name.as_ptr().cast()) {
                        stubs.push(at as usize as u64);
                    }
                }
            }
        }
        stubs
    });
    stubs.iter().any(|&stub| rip >= stub && rip < stub + 0x20)
}

/// Whether a thread stopped at `rip` is in a call of the system's: the
/// place right after a `syscall`. A thread stopped there may be working in
/// the kernel or waiting there: a synchronous read of a file waits for the
/// disk inside `NtReadFile`, which counted 100 ms a frame of the dstorage
/// workers' "processor time" (profile P13) while their reads were in flight
/// some 0.9 of the time (`reading_workers`, run T1).
fn in_system_call(rip: u64) -> bool {
    // (Two bytes before it, in the page it runs in.)
    // SAFETY: code the thread was running, mapped and readable.
    rip % 4096 >= 2 && unsafe { std::ptr::read((rip - 2) as *const [u8; 2]) } == [0x0f, 0x05]
}

/// One look at a thread, `frames` its stack: `weight` cycles for it.
fn count(g: &mut Group, frames: &[(u64, u64)], seen: &mut Vec<u64>, weight: u64) {
    g.cycles += weight;
    g.looks += 1;
    if let Some(&(rip, start)) = frames.first() {
        g.functions.entry(start).or_default().0 += weight;
        *g.places.entry(rip).or_default() += weight;
    }
    seen.clear();
    for &(_, start) in frames {
        if !seen.contains(&start) {
            seen.push(start);
            g.functions.entry(start).or_default().1 += weight;
        }
    }
    let mut stack: Vec<u64> = Vec::with_capacity(CHAIN);
    for &(_, start) in frames {
        if stack.last() != Some(&start) && stack.len() < CHAIN {
            stack.push(start);
        }
    }
    *g.stacks.entry(stack).or_default() += weight;
}

/// Names of places: functions of images with symbols, else the image and
/// the offset.
struct Names {
    process: HANDLE,
    symbols: bool,
    cache: HashMap<u64, String>,
}

impl Names {
    fn new() -> Names {
        use windows_sys::Win32::System::Diagnostics::Debug::SymLoadModuleExW;
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        // SAFETY: our own process; the search path is the executable's
        // folder and its `deps` (where the build leaves the symbols), and
        // the executable's own symbols are loaded by name at its base.
        let process = unsafe { GetCurrentProcess() };
        let exe = std::env::current_exe().ok();
        let wide = |s: &std::ffi::OsStr| {
            use std::os::windows::ffi::OsStrExt;
            s.encode_wide().chain([0]).collect::<Vec<u16>>()
        };
        let path = exe.as_ref().and_then(|e| e.parent()).map(|dir| {
            let mut p = dir.as_os_str().to_owned();
            p.push(";");
            p.push(dir.join("deps").as_os_str());
            wide(&p)
        });
        let symbols = unsafe {
            SymSetOptions(SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS | SYMOPT_LOAD_LINES);
            SymInitializeW(process, path.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()), 1) != 0
        };
        if symbols && let Some(exe) = &exe {
            let name = wide(exe.as_os_str());
            // SAFETY: the executable's path; its base is its module handle.
            let base = unsafe { GetModuleHandleW(std::ptr::null()) } as u64;
            let loaded = unsafe {
                SymLoadModuleExW(process, std::ptr::null_mut(), name.as_ptr(), std::ptr::null(), base, 0, std::ptr::null(), 0)
            };
            tracing::info!(loaded = format_args!("{loaded:#x}"), "the profile's symbols of the executable");
        }
        Names { process, symbols, cache: HashMap::new() }
    }

    /// Names for places of `exe` given as offsets, outside the process
    /// that ran it (see the test `names_of_a_profile`).
    #[cfg(test)]
    fn of_file(exe: &std::path::Path, base: u64) -> Names {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::Diagnostics::Debug::SymLoadModuleExW;
        let process = 0x5eed as HANDLE;
        let name: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
        let dir: Vec<u16> = exe.parent().unwrap().as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a made-up process handle, which dbghelp only uses as a key.
        let symbols = unsafe {
            SymSetOptions(SYMOPT_UNDNAME | SYMOPT_LOAD_LINES);
            SymInitializeW(process, dir.as_ptr(), 0) != 0
                && SymLoadModuleExW(process, std::ptr::null_mut(), name.as_ptr(), std::ptr::null(), base, 0, std::ptr::null(), 0) != 0
        };
        Names { process, symbols, cache: HashMap::new() }
    }

    fn name(&mut self, at: u64) -> String {
        if let Some(n) = self.cache.get(&at) {
            return n.clone();
        }
        let name = self.symbol(at).unwrap_or_else(|| module_of(at));
        self.cache.insert(at, name.clone());
        name
    }

    fn symbol(&self, at: u64) -> Option<String> {
        if !self.symbols {
            return None;
        }
        const MAX: usize = 1024;
        #[repr(C, align(8))]
        struct Buffer([u8; size_of::<SYMBOL_INFOW>() + MAX * 2]);
        let mut buffer = Buffer([0; size_of::<SYMBOL_INFOW>() + MAX * 2]);
        let info = buffer.0.as_mut_ptr().cast::<SYMBOL_INFOW>();
        let mut displacement = 0u64;
        // SAFETY: a sized symbol record with room for its name.
        unsafe {
            (*info).SizeOfStruct = size_of::<SYMBOL_INFOW>() as u32;
            (*info).MaxNameLen = MAX as u32;
            if SymFromAddrW(self.process, at, &mut displacement, info) == 0 {
                return None;
            }
            let len = ((*info).NameLen as usize).min(MAX);
            let name = String::from_utf16_lossy(std::slice::from_raw_parts((*info).Name.as_ptr(), len));
            Some(if displacement > 0x4000 { format!("{name}+{displacement:#x}?") } else { name })
        }
    }

    /// The source line of a place, if the symbols say it.
    fn line(&self, at: u64) -> Option<String> {
        use windows_sys::Win32::System::Diagnostics::Debug::{IMAGEHLP_LINEW64, SymGetLineFromAddrW64};
        if !self.symbols {
            return None;
        }
        // SAFETY: a sized line record filled by the system.
        unsafe {
            let mut line: IMAGEHLP_LINEW64 = std::mem::zeroed();
            line.SizeOfStruct = size_of::<IMAGEHLP_LINEW64>() as u32;
            let mut displacement = 0u32;
            if SymGetLineFromAddrW64(self.process, at, &mut displacement, &mut line) == 0 || line.FileName.is_null() {
                return None;
            }
            let mut n = 0;
            while *line.FileName.add(n) != 0 {
                n += 1;
            }
            let file = String::from_utf16_lossy(std::slice::from_raw_parts(line.FileName, n));
            let short = file.rsplit(['\\', '/']).take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/");
            Some(format!("{short}:{}", line.LineNumber))
        }
    }
}

/// The image `at` is in, and the offset.
fn module_of(at: u64) -> String {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
        GetModuleHandleExW,
    };
    let mut module = std::ptr::null_mut();
    // SAFETY: a lookup by address, without a reference taken.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            at as *const u16,
            &mut module,
        ) != 0
    };
    if !found {
        return format!("(no image) {at:#x}");
    }
    let mut path = [0u16; 512];
    // SAFETY: a buffer of its size.
    let n = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) } as usize;
    let path = String::from_utf16_lossy(&path[..n]);
    let file = path.rsplit(['\\', '/']).next().unwrap_or("?").to_string();
    format!("{file}+{:#x}", at - module as u64)
}

fn report(groups: &HashMap<String, Group>, hz: f64, seconds: f64, frames: u64, looks: u64) -> String {
    use std::fmt::Write as _;
    let mut names = Names::new();
    let per_frame = |cycles: u64| cycles as f64 / hz * 1e3 / frames as f64;
    let by_clock = |name: &str| name.ends_with(" (wall)");
    let all: u64 = groups.iter().filter(|(n, _)| !by_clock(n)).map(|(_, g)| g.cycles).sum();
    let mut text = String::new();
    let _ = writeln!(
        text,
        "{seconds:.1} s, {frames} frames ({:.1} fps), {looks} looks; processor time of the process {:.1} ms a frame ({:.2} processors busy on average); symbols {}",
        frames as f64 / seconds,
        per_frame(all),
        all as f64 / hz / seconds,
        if names.symbols { "loaded" } else { "not loaded" }
    );
    let mut order: Vec<(&String, &Group)> = groups.iter().collect();
    // By the clock first: what the title waits for.
    order.sort_by_key(|(n, g)| (!by_clock(n), std::cmp::Reverse(if by_clock(n) { g.used } else { g.cycles })));
    let _ = writeln!(text, "\nby kind of thread: ms of processor a frame (processors busy); \"(wall)\": ms of the clock");
    for (name, g) in &order {
        if by_clock(name) {
            let _ = writeln!(text, "  {:8.2} ms ({:5.2})  {name}, computing {:.2} ms", per_frame(g.cycles), g.cycles as f64 / hz / seconds, per_frame(g.used));
        } else {
            let _ = writeln!(text, "  {:8.2} ms ({:5.2})  {name}", per_frame(g.cycles), g.cycles as f64 / hz / seconds);
        }
    }
    // Every kind together.
    let mut total: HashMap<u64, (u64, u64)> = HashMap::new();
    for g in groups.iter().filter(|(n, _)| !by_clock(n)).map(|(_, g)| g) {
        for (&f, &(s, i)) in &g.functions {
            let e = total.entry(f).or_default();
            e.0 += s;
            e.1 += i;
        }
    }
    let section = |names: &mut Names, text: &mut String, title: &str, functions: &HashMap<u64, (u64, u64)>, places: Option<&HashMap<u64, u64>>| {
        let mut by_self: Vec<(u64, u64)> = functions.iter().map(|(&f, &(s, _))| (f, s)).filter(|x| x.1 > 0).collect();
        by_self.sort_by_key(|x| std::cmp::Reverse(x.1));
        // Functions whose names are the same (generic copies) together.
        let mut merged: Vec<(String, u64)> = Vec::new();
        for (f, s) in by_self {
            let n = names.name(f);
            match merged.iter_mut().find(|m| m.0 == n) {
                Some(m) => m.1 += s,
                None => merged.push((n, s)),
            }
        }
        merged.sort_by_key(|m| std::cmp::Reverse(m.1));
        let _ = writeln!(text, "\n{title}: in the function itself (self), ms a frame");
        for (n, s) in merged.iter().take(45) {
            let _ = writeln!(text, "  {:8.2}  {n}", per_frame(*s));
        }
        let mut by_incl: Vec<(String, u64)> = Vec::new();
        for (&f, &(_, i)) in functions {
            let n = names.name(f);
            match by_incl.iter_mut().find(|m| m.0 == n) {
                Some(m) => m.1 = m.1.max(i),
                None => by_incl.push((n, i)),
            }
        }
        by_incl.sort_by_key(|m| std::cmp::Reverse(m.1));
        let _ = writeln!(text, "\n{title}: with what it calls (inclusive), ms a frame");
        for (n, i) in by_incl.iter().take(70) {
            let _ = writeln!(text, "  {:8.2}  {n}", per_frame(*i));
        }
        if let Some(places) = places {
            let mut hot: Vec<(u64, u64)> = places.iter().map(|(&a, &c)| (a, c)).collect();
            hot.sort_by_key(|x| std::cmp::Reverse(x.1));
            let _ = writeln!(text, "\n{title}: the hottest places, ms a frame");
            for (a, c) in hot.iter().take(25) {
                let line = names.line(*a).unwrap_or_default();
                let _ = writeln!(text, "  {:8.2}  {}  {line}", per_frame(*c), names.name(*a));
            }
        }
    };
    section(&mut names, &mut text, "ALL THREADS", &total, None);
    // The busiest threads by the clock, and the busiest kinds by the processor.
    let (mut walls, mut kinds) = (0, 0);
    for (name, g) in &order {
        if per_frame(g.cycles) < 1.0 {
            continue;
        }
        let room = if by_clock(name) { &mut walls } else { &mut kinds };
        if *room >= 8 {
            continue;
        }
        *room += 1;
        let what = if by_clock(name) { "of the clock" } else { "of processor" };
        let title = format!("== {name} ({:.1} ms {what} a frame)", per_frame(g.cycles));
        section(&mut names, &mut text, &title, &g.functions, Some(&g.places));
        chains(&mut text, &mut names, g, &per_frame);
    }
    text
}

/// Of the kind of thread `g`: for the functions waited or spent in most
/// (locks, waits, exceptions, and the ten with most self time), the chains
/// of callers they were reached through, heaviest first.
fn chains(text: &mut String, names: &mut Names, g: &Group, per_frame: &dyn Fn(u64) -> f64) {
    use std::fmt::Write as _;
    const WATCHED: [&str; 12] = [
        "lock_contended",
        "read_contended",
        "write_contended",
        "RtlEnterCriticalSection",
        "RtlRaiseException",
        "KiUserExceptionDispatcher",
        "RtlSleepConditionVariable",
        "WaitOnAddress",
        "NtProtectVirtualMemory",
        "NtGetWriteWatch",
        "memmove",
        "NtWaitForSingleObject",
    ];
    let mut by_self: Vec<(u64, u64)> = g.functions.iter().map(|(&f, &(s, _))| (f, s)).filter(|x| x.1 > 0).collect();
    by_self.sort_by_key(|x| std::cmp::Reverse(x.1));
    let mut targets: Vec<u64> = by_self.iter().take(10).map(|x| x.0).collect();
    for (&f, &(_, i)) in &g.functions {
        if per_frame(i) >= 0.3 && !targets.contains(&f) {
            let n = names.name(f);
            if WATCHED.iter().any(|w| n.contains(w)) {
                targets.push(f);
            }
        }
    }
    let short = |n: String| -> String {
        // Generic arguments make names long and say little here.
        let mut out = String::new();
        let mut depth = 0;
        for c in n.chars() {
            match c {
                '<' => {
                    if depth == 0 {
                        out.push_str("<..>");
                    }
                    depth += 1;
                }
                '>' => depth -= 1,
                c if depth == 0 => out.push(c),
                _ => {}
            }
        }
        out
    };
    for target in targets {
        let mut chains: HashMap<String, u64> = HashMap::new();
        let mut all = 0;
        for (stack, &c) in &g.stacks {
            let Some(at) = stack.iter().position(|&f| f == target) else {
                continue;
            };
            all += c;
            let chain: Vec<String> = stack[at + 1..].iter().take(5).map(|&f| short(names.name(f))).collect();
            *chains.entry(chain.join(" < ")).or_default() += c;
        }
        if per_frame(all) < 0.3 {
            continue;
        }
        let mut chains: Vec<(String, u64)> = chains.into_iter().collect();
        chains.sort_by_key(|c| std::cmp::Reverse(c.1));
        let _ = writeln!(text, "\n  -- {:.2} ms a frame with {} on the stack, reached through:", per_frame(all), short(names.name(target)));
        for (chain, c) in chains.iter().take(8) {
            let _ = writeln!(text, "     {:7.2}  {chain}", per_frame(*c));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_of_threads_lose_their_numbers() {
        assert_eq!(group_of("victory-list-11"), "victory-list");
        assert_eq!(group_of("dstorage 14"), "dstorage");
        assert_eq!(group_of("victory-submit"), "victory-submit");
        assert_eq!(group_of(""), "(no name: the title's)");
        assert_eq!(group_of("D3D Background Thread 3"), "D3D Background Thread");
    }

    #[test]
    fn this_threads_own_stack_unwinds_through_its_callers() {
        // A stack copied from here unwinds to the test harness' frames.
        #[inline(never)]
        fn deep(n: u32, out: &mut Vec<(u64, u64)>) {
            if n > 0 {
                deep(n - 1, out);
                std::hint::black_box(n);
                return;
            }
            let mut context = Aligned(unsafe { std::mem::zeroed() });
            unsafe { windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureContext(&mut context.0) };
            let sp = context.0.Rsp as usize;
            let mut copy = vec![0u8; 64 << 10];
            // The stack above here, as far as it goes within the copy.
            let mut low = 0usize;
            let mut high = 0usize;
            unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadStackLimits(&mut low, &mut high) };
            let n = (high - sp).min(copy.len());
            unsafe { std::ptr::copy_nonoverlapping(sp as *const u8, copy.as_mut_ptr(), n) };
            unwind(&mut context, &copy, n, out);
        }
        let mut frames = Vec::new();
        deep(5, &mut frames);
        assert!(frames.len() >= 6, "{} frames", frames.len());
    }

    /// Names the places of the executable in a profile written without
    /// its symbols: `VICTORY_PROFILE_FILE=<report> VICTORY_PROFILE_EXE=<the
    /// victory.exe that ran> cargo test --release -p victory-gpu --lib
    /// names_of_a_profile -- --ignored`; the report is written again beside
    /// itself, `.named.txt`.
    #[test]
    #[ignore]
    fn names_of_a_profile() {
        let file = std::path::PathBuf::from(std::env::var_os("VICTORY_PROFILE_FILE").expect("VICTORY_PROFILE_FILE"));
        let exe = std::path::PathBuf::from(std::env::var_os("VICTORY_PROFILE_EXE").expect("VICTORY_PROFILE_EXE"));
        const BASE: u64 = 0x1_4000_0000;
        let names = Names::of_file(&exe, BASE);
        assert!(names.symbols, "no symbols for {}", exe.display());
        let text = std::fs::read_to_string(&file).unwrap();
        let mut out = String::new();
        for line in text.lines() {
            let mut rest = line;
            while let Some(at) = rest.find("victory.exe+0x") {
                out.push_str(&rest[..at]);
                let digits = &rest[at + 14..];
                let n = digits.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(digits.len());
                let offset = u64::from_str_radix(&digits[..n], 16).unwrap_or(0);
                match names.symbol(BASE + offset) {
                    Some(name) => out.push_str(&name),
                    None => out.push_str(&rest[at..at + 14 + n]),
                }
                rest = &digits[n..];
            }
            out.push_str(rest);
            out.push('\n');
        }
        std::fs::write(file.with_extension("named.txt"), out).unwrap();
    }
}
