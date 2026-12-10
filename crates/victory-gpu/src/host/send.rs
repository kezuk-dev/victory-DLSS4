//! What goes up to copies in the card's memory goes up as it was when its
//! submission was prepared (`VICTORY_SEND_OWN`, on by default; `0`: as
//! before).
//!
//! The sends were copies out of the copies' CPU sides, which the card makes
//! when it comes to the submission. By then later submissions are prepared
//! (two frames of them with `VICTORY_RELAY`), and their refreshes have
//! written the same CPU sides: the earlier submission's shaders then read a
//! later one's bytes. For what the title's CPU writes that is as on the
//! console (it does not write what the card still reads). But the title's
//! own buffer copies are commands in its lists, and those are done by us
//! when a submission is prepared: "a value to a buffer, a draw that reads
//! it" in one submission and the same with another value in the next is
//! ordinary, and both draws read the second value.
//!
//! So each submission's bytes are taken out of the CPU sides into memory of
//! the submission's own when they are taken from the dirty lists, and the
//! card copies them from there. Runs of a few words, which a refresh that
//! sends only what changed makes many of, go as pairs of offset and value,
//! stored by one dispatch per copy; the others as a copy each.

use super::*;
use crate::shadow::Shadow;

pub(super) fn own() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SEND_OWN").is_none_or(|v| v != "0"))
}

/// Runs up to this many bytes go as pairs.
const SHORT: usize = 256;

/// Whether a run of `len` bytes at offset `at` of a copy goes as pairs.
fn short(at: usize, len: usize) -> bool {
    len <= SHORT && at.is_multiple_of(4) && len.is_multiple_of(4)
}

/// Whether a run of `len` bytes at offset `at` of a copy in the card's memory
/// is no copy command of its own, but pairs of one dispatch.
pub(crate) fn goes_as_words(at: usize, len: usize) -> bool {
    own() && short(at, len)
}

/// Whether the title's bytes that go in under flights' writes
/// (`Shadow::merge_under_writes`) go in by whole words
/// (`VICTORY_UNDER_WORDS=0`: by the bytes that changed, as before).
///
/// By bytes nearly every run (a float's three low bytes) was a copy command
/// of its own, and a submission with more than 4,096 of them stood until the
/// flights had landed: 4 to 14 ms of a steady frame (session play-1125-0203:
/// "more changed runs than a submission sends up"), for some 20 KB. Whole
/// words are pairs of one dispatch, and are not counted.
///
/// A word is taken to be the title's or the shaders', not shared: where the
/// title changed a byte of a word of which a flight's shader writes another
/// byte, that byte is as it was before the flight. The landing rests on the
/// same ([`crate::shadow::exact_back`]).
pub(crate) fn words_under() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| own() && std::env::var_os("VICTORY_UNDER_WORDS").is_none_or(|v| v != "0"))
}

const SCATTER: &str = r#"
#define RS "RootConstants(num32BitConstants=2, b0), SRV(t0), UAV(u0)"
cbuffer Part : register(b0) { uint at; uint count; };
ByteAddressBuffer pairs : register(t0);
RWByteAddressBuffer card : register(u0);
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (id.x >= count) return;
    uint2 p = pairs.Load2(at + id.x * 8u);
    card.Store(p.x, p.y);
}
"#;

struct Pass {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
}

fn pass(host: &Host) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        let code = compile(SCATTER, windows::core::s!("main"), windows::core::s!("cs_5_1")).ok()?;
        // SAFETY: the code lives through the calls; the root signature is
        // inside it.
        unsafe {
            let root: ID3D12RootSignature = host.device.CreateRootSignature(0, &code).ok()?;
            let pso: ID3D12PipelineState = host
                .device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .ok()?;
            name(&pso, || "victory: changed words sent to the card".into());
            Some(Pass { root, pso })
        }
    })
    .as_ref()
}

