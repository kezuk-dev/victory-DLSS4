//! The title's buffer copies, done on the card at their place in the list
//! (`VICTORY_COPIES_IN_PLACE`, on by default; `0`: all at submission, on the
//! CPU, as before).
//!
//! A buffer copy was done in title memory when its list was submitted, before
//! any draw of the submission ran, and the host copies refreshed after it.
//! That is another order than the list's: draws ahead of the copy read what
//! it put; of two copies to the same bytes with a draw behind each, both
//! draws read the second; a source that a dispatch of the same submission
//! writes first was read as it was before it; and a destination the
//! submissions in the air still read changed under them (where its host copy
//! has one side only, `crate::shadow::card_all`).
//!
//! Now the list copies, in the destination's host copy: out of the source's
//! host copy where shaders write that one, else out of upload memory of the
//! list that takes the source's bytes when the list is submitted (a source
//! shaders never wrote is the title's CPU's, or a copy's put there earlier in
//! the submission). What is written there is a shader's write from then on:
//! the bytes are declared, and what the card made of them is put into title
//! memory before the title is told of the submission.
//!
//! Title memory takes the copy at submission as well, as it did: fills of
//! upload memory, textures and host copies that lie over the same bytes read
//! it there. The reference of the destination's host copy takes the same
//! bytes ([`Shadow::placed_copy`]), so what the landing finds is what the card
//! made of them afterwards (a counter copied to zero and counted up; a source
//! that a shader wrote in between), and nothing is sent up over it. Where
//! flights in the air may write the source or the destination this is left to
//! the landing: what they wrote is not in title memory yet, and what they
//! will put there must not stand over this copy's bytes. If a step of the
//! submission reads the destination on the CPU, it waits for them instead
//! ([`Placed::waits`]).
//!
//! Copies to memory that has no host copy yet are done as before: nothing on
//! the card has read or written it. So are those of more than 8 MiB out of
//! memory shaders do not write (streaming).

use super::*;
use crate::shadow::Shadow;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_COPIES_IN_PLACE").is_none_or(|v| v != "0"))
}

/// The most bytes copied out of memory shaders do not write.
const MOST: usize = 8 << 20;

/// Since the last frame-rate line: copies at their place, their bytes, those
/// out of a host copy, and texture copies out of one.
pub(super) static STATS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

/// What the CPU does at submission for a copy at its place in a list.
pub(super) struct Placed {
    pub(super) dst: usize,
    pub(super) src: usize,
    pub(super) len: usize,
    /// The destination's host copy.
    pub(super) shadow: std::sync::Arc<Shadow>,
    /// Upload memory the list copies from, to be given the source's bytes.
    from: Option<usize>,
}

impl Placed {
    /// Whether flights that write `written` are waited for.
    pub(super) fn waits(&self, written: &[(usize, usize)]) -> Waits {
        let source = touches(written, self.src, self.src + self.len);
        if source && self.from.is_some() {
            return Waits::Yes;
        }
        match source || touches(written, self.dst, self.dst + self.len) {
            true => Waits::ForReaders,
            false => Waits::No,
        }
    }

    /// At submission, in the order of the steps: the list's upload memory
    /// takes the source's bytes and, if `free` (no flight in the air may write
    /// source or destination), title memory at the destination does. Gives
    /// the bytes if it took them.
    pub(super) fn prepare(&self, free: bool) -> Option<Vec<u8>> {
        if !free && self.from.is_none() {
            return None;
        }
        let mut bytes = vec![0u8; self.len];
        // (What is not there reads as zeros, as any copy's source.)
        copy_mapped(bytes.as_mut_ptr(), self.src as *const u8, self.len, false);
        if let Some(to) = self.from {
            // SAFETY: the list's own upload memory of that many bytes.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), to as *mut u8, self.len) };
        }
        if !free {
            return None;
        }
        copy_mapped(self.dst as *mut u8, bytes.as_ptr(), self.len, true);
        crate::watch::wrote(self.dst, self.len);
        // Title memory that is not all there was left alone.
        let mut there = vec![0u8; self.len];
        (read_into(self.dst as *const u8, &mut there) && there == bytes).then_some(bytes)
    }
}

