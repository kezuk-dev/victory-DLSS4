//! What the card's time goes to, by its own timestamps, in every build
//! (`VICTORY_CARD_PARTS=1`; off by default): a stamp between the lists of
//! each submission where the kind of list changes, so that the card's time
//! is told apart into the title's lists and ours (the card steps' list, the
//! preludes that send title bytes up and hash them, the compare after the
//! lists), and the time between submissions.
//!
//! Why: the card reads 99% busy at its top clock while drawing 69 W of its
//! 160 (series BD, 2026-12-10), and with a gigabyte of the title's windows in
//! its own memory it drew the same (series BE). Whether the time it is busy
//! is the title's commands or passes of ours is what this says.
//!
//! A stamp is a list of one `EndQuery`, made once; each submission takes a
//! block of them and ends with the block's resolve, also made once. A block
//! is read back once the card has resolved it, some submissions later.

use std::collections::VecDeque;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use super::Host;

/// The kinds of list, as [`Host::parts_stamped`] is told them.
pub(super) const OWN: u8 = 0;
pub(super) const PRELUDE: u8 = 1;
pub(super) const TITLE: u8 = 2;
pub(super) const CHECK: u8 = 3;
const KINDS: usize = 4;

/// Stamps a submission may take, and blocks of them in the air at most.
const BLOCK: usize = 128;
const BLOCKS: usize = 64;

pub(super) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CARD_PARTS").is_some_and(|v| v == "1"))
}

struct Parts {
    _allocator: ID3D12CommandAllocator,
    _heap: ID3D12QueryHeap,
    _back: ID3D12Resource,
    /// The mapped results, a word a stamp.
    data: usize,
    stamps: Vec<ID3D12CommandList>,
    resolves: Vec<ID3D12CommandList>,
    ticks_per_ms: f64,
    /// Blocks sent, oldest first: the block, and the kind of list after each
    /// of its stamps but the last.
    pending: VecDeque<(usize, Vec<u8>)>,
    next: usize,
    sums: Sums,
}

// SAFETY: free-threaded objects and a mapping only read behind a lock.
unsafe impl Send for Parts {}

#[derive(Default, Clone, Copy)]
struct Sums {
    /// Ticks by kind of list, ticks between submissions, submissions read,
    /// submissions not stamped (too many kinds in turn, or every block in the
    /// air).
    kind: [u64; KINDS],
    between: u64,
    read: u64,
    skipped: u64,
    /// The last read submission's last stamp.
    last: u64,
}

static PARTS: Mutex<Option<Option<Parts>>> = Mutex::new(None);

impl Parts {
    /// The blocks the card has resolved, added up and made ready again.
    fn collect(&mut self) {
        while let Some((block, kinds)) = self.pending.front() {
            let block = *block;
            // SAFETY: inside the mapping; the card writes whole words.
            let at = unsafe { (self.data as *mut u64).add(block * BLOCK) };
            let n = kinds.len() + 1;
            // SAFETY: as above; `n` is at most [`BLOCK`].
            let last = unsafe { at.add(n - 1).read_volatile() };
            if last == 0 {
                break;
            }
            // SAFETY: as above.
            let t: Vec<u64> = (0..n).map(|i| unsafe { at.add(i).read_volatile() }).collect();
            for (i, &kind) in kinds.iter().enumerate() {
                self.sums.kind[usize::from(kind)] += t[i + 1].saturating_sub(t[i]);
            }
            if self.sums.last != 0 && t[0] > self.sums.last {
                self.sums.between += t[0] - self.sums.last;
            }
            self.sums.last = t[n - 1].max(self.sums.last);
            self.sums.read += 1;
            // SAFETY: as above; the whole block, which its resolve wrote.
            unsafe { std::ptr::write_bytes(at, 0, BLOCK) };
            self.pending.pop_front();
        }
    }
}