/// Whether a submission's sends cross the bus on the card's copy queue
/// first, into a buffer in the card's memory of their own, and the drawing
/// queue copies them from there (`VICTORY_SEND_STAGED=1`; off unless asked
/// for).
///
/// Why: the card's drawing queue ran 26 ms of every 32 ms frame (timeline
/// AC6), its submissions on the chain that each frame's present came out of,
/// and the sends' 20 MB a frame (500 copies, 250,000 scattered words) were
/// read from the PC's memory there, through the bus, with nothing beside
/// them (5.4 ms of a captured frame's 30, `on_card`). On the copy queue they
/// cross while the card draws the submissions ahead; the drawing queue waits
/// for that (a fence, met long since as a rule) and copies within its own
/// memory. The CPU writes the PC's memory as before.
///
/// The buffer is the submission's alone until it has run (as the memory),
/// and only the copy queue writes it: nothing a later submission sends can
/// reach an earlier one.
fn staged() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !on_card() && std::env::var_os("VICTORY_SEND_STAGED").is_some_and(|v| v == "1"))
}

/// The copy queue the sends cross on ([`staged`]), its fence, and its lists
/// with the value each was last sent under.
struct Stager {
    queue: ID3D12CommandQueue,
    fence: ID3D12Fence,
    sent: u64,
    lists: std::collections::VecDeque<(u64, ID3D12CommandAllocator, ID3D12GraphicsCommandList)>,
}

// SAFETY: D3D12 objects, free-threaded.
unsafe impl Send for Stager {}

static STAGER: Mutex<Option<Stager>> = Mutex::new(None);

/// Buffers in the card's memory the sends crossed into, given back with their
/// submission's memory: (buffer, bytes).
static STAGED_SPARE: Mutex<Vec<(ID3D12Resource, u64)>> = Mutex::new(Vec::new());

/// At most this much of the card's memory is kept for [`staged`] sends.
const STAGED_KEPT: u64 = 160 << 20;

/// Since the last frame line: sends that crossed on the copy queue, their
/// bytes, buffers made for them.
pub(super) static STAGED_STATS: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

fn make_stager(host: &Host) -> Option<Stager> {
    // SAFETY: plain object creation.
    let made = unsafe {
        (|| -> windows::core::Result<Stager> {
            let queue: ID3D12CommandQueue = host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_COPY,
                ..Default::default()
            })?;
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            Ok(Stager { queue, fence, sent: 0, lists: std::collections::VecDeque::new() })
        })()
    };
    match made {
        Ok(stager) => {
            tracing::info!("sends cross the bus on a copy queue of their own (VICTORY_SEND_STAGED)");
            Some(stager)
        }
        Err(e) => {
            tracing::warn!(error = %e, "no copy queue for the sends: they are read from the PC's memory on the drawing queue");
            None
        }
    }
}

/// A buffer in the card's memory of `bytes` or more.
fn staged_buffer(host: &Host, bytes: u64) -> Option<(ID3D12Resource, u64)> {
    {
        let mut spare = STAGED_SPARE.lock().unwrap_or_else(|e| e.into_inner());
        let fit = spare.iter().enumerate().filter(|(_, b)| b.1 >= bytes).min_by_key(|(_, b)| b.1).map(|(i, _)| i);
        if let Some(i) = fit {
            return Some(spare.swap_remove(i));
        }
    }
    let size = bytes.max(2 << 20).next_power_of_two();
    let buffer = host.uav_buffer(size)?;
    name(&buffer, || "bytes a submission sends up, in the card's memory".into());
    STAGED_STATS[2].fetch_add(1, Ordering::Relaxed);
    Some((buffer, size))
}