/// Whether a copy waits for flights before its submission is prepared: not;
/// yes, as it takes a source on the CPU that they may write; or only if
/// another step of the submission reads its destination on the CPU.
pub(super) enum Waits {
    No,
    ForReaders,
    Yes,
}

/// Whether only the steps after a copy at its place that waits for readers
/// ([`Waits::ForReaders`]) count as reading its destination
/// (`VICTORY_PLACED_ORDER=1`; off unless asked for).
///
/// A step before the copy reads the bytes as they were before it, which is
/// what the list's order asks; whether flights write what it reads it looks
/// at itself ([`super::blocked_by`]). Host-only steps have no such look, and
/// count as before wherever they are.
///
/// Why: in the heavy scene of series AU the whole line was waited for 0.7
/// times a frame, some 20 ms each, for title memory read where such a copy
/// writes; never in the light one.
pub(super) fn ordered() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_PLACED_ORDER").is_some_and(|v| v == "1"))
}

/// Whether `ranges` and `[from, to)` meet (`ranges` in no order).
fn meets(ranges: &[(usize, usize)], from: usize, to: usize) -> bool {
    ranges.iter().any(|&(a, b)| a < to && from < b)
}

/// Whether `step` (the `i`th of its list, `forwarded` its list's) reads one of
/// `ranges` on the CPU, as [`read_by`] has it.
pub(super) fn reads(step: &Step, forwarded: &[(usize, usize)], i: usize, ranges: &[(usize, usize)]) -> bool {
    match step {
        &Step::Copy(_, src, len) => meets(ranges, src, src + len),
        &Step::Fill(_, src, len, _) => {
            let src = forwarded_at(forwarded, i).unwrap_or(src);
            meets(ranges, src, src + len)
        }
        Step::Texture(staging) => {
            let (at, len) = staging.memory();
            meets(ranges, at, at + len)
        }
        &Step::Plane((at, len), _) => meets(ranges, at, at.saturating_add(len)),
        Step::Host(_, (from, to)) => meets(ranges, *from, *to),
        Step::Placed(p) => p.from.is_some() && meets(ranges, p.src, p.src + p.len),
        _ => false,
    }
}

/// Diagnostics: what `step` is and reads, for the blame of a wait
/// [`reads`] found, after the copy.
#[cfg(feature = "diagnostics")]
pub(super) fn reader_after(step: &Step, forwarded: &[(usize, usize)], i: usize) -> (&'static str, usize, usize) {
    match step {
        &Step::Copy(_, src, len) => ("what a buffer copy at its place writes, read after it by a buffer copy's source", src, len),
        &Step::Fill(_, src, len, _) => {
            ("what a buffer copy at its place writes, read after it by a fill of upload memory", forwarded_at(forwarded, i).unwrap_or(src), len)
        }
        Step::Texture(staging) => {
            let (at, len) = staging.memory();
            ("what a buffer copy at its place writes, read after it by a texture's staging", at, len)
        }
        &Step::Plane((at, len), _) => ("what a buffer copy at its place writes, read after it by a movie plane", at, len),
        Step::Host(_, (from, to)) => ("what a buffer copy at its place writes, read after it by a host-only step", *from, to - from),
        Step::Placed(p) => ("what a buffer copy at its place writes, read after it by a placed copy's source", p.src, p.len),
        _ => ("what a buffer copy at its place writes, read after it", 0, 0),
    }
}

/// Whether a host-only step of `runs` reads one of `ranges`.
pub(super) fn host_read_by(runs: &[&HostList], ranges: &[(usize, usize)]) -> bool {
    runs.iter().any(|list| {
        list.deferred().copies.iter().any(|step| matches!(step, Step::Host(_, (from, to)) if meets(ranges, *from, *to)))
    })
}