impl Host {
    /// `lists` of a submission about to be sent, of the kinds `kinds`, with
    /// `cuts` the lists at which a call of its own begins: the lists with the
    /// stamps among them and the cuts moved with them, or `None` (not asked
    /// for, or this one not stamped).
    pub(super) fn parts_stamped(
        &self,
        lists: &[Option<ID3D12CommandList>],
        kinds: &[u8],
        cuts: &[usize],
    ) -> Option<(Vec<Option<ID3D12CommandList>>, Vec<usize>)> {
        if !on() || lists.len() != kinds.len() || lists.is_empty() {
            return None;
        }
        let mut made = PARTS.lock().unwrap_or_else(|e| e.into_inner());
        let parts = made
            .get_or_insert_with(|| {
                self.make_parts()
                    .inspect_err(|e| tracing::warn!(error = %e, "no stamps between the lists of submissions"))
                    .ok()
            })
            .as_mut()?;
        parts.collect();
        // A stamp where the kind changes, and one behind the last list.
        let changes = (0..kinds.len()).filter(|&i| i == 0 || kinds[i] != kinds[i - 1]).count();
        if changes + 1 > BLOCK || parts.pending.len() >= BLOCKS {
            parts.sums.skipped += 1;
            return None;
        }
        let block = parts.next;
        parts.next = (block + 1) % BLOCKS;
        let mut out = Vec::with_capacity(lists.len() + changes + 2);
        let mut starts = Vec::with_capacity(lists.len());
        let mut after = Vec::with_capacity(changes);
        let mut stamp = 0;
        for (i, list) in lists.iter().enumerate() {
            starts.push(out.len());
            if i == 0 || kinds[i] != kinds[i - 1] {
                out.push(Some(parts.stamps[block * BLOCK + stamp].clone()));
                after.push(kinds[i]);
                stamp += 1;
            }
            out.push(list.clone());
        }
        out.push(Some(parts.stamps[block * BLOCK + stamp].clone()));
        out.push(Some(parts.resolves[block].clone()));
        parts.pending.push_back((block, after));
        let cuts = cuts.iter().map(|&c| starts.get(c).copied().unwrap_or(out.len())).collect();
        Some((out, cuts))
    }

    fn make_parts(&self) -> windows::core::Result<Parts> {
        let device = &self.device;
        let count = (BLOCK * BLOCKS) as u32;
        // SAFETY: plain object creation; lists of one allocator recorded one
        // after the other; the first is sent at once, under the submission
        // lock its caller holds.
        unsafe {
            let mut heap: Option<ID3D12QueryHeap> = None;
            device.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: count,
                    NodeMask: 0,
                },
                &mut heap,
            )?;
            let heap = heap.ok_or_else(windows::core::Error::empty)?;
            let back = self.read_back_buffer(8 * u64::from(count)).ok_or_else(windows::core::Error::empty)?;
            let mut data = std::ptr::null_mut();
            back.Map(0, None, Some(&mut data))?;
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let list = |record: &dyn Fn(&ID3D12GraphicsCommandList)| -> windows::core::Result<ID3D12CommandList> {
                let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
                record(&list);
                list.Close()?;
                list.cast()
            };
            // Every query ended once, so that a block's resolve never reads
            // one that never was; then the results start at 0.
            let first = list(&|l| (0..count).for_each(|i| l.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, i)))?;
            self.queue.ExecuteCommandLists(&[Some(first)]);
            std::ptr::write_bytes(data.cast::<u8>(), 0, 8 * count as usize);
            let stamps = (0..count)
                .map(|i| list(&|l| l.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, i)))
                .collect::<windows::core::Result<Vec<_>>>()?;
            let resolves = (0..BLOCKS as u32)
                .map(|b| {
                    list(&|l| {
                        let from = b * BLOCK as u32;
                        l.ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, from, BLOCK as u32, &back, u64::from(from) * 8);
                    })
                })
                .collect::<windows::core::Result<Vec<_>>>()?;
            tracing::info!(stamps = count, "the card's time is stamped between kinds of list (VICTORY_CARD_PARTS=1)");
            Ok(Parts {
                _allocator: allocator,
                _heap: heap,
                _back: back,
                data: data as usize,
                stamps,
                resolves,
                ticks_per_ms: self.queue.GetTimestampFrequency()? as f64 / 1000.0,
                pending: VecDeque::new(),
                next: 0,
                sums: Sums::default(),
            })
        }
    }
}

/// For the frame-rate line: the card's time per frame by kind of list, of
/// the submissions read since the last one.
pub(super) fn line(frames: f64) {
    let mut made = PARTS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(parts)) = made.as_mut() else {
        return;
    };
    parts.collect();
    let last = parts.sums.last;
    let s = std::mem::replace(&mut parts.sums, Sums { last, ..Sums::default() });
    let ms = |ticks: u64| ticks as f64 / parts.ticks_per_ms / frames;
    tracing::info!(
        "the card's time per frame by kind of list (VICTORY_CARD_PARTS=1): the title's lists {:.1} ms, our preludes \
         (title bytes sent up, hashed) {:.1} ms, our compares after the lists {:.1} ms, our card steps' lists {:.1} ms, \
         between submissions {:.1} ms; {:.1} submissions read, {:.1} not stamped",
        ms(s.kind[usize::from(TITLE)]),
        ms(s.kind[usize::from(PRELUDE)]),
        ms(s.kind[usize::from(CHECK)]),
        ms(s.kind[usize::from(OWN)]),
        ms(s.between),
        s.read as f64 / frames,
        s.skipped as f64 / frames,
    );
}