/// The sends' first `bytes` of `memory` cross into a buffer in the card's
/// memory on the copy queue: the buffer, its size, and the copy queue's fence
/// with the value it reaches when they are there.
fn stage(host: &Host, memory: &Memory, bytes: u64) -> Option<Staged> {
    let (buffer, size) = staged_buffer(host, bytes)?;
    let mut stager = STAGER.lock().unwrap_or_else(|e| e.into_inner());
    if stager.is_none() {
        *stager = make_stager(host);
    }
    let Some(s) = stager.as_mut() else {
        give_back_staged(buffer, size);
        return None;
    };
    // SAFETY: a list whose last run the fence says is done, or a new one;
    // live buffers, the range inside both.
    let sent = unsafe {
        (|| -> windows::core::Result<u64> {
            let done = s.fence.GetCompletedValue();
            let (allocator, list) = match s.lists.front() {
                Some(&(value, ..)) if value <= done => {
                    let (_, allocator, list) = s.lists.pop_front().expect("looked at");
                    allocator.Reset()?;
                    list.Reset(&allocator, None)?;
                    (allocator, list)
                }
                _ => {
                    let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY)?;
                    let list: ID3D12GraphicsCommandList =
                        host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &allocator, None)?;
                    (allocator, list)
                }
            };
            list.CopyBufferRegion(&buffer, 0, &memory.buffer, 0, bytes);
            list.Close()?;
            s.queue.ExecuteCommandLists(&[Some(list.cast()?)]);
            s.sent += 1;
            s.queue.Signal(&s.fence, s.sent)?;
            s.lists.push_back((s.sent, allocator, list));
            Ok(s.sent)
        })()
    };
    match sent {
        Ok(value) => {
            STAGED_STATS[0].fetch_add(1, Ordering::Relaxed);
            STAGED_STATS[1].fetch_add(bytes, Ordering::Relaxed);
            Some(Staged { buffer, size, fence: s.fence.clone(), value })
        }
        Err(e) => {
            tracing::warn!(error = %e, "sends could not cross on the copy queue: read from the PC's memory");
            give_back_staged(buffer, size);
            None
        }
    }
}

fn give_back_staged(buffer: ID3D12Resource, size: u64) {
    let mut spare = STAGED_SPARE.lock().unwrap_or_else(|e| e.into_inner());
    spare.push((buffer, size));
    spare.sort_by_key(|b| std::cmp::Reverse(b.1));
    while spare.iter().map(|b| b.1).sum::<u64>() > STAGED_KEPT {
        spare.remove(0);
    }
}

/// Where a submission's sends crossed to ([`stage`]).
struct Staged {
    buffer: ID3D12Resource,
    size: u64,
    fence: ID3D12Fence,
    value: u64,
}

/// Memory a submission's sends come from, mapped.
pub(super) struct Memory {
    buffer: ID3D12Resource,
    data: usize,
    size: u64,
    /// With [`staged`]: the buffer in the card's memory they crossed into,
    /// and its size, given back with this.
    card: Option<(ID3D12Resource, u64)>,
}

// SAFETY: a D3D12 object (free-threaded) and its mapping, with one owner.
unsafe impl Send for Memory {}

/// What submissions that have run gave back.
static SPARE: Mutex<Vec<Memory>> = Mutex::new(Vec::new());

/// At most this much is kept (of the card's memory, with [`on_card`]).
fn kept() -> u64 {
    if on_card() { 256 << 20 } else { 768 << 20 }
}

/// Whether the memory lies in the card's memory, written by the CPU through
/// the bus (`VICTORY_SEND_BAR=1`): the copies on the card's drawing queue, which
/// nothing overlaps, then cross no bus. In a captured frame they took 5.4 ms of
/// the card's 30 (342 copies), and take 0.4 this way; but filling it takes the
/// submitting thread 8-9 ms a frame instead of 3 (73-93 MB, run card-3 against
/// card-1), so it is a loss while the card waits for that thread: off by
/// default.
fn on_card() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SEND_BAR").is_some_and(|v| v == "1"))
}

fn memory(host: &Host, size: u64) -> Option<Memory> {
    {
        let mut spare = SPARE.lock().unwrap_or_else(|e| e.into_inner());
        let fit = spare.iter().enumerate().filter(|(_, m)| m.size >= size).min_by_key(|(_, m)| m.size).map(|(i, _)| i);
        if let Some(i) = fit {
            return Some(spare.swap_remove(i));
        }
    }
    // By doubles, so that the next of about this size finds it: what
    // submissions send differs from frame to frame.
    let size = size.max(8 << 20).next_power_of_two();
    let mapped = if on_card() { host.mapped_card_buffer(size, false) } else { None };
    let (buffer, data) = match mapped {
        Some(made) => made,
        None => host.upload_buffer(size)?,
    };
    name(&buffer, || "bytes a submission sends up".into());
    Some(Memory {
        buffer,
        data: data as usize,
        size,
        card: None,
    })
}