/// Whether a step of `runs` reads one of `ranges` on the CPU.
pub(super) fn read_by(runs: &[&HostList], mut ranges: Vec<(usize, usize)>) -> bool {
    join_ranges(&mut ranges, []);
    // (A fill [`forwarded`] reads the copy's source, not these bytes.)
    let forwards = forwarded_runs(runs);
    runs.iter().zip(&forwards).any(|(list, forwarded)| {
        let deferred = list.deferred();
        deferred.copies.iter().enumerate().any(|(i, step)| match step {
            &Step::Copy(_, src, len) => touches(&ranges, src, src + len),
            &Step::Fill(_, src, len, _) => {
                let src = forwarded_at(forwarded, i).unwrap_or(src);
                touches(&ranges, src, src + len)
            }
            Step::Texture(staging) => {
                let (at, len) = staging.memory();
                touches(&ranges, at, at + len)
            }
            &Step::Plane((at, len), _) => touches(&ranges, at, at.saturating_add(len)),
            Step::Host(_, (from, to)) => touches(&ranges, *from, *to),
            Step::Placed(p) => p.from.is_some() && touches(&ranges, p.src, p.src + p.len),
            _ => false,
        })
    })
}

/// Diagnostics: the first step of `runs` that reads one of `ranges` on the
/// CPU ([`read_by`]), as a kind for the frame line's blame and the bytes it
/// reads (address, length).
#[cfg(feature = "diagnostics")]
pub(super) fn reader(runs: &[&HostList], mut ranges: Vec<(usize, usize)>) -> Option<(&'static str, usize, usize)> {
    join_ranges(&mut ranges, []);
    let forwards = forwarded_runs(runs);
    runs.iter().zip(&forwards).find_map(|(list, forwarded)| {
        let deferred = list.deferred();
        deferred.copies.iter().enumerate().find_map(|(i, step)| match step {
            &Step::Copy(_, src, len) => touches(&ranges, src, src + len)
                .then_some(("what a buffer copy at its place writes, read by a later buffer copy's source", src, len)),
            &Step::Fill(_, src, len, _) => {
                let src = forwarded_at(forwarded, i).unwrap_or(src);
                touches(&ranges, src, src + len)
                    .then_some(("what a buffer copy at its place writes, read by a later fill of upload memory", src, len))
            }
            Step::Texture(staging) => {
                let (at, len) = staging.memory();
                touches(&ranges, at, at + len)
                    .then_some(("what a buffer copy at its place writes, read by a later texture's staging", at, len))
            }
            &Step::Plane((at, len), _) => touches(&ranges, at, at.saturating_add(len))
                .then_some(("what a buffer copy at its place writes, read by a later movie plane", at, len)),
            Step::Host(_, (from, to)) => touches(&ranges, *from, *to)
                .then_some(("what a buffer copy at its place writes, read by a later host-only step", *from, to - from)),
            Step::Placed(p) => (p.from.is_some() && touches(&ranges, p.src, p.src + p.len))
                .then_some(("what a buffer copy at its place writes, read by a later placed copy's source", p.src, p.len)),
            _ => None,
        })
    })
}

/// Everything recorded so far is done, and seen, before what follows.
///
/// # Safety
/// An open list.
unsafe fn wait_for_all(host: &Host, list: &ID3D12GraphicsCommandList) {
    static ENHANCED: OnceLock<bool> = OnceLock::new();
    let enhanced = *ENHANCED.get_or_init(|| {
        let mut o = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
        // SAFETY: a feature structure of its size.
        let known = unsafe {
            host.device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS12,
                (&raw mut o).cast(),
                size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS12>() as u32,
            )
        };
        known.is_ok() && o.EnhancedBarriersSupported.as_bool()
    });
    // SAFETY: the caller's.
    unsafe {
        if enhanced && let Ok(list) = list.cast::<ID3D12GraphicsCommandList7>() {
            let all = [D3D12_GLOBAL_BARRIER {
                SyncBefore: D3D12_BARRIER_SYNC_ALL,
                SyncAfter: D3D12_BARRIER_SYNC_ALL,
                AccessBefore: D3D12_BARRIER_ACCESS_COMMON,
                AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
            }];
            list.Barrier(&[D3D12_BARRIER_GROUP {
                Type: D3D12_BARRIER_TYPE_GLOBAL,
                NumBarriers: 1,
                Anonymous: D3D12_BARRIER_GROUP_0 {
                    pGlobalBarriers: all.as_ptr(),
                },
            }]);
            return;
        }
        let alias = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Aliasing: std::mem::ManuallyDrop::new(D3D12_RESOURCE_ALIASING_BARRIER {
                    pResourceBefore: std::mem::ManuallyDrop::new(None),
                    pResourceAfter: std::mem::ManuallyDrop::new(None),
                }),
            },
        };
        let uav = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                    pResource: std::mem::ManuallyDrop::new(None),
                }),
            },
        };
        list.ResourceBarrier(&[alias, uav]);
    }
}

/// The host copy of `[src, src + len)` if shaders write it: what it holds at
/// a place in a list is not what title memory holds at submission.
fn shaders_own(src: usize, len: usize) -> Option<std::sync::Arc<Shadow>> {
    crate::shadow::peek(src as u64, len as u64).filter(|s| s.written() && !s.in_place())
}