/// The submission has run.
pub(super) fn give_back(mut memory: Memory) {
    if let Some((buffer, size)) = memory.card.take() {
        give_back_staged(buffer, size);
    }
    let mut spare = SPARE.lock().unwrap_or_else(|e| e.into_inner());
    spare.push(memory);
    spare.sort_by_key(|m| std::cmp::Reverse(m.size));
    while spare.iter().map(|m| m.size).sum::<u64>() > kept() {
        spare.remove(0);
    }
}

/// Since the last frame-rate line: bytes copied, runs copied, words stored,
/// microseconds of taking them out of the CPU sides.
pub(super) static STATS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

/// One copy's sends: ranges copied (offset in the copy, in the memory,
/// bytes), and its pairs (where in the memory, how many).
struct Copy {
    runs: Vec<(usize, u64, usize)>,
    pairs: (u64, u32),
}

/// Where a submission's bytes are taken to.
pub(super) struct Own {
    memory: Memory,
    copies: Vec<Copy>,
    staged: Option<Staged>,
}

/// Runs whose pairs are one piece of work.
const RUNS_AT_A_TIME: usize = 4096;

/// Takes what `dirty` sends up out of the CPU sides.
pub(super) fn take(host: &Host, dirty: &[(std::sync::Arc<Shadow>, Vec<(usize, usize)>)]) -> Option<Own> {
    let began = std::time::Instant::now();
    pass(host)?;
    // Runs of whole words of the copy: only those are pairs. (A byte beside
    // them in a word may be the card's.)
    let short = |&(a, b): &(usize, usize)| short(a, b - a);
    let mut at = 0u64;
    let mut copies = Vec::with_capacity(dirty.len());
    for (_, ranges) in dirty {
        let mut runs = Vec::new();
        for &(a, b) in ranges.iter().filter(|r| !short(r)) {
            runs.push((a, at, b - a));
            at += ((b - a) as u64).next_multiple_of(16);
        }
        let words: usize = ranges.iter().filter(|r| short(r)).map(|r| (r.1 - r.0) / 4).sum();
        copies.push(Copy { runs, pairs: (at, words as u32) });
        at += (words as u64 * 8).next_multiple_of(16);
    }
    if at == 0 {
        return None;
    }
    let memory = memory(host, at)?;
    let mut moves: Vec<(usize, usize, usize)> = Vec::new();
    let mut work: Vec<(usize, &[(usize, usize)], usize)> = Vec::new();
    for ((shadow, ranges), copy) in dirty.iter().zip(&copies) {
        let from = shadow.card_data() as usize;
        moves.extend(copy.runs.iter().map(|&(a, to, n)| (from + a, memory.data + to as usize, n)));
        // (80,000 runs of some words a frame: in pieces of work.)
        let mut to = memory.data + copy.pairs.0 as usize;
        for ranges in ranges.chunks(RUNS_AT_A_TIME) {
            let words: usize = ranges.iter().filter(|r| short(r)).map(|r| (r.1 - r.0) / 4).sum();
            if words > 0 {
                work.push((from, ranges, to));
                to += words * 8;
            }
        }
    }
    let one = |i: usize| {
        let (from, ranges, to) = work[i];
        let mut to = to as *mut [u32; 2];
        for &(a, b) in ranges.iter().filter(|r| short(r)) {
            for offset in (a..b).step_by(4) {
                // SAFETY: inside the copy's mapping (its CPU side, which
                // the thread that asked, and waits, alone writes in these
                // ranges) and inside the memory, which has room for every
                // pair, a piece of work's behind the last one's.
                unsafe {
                    let word = ((from + offset) as *const u32).read_unaligned();
                    to.write([offset as u32, word]);
                    to = to.add(1);
                }
            }
        }
    };
    crate::land::each_under(work.len(), &one);
    STATS[0].fetch_add(moves.iter().map(|m| m.2 as u64).sum(), Ordering::Relaxed);
    STATS[1].fetch_add(moves.len() as u64, Ordering::Relaxed);
    STATS[2].fetch_add(copies.iter().map(|c| u64::from(c.pairs.1)).sum(), Ordering::Relaxed);
    crate::shadow::copy_all(moves);
    let staged = if staged() { stage(host, &memory, at) } else { None };
    STATS[3].fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
    Some(Own { memory, copies, staged })
}