impl HostList {
    /// Copies `len` bytes of title memory at `src` to `dst`, at this place of
    /// the list (see the file). `false` if it is to be done at submission.
    pub(crate) fn place_copy(&self, dst: usize, src: usize, len: usize) -> bool {
        if !on() {
            return false;
        }
        let Some(host) = host() else {
            return false;
        };
        let Some(to) = crate::shadow::peek(dst as u64, len as u64).filter(|s| !s.in_place()) else {
            return false;
        };
        let own = shaders_own(src, len);
        let scratch = match &own {
            Some(_) => None,
            None if len <= MOST => match self.scratch_at(len as u64) {
                Some(scratch) => Some(scratch),
                None => return false,
            },
            None => return false,
        };
        let at = to.offset(dst as u64);
        // What the title's CPU wrote around and under it so far goes first.
        to.refresh(self, dst as u64, len as u64);
        // SAFETY (both): an open list; live buffers (the list holds the
        // copies and its scratch memory), ranges inside them.
        unsafe { wait_for_all(host, &self.list) };
        match (&own, &scratch) {
            (Some(from), _) => {
                from.refresh(self, src as u64, len as u64);
                let offset = from.offset(src as u64);
                if from.buffer.as_raw() == to.buffer.as_raw() {
                    let Some(between) = self.between(host, len as u64) else {
                        return false;
                    };
                    unsafe {
                        self.list.CopyBufferRegion(&between, 0, &from.buffer, offset, len as u64);
                        self.list.ResourceBarrier(&[transition(&between, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                        wait_for_all(host, &self.list);
                        self.list.CopyBufferRegion(&to.buffer, at, &between, 0, len as u64);
                    }
                } else {
                    unsafe { self.list.CopyBufferRegion(&to.buffer, at, &from.buffer, offset, len as u64) };
                }
                STATS[2].fetch_add(1, Ordering::Relaxed);
            }
            (None, Some((from, offset, _))) => unsafe {
                self.list.CopyBufferRegion(&to.buffer, at, from, *offset, len as u64);
            },
            (None, None) => return false,
        }
        unsafe { wait_for_all(host, &self.list) };
        STATS[0].fetch_add(1, Ordering::Relaxed);
        STATS[1].fetch_add(len as u64, Ordering::Relaxed);
        to.gpu_writes(self, dst as u64, len as u64);
        let mut deferred = self.deferred();
        deferred.copies.push(Step::Placed(Placed {
            dst,
            src,
            len,
            shadow: to,
            from: scratch.map(|s| s.2 as usize),
        }));
        deferred.title_written();
        self.changed_something();
        true
    }

    /// For a copy of `[src, src + len)` into a texture: a buffer (readable by
    /// copies) that holds what shaders wrote there, at this place of the list.
    /// `None` where shaders do not write it.
    pub(crate) fn place_source(&self, src: usize, len: usize) -> Option<ID3D12Resource> {
        if !on() {
            return None;
        }
        let host = host()?;
        let from = shaders_own(src, len)?;
        let between = self.between(host, len as u64)?;
        from.refresh(self, src as u64, len as u64);
        STATS[3].fetch_add(1, Ordering::Relaxed);
        // SAFETY: an open list; live buffers, ranges inside them.
        unsafe {
            wait_for_all(host, &self.list);
            self.list.CopyBufferRegion(&between, 0, &from.buffer, from.offset(src as u64), len as u64);
            self.list.ResourceBarrier(&[transition(&between, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            wait_for_all(host, &self.list);
        }
        Some(between)
    }

    /// A buffer on the card for this recording alone.
    fn between(&self, host: &Host, len: u64) -> Option<ID3D12Resource> {
        let buffer = host.uav_buffer(len.next_multiple_of(1 << 16))?;
        name(&buffer, || "bytes between copies".into());
        self.keep(&buffer);
        Some(buffer)
    }
}

/// Whether a fill that reads only bytes a copy at its place earlier in its
/// list writes reads the copy's source instead ([`forwarded`];
/// `VICTORY_PLACED_FORWARD=0`: it reads the destination, and waits for the
/// flights that write it, as before).
///
/// The title copies a few hundred bytes a frame into its ring of constants,
/// out of memory a shader wrote, and the draw behind the copy reads them.
/// When the frame before's flight that did the same was still in the air,
/// the fill was refused on the card as behind the copy, and the submission
/// stood 40 ms until every flight had landed (run M12: 0.3 times a frame,
/// 11.8 ms a frame). After that wait title memory at the destination took
/// the source's bytes, which the fill then read: the source is what it read
/// all along.
pub(super) fn forward() -> bool {
    crate::toggled!("VICTORY_PLACED_FORWARD")
}

/// What [`forward_plan`] knows of a step.
#[derive(Clone, Copy, Debug)]
pub(super) enum Item {
    Placed { dst: usize, src: usize, len: usize },
    Fill { src: usize, len: usize },
    /// Title memory written on the CPU, or by shaders.
    Write { from: usize, to: usize },
    /// Anything, anywhere.
    Any,
    Other,
}

/// By step (in order), the address a fill reads instead of its own: in the
/// source of the last copy at its place before it whose destination holds
/// all the fill reads, when nothing between them writes that destination or
/// the source, and nothing of the list wrote the source before the copy
/// (what the card copies is not what title memory holds then).
pub(super) fn forward_plan(items: impl Iterator<Item = Item>) -> Vec<(usize, usize)> {
    let meet = |a: usize, b: usize, c: usize, d: usize| a < d && c < b;
    // (dst, len, src) of copies whose bytes stand; what was written so far.
    let mut standing: Vec<(usize, usize, usize)> = Vec::new();
    let mut written: Vec<(usize, usize)> = Vec::new();
    let mut out = Vec::new();
    for (i, item) in items.enumerate() {
        match item {
            Item::Placed { dst, src, len } => {
                standing.retain(|&(d, l, s)| !meet(d, d + l, dst, dst + len) && !meet(s, s + l, dst, dst + len));
                if !written.iter().any(|&(f, t)| meet(f, t, src, src + len)) {
                    standing.push((dst, len, src));
                }
            }
            Item::Fill { src, len } => {
                if let Some(&(d, _, s)) = standing.iter().rev().find(|&&(d, l, _)| d <= src && src + len <= d + l) {
                    out.push((i, s + (src - d)));
                }
            }
            Item::Write { from, to } => {
                standing.retain(|&(d, l, s)| !meet(d, d + l, from, to) && !meet(s, s + l, from, to));
                written.push((from, to));
            }
            Item::Any => {
                standing.clear();
                written.push((0, usize::MAX));
            }
            Item::Other => {}
        }
    }
    out
}

/// [`forward_plan`] for a list's steps; empty when the switch is off or the
/// list has no copy at its place.
pub(super) fn forwarded(steps: &[Step]) -> Vec<(usize, usize)> {
    if !forward() || !steps.iter().any(|s| matches!(s, Step::Placed(_))) {
        return Vec::new();
    }
    forward_plan(steps.iter().map(item))
}

/// What [`forward_plan`] knows of a step.
fn item(step: &Step) -> Item {
    match step {
        Step::Placed(p) => Item::Placed { dst: p.dst, src: p.src, len: p.len },
        &Step::Fill(_, src, len, _) => Item::Fill { src, len },
        &Step::Copy(dst, _, len) => Item::Write { from: dst, to: dst + len },
        &Step::GpuWrite(_, address, len) => Item::Write { from: address, to: address + len },
        Step::Run(_) => Item::Any,
        _ => Item::Other,
    }
}

/// Whether a fill reads the source of a copy at its place in an earlier list
/// of the same submission too, not only in its own list
/// (`VICTORY_PLACED_FORWARD_LISTS=1`; off by default).
///
/// Run P1 (2026-12-08, diag): the submitting thread waited 6-12 ms a frame,
/// 0.9 times a frame, for "what a buffer copy at its place writes, read by a
/// later fill of upload memory" (`place::read_by`), while the card's steps
/// counted nothing done or refused. The fill reads the copy's destination in a
/// later list than the copy's, where [`forwarded`] (one list at a time) does
/// not see it. After the wait the fill read title memory at the destination,
/// which the copy had just been given on the CPU (`Placed::prepare` with
/// nothing in the air): the source's bytes, as without it.
pub(super) fn across_lists() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_PLACED_FORWARD_LISTS").is_some_and(|v| v == "1"))
}

/// [`forwarded`] for each of a submission's lists, in their order: with
/// [`across_lists`], planned over the steps of all of them, in order (a list's
/// steps are done after the earlier lists', on the CPU and on the card).
pub(super) fn forwarded_runs(runs: &[&HostList]) -> Vec<Vec<(usize, usize)>> {
    if !across_lists() || runs.len() < 2 {
        return runs.iter().map(|list| forwarded(&list.deferred().copies)).collect();
    }
    let mut out = vec![Vec::new(); runs.len()];
    if !forward() {
        return out;
    }
    // Where each list's steps begin among all of them.
    let mut starts = Vec::with_capacity(runs.len());
    let mut items = Vec::new();
    let mut placed = false;
    for list in runs {
        let deferred = list.deferred();
        starts.push(items.len());
        for step in deferred.copies.iter() {
            placed |= matches!(step, Step::Placed(_));
            items.push(item(step));
        }
    }
    if !placed {
        return out;
    }
    split_plan(forward_plan(items.into_iter()), &starts, &mut out);
    out
}

/// A plan over several lists' steps ([`forward_plan`], by place among all of
/// them, in order) by list: `starts` says where each list's steps begin.
fn split_plan(plan: Vec<(usize, usize)>, starts: &[usize], out: &mut [Vec<(usize, usize)>]) {
    for (at, src) in plan {
        // (An empty list starts where the next one does: the last of equal
        // starts is the list that holds the step.)
        let k = starts.partition_point(|&s| s <= at) - 1;
        out[k].push((at - starts[k], src));
    }
}

/// The address step `i` reads instead of its own ([`forwarded`]).
pub(super) fn forwarded_at(forwarded: &[(usize, usize)], i: usize) -> Option<usize> {
    forwarded.binary_search_by_key(&i, |&(at, _)| at).ok().map(|k| forwarded[k].1)
}

#[cfg(test)]
mod tests {

    use super::{Item, forward_plan, split_plan};

    fn plan(items: &[Item]) -> Vec<(usize, usize)> {
        forward_plan(items.iter().copied())
    }

    #[test]
    fn a_plan_over_lists_goes_back_to_each_list() {
        // List 0: the copy (steps 0-1); list 1 empty; list 2: the fill at its place 1.
        let placed = Item::Placed { dst: 100, src: 500, len: 16 };
        let all = [placed, Item::Other, Item::Other, Item::Fill { src: 104, len: 8 }];
        let starts = [0, 2, 2];
        let mut out = vec![Vec::new(); 3];
        split_plan(plan(&all), &starts, &mut out);
        assert_eq!(out, [vec![], vec![], vec![(1, 504)]]);
        // A fill in the copy's own list stays there.
        let mut out = vec![Vec::new(); 2];
        split_plan(plan(&[placed, Item::Fill { src: 100, len: 4 }, Item::Other]), &[0, 2], &mut out);
        assert_eq!(out, [vec![(1, 500)], vec![]]);
        // A write to the destination in a list between: not forwarded.
        let between = [placed, Item::Write { from: 100, to: 101 }, Item::Fill { src: 100, len: 4 }];
        let mut out = vec![Vec::new(); 3];
        split_plan(plan(&between), &[0, 1, 2], &mut out);
        assert!(out.iter().all(Vec::is_empty));
    }

    #[test]
    fn a_fill_behind_a_copy_at_its_place_reads_the_source() {
        let placed = Item::Placed { dst: 100, src: 500, len: 16 };
        assert_eq!(plan(&[placed, Item::Other, Item::Fill { src: 104, len: 8 }]), [(2, 504)]);
        // All of what it reads, or nothing.
        assert!(plan(&[placed, Item::Fill { src: 110, len: 8 }]).is_empty());
        // Ahead of the copy: its own bytes.
        assert!(plan(&[Item::Fill { src: 100, len: 16 }, placed]).is_empty());
    }

    #[test]
    fn what_is_written_between_stops_it() {
        let placed = Item::Placed { dst: 100, src: 500, len: 16 };
        let fill = Item::Fill { src: 100, len: 16 };
        assert!(plan(&[placed, Item::Write { from: 108, to: 109 }, fill]).is_empty());
        assert!(plan(&[placed, Item::Write { from: 510, to: 600 }, fill]).is_empty());
        assert!(plan(&[placed, Item::Any, fill]).is_empty());
        assert_eq!(plan(&[placed, Item::Write { from: 116, to: 200 }, fill]), [(2, 500)]);
        // A source written before the copy: what the card copies is not title memory's.
        assert!(plan(&[Item::Write { from: 504, to: 505 }, placed, fill]).is_empty());
    }

    #[test]
    fn the_last_copy_to_the_bytes_is_the_one() {
        let first = Item::Placed { dst: 100, src: 500, len: 16 };
        let second = Item::Placed { dst: 96, src: 900, len: 32 };
        assert_eq!(plan(&[first, second, Item::Fill { src: 100, len: 16 }]), [(2, 904)]);
    }
    /// What copies with two sides cost to make (ignored: a measurement for
    /// `VICTORY_CARD_ALL`): buffers of 64 KiB on the card and in the PC's
    /// memory.
    #[test]
    #[ignore]
    fn small_buffers_cost() {
        let Some(host) = super::host() else {
            return;
        };
        const N: usize = 1000;
        let used = || host.video_memory().map_or(0, |m| m[1] >> 20);
        let before = used();
        let t = std::time::Instant::now();
        let card: Vec<_> = (0..N).map(|_| host.uav_buffer(1 << 16)).collect();
        let card_us = t.elapsed().as_micros() as f64 / N as f64;
        let after = used();
        let t = std::time::Instant::now();
        let pc: Vec<_> = (0..N).map(|_| host.shared_buffer(1 << 16)).collect();
        let pc_us = t.elapsed().as_micros() as f64 / N as f64;
        println!(
            "{N} buffers of 64 KiB: on the card {card_us:.0} us each, {} MB of its memory; in the PC's memory {pc_us:.0} us each",
            after.saturating_sub(before)
        );
        drop((card, pc));
    }
}