impl Own {
    /// Records the sends into `list`; the copies that `looked` says are in
    /// `COPY_DEST`, the others in the common state. Those with a "before" are
    /// left readable by compute shaders.
    ///
    /// # Safety
    /// An open list of ours, whose compute state is set anew behind this.
    pub(super) unsafe fn record(
        &self,
        host: &Host,
        list: &ID3D12GraphicsCommandList,
        dirty: &[(std::sync::Arc<Shadow>, Vec<(usize, usize)>)],
        looked: impl Fn(&Shadow) -> bool,
    ) {
        let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let write = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        let dest = D3D12_RESOURCE_STATE_COPY_DEST;
        // Where the bytes are read from: the card's own memory if they
        // crossed there first ([`staged`], at the same offsets).
        let source = self.staged.as_ref().map_or(&self.memory.buffer, |s| &s.buffer);
        let (mut first, mut last) = (Vec::new(), Vec::new());
        for ((shadow, _), copy) in dirty.iter().zip(&self.copies) {
            for &(a, from, n) in &copy.runs {
                // SAFETY: the caller's; live buffers, ranges inside them.
                unsafe { list.CopyBufferRegion(&shadow.buffer, a as u64, source, from, n as u64) };
            }
            let mut state = (looked(shadow) || !copy.runs.is_empty()).then_some(dest);
            if copy.pairs.1 > 0 {
                if let Some(was) = state {
                    first.push(transition(&shadow.buffer, was, write));
                }
                state = Some(write);
            }
            let hashed = shadow.card_sides().is_some_and(|(_, before, _)| before.is_some());
            if let Some(was) = state
                && hashed
                && (!copy.runs.is_empty() || copy.pairs.1 > 0)
            {
                last.push(transition(&shadow.buffer, was, read));
            }
        }
        // SAFETY: the caller's; live objects.
        unsafe {
            if !first.is_empty() {
                list.ResourceBarrier(&first);
            }
            if let Some(pass) = pass(host)
                && self.copies.iter().any(|c| c.pairs.1 > 0)
            {
                list.SetComputeRootSignature(&pass.root);
                list.SetPipelineState(&pass.pso);
                list.SetComputeRootShaderResourceView(1, source.GetGPUVirtualAddress());
                for ((shadow, _), copy) in dirty.iter().zip(&self.copies).filter(|(_, c)| c.pairs.1 > 0) {
                    list.SetComputeRootUnorderedAccessView(2, shadow.buffer.GetGPUVirtualAddress());
                    const MOST: u32 = 64 * D3D12_CS_DISPATCH_MAX_THREAD_GROUPS_PER_DIMENSION;
                    let (at, words) = copy.pairs;
                    let mut done = 0;
                    while done < words {
                        let n = (words - done).min(MOST);
                        let constants = [at as u32 + done * 8, n];
                        list.SetComputeRoot32BitConstants(0, 2, constants.as_ptr().cast(), 0);
                        list.Dispatch(n.div_ceil(64), 1, 1);
                        done += n;
                    }
                }
            }
            if !last.is_empty() {
                list.ResourceBarrier(&last);
            }
        }
    }

    /// Before the list [`Own::record`] recorded into goes to `queue`: if the
    /// sends crossed on the copy queue, `queue` waits until they are there.
    pub(super) fn wait_on(&self, queue: &ID3D12CommandQueue) -> windows::core::Result<()> {
        match &self.staged {
            // SAFETY: live queue and fence.
            Some(s) => unsafe { queue.Wait(&s.fence, s.value) },
            None => Ok(()),
        }
    }

    /// The memory, to be kept until the submission has run (with the buffer
    /// in the card's memory the sends crossed into).
    pub(super) fn memory(self) -> Memory {
        let mut memory = self.memory;
        memory.card = self.staged.map(|s| (s.buffer, s.size));
        memory
    }
}
