//! Our swap chain's present with frame generation on a thread of its own
//! (`VICTORY_PRESENT_THREAD=1`, VIctory-Fusion; off unless set).
//!
//! With DLSS Frame Generation, Streamline's `Present` paces the frame it
//! generates between two the title renders, and returns about half a frame
//! later: on an RTX 4060 Ti (2026-11-27, Series S, 2x) the call took 34 to 40
//! ms of a 71 ms frame, 14 frames rendered a second and 28 shown. It was made
//! by the thread that prepares and sends every submission
//! (`queue::behind`), the frame's limit, so a frame took the preparing plus
//! half a frame, and frame generation halved the frames rendered.
//!
//! Here that thread records the copy into the back buffer as before and
//! sends it, then hands the present to a thread of ours and goes on with
//! the next frame's submissions. It waits for that present at the next one
//! only (the back buffer index moves at a `Present`).
//!
//! What frame generation reads must hold until Streamline has put its work
//! for the frame on the queue, and the next frame's lists may now go on the
//! queue before that: the depth and the motion vectors, which the title
//! writes every frame, are copied into textures of ours (two pairs, a pair a
//! frame in turn) in the list that fills the back buffer, and those are
//! tagged. The planes the title presents and the copies of the colour
//! without the interface (two, in turn) are not written again before the
//! frame after next, whose lists go on the queue after this present has
//! returned.

use std::sync::atomic::{AtomicU64, Ordering::*};
use std::sync::{Condvar, Mutex, OnceLock, mpsc};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;

use super::{COPY_DEST, Captured, Planes, Source, lock};

/// `VICTORY_PRESENT_THREAD=1`: presents with frame generation are made by a
/// thread of ours.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("VICTORY_PRESENT_THREAD").is_some_and(|v| v == "1");
        if on {
            tracing::info!("presents with frame generation are made by a thread of their own (VICTORY_PRESENT_THREAD=1)");
        }
        on
    })
}

/// Our copies of what frame generation reads: depth and motion vectors, for
/// frames in turn (`[pair * 2 + kind]`), each with the shape it was made for.
type Shape = (u64, u32, i32, i32, u16, u16, u32);
static COPIES: Mutex<[Option<(Shape, ID3D12Resource)>; 4]> = Mutex::new([None, None, None, None]);

fn shape(desc: &D3D12_RESOURCE_DESC) -> Shape {
    (desc.Width, desc.Height, desc.Format.0, desc.Flags.0, desc.MipLevels, desc.DepthOrArraySize, desc.SampleDesc.Count)
}

/// Our texture in `slot` shaped like `source`, made (in the copy destination
/// state) when there is none of that shape.
fn copy_for(source: &ID3D12Resource, slot: usize) -> Option<ID3D12Resource> {
    // SAFETY: a live resource.
    let mut desc = unsafe { source.GetDesc() };
    let wanted = shape(&desc);
    let mut copies = lock(&COPIES);
    if copies[slot].as_ref().is_none_or(|(s, _)| *s != wanted) {
        let device = &crate::host::host()?.device;
        desc.Alignment = 0;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain texture creation, the source's own description.
        let result = unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATES(COPY_DEST as i32), None, &mut made)
        };
        match (result, made) {
            (Ok(()), Some(texture)) => copies[slot] = Some((wanted, texture)),
            (result, _) => {
                once!(warn, error = ?result.err(), "frame generation: no texture of ours for a copy of what it reads; presents are made in line");
                return None;
            }
        }
    }
    copies[slot].as_ref().map(|(_, texture)| texture.clone())
}

/// Records into `list` (the list that fills the back buffer of frame
/// `frame`) copies of the depth and the motion vectors `captured` tags into
/// our textures, and tags those instead; `keep` holds what the list uses.
/// False if a texture of ours could not be made: the present is then made
/// in line, as without the switch.
pub(crate) fn keep(list: &ID3D12GraphicsCommandList, keep: &dyn Fn(&ID3D12Resource), captured: &mut Captured, frame: u64) -> bool {
    let Some((_, depth, motion, _)) = captured.fresh.as_mut() else {
        // Nothing tagged this frame: nothing to hold.
        return true;
    };
    const COPY_SOURCE: u32 = 0x800;
    let pair = (frame % 2) as usize * 2;
    for (kind, source) in [depth, motion].into_iter().enumerate() {
        let (texture, state) = match source {
            Source::Host(t) => (t.texture.clone(), t.state.load(Relaxed)),
            Source::Fixed(t, state) => (t.clone(), *state),
        };
        let Some(copy) = copy_for(&texture, pair + kind) else { return false };
        let (from, to) = (D3D12_RESOURCE_STATES(state as i32), D3D12_RESOURCE_STATES(COPY_SOURCE as i32));
        // SAFETY: an open list; the source goes to the copy source state and
        // back to the state the lists before it left it in; ours stays a
        // copy's destination; the same description.
        unsafe {
            if state != COPY_SOURCE {
                list.ResourceBarrier(&[crate::host::transition(&texture, from, to)]);
            }
            list.CopyResource(&copy, &texture);
            if state != COPY_SOURCE {
                list.ResourceBarrier(&[crate::host::transition(&texture, to, from)]);
            }
        }
        keep(&texture);
        keep(&copy);
        *source = Source::Fixed(copy, COPY_DEST);
    }
    COPIED.fetch_add(1, Relaxed);
    true
}

/// A present for the thread: the swap chain, the frame, its planes, and
/// what [`super::present_capture`] took for it.
struct Job {
    swap_chain: IDXGISwapChain3,
    frame: u64,
    base: (ID3D12Resource, u32),
    overlay: Option<(ID3D12Resource, u32)>,
    size: [u32; 2],
    captured: Captured,
}

// SAFETY: D3D12 and DXGI objects are free-threaded; the swap chain is used by
// one thread at a time ([`wait`] comes before every other use of it).
unsafe impl Send for Job {}

/// Presents handed to the thread, and those it has made.
static SENT: AtomicU64 = AtomicU64::new(0);
static DONE: Mutex<u64> = Mutex::new(0);
static MADE: Condvar = Condvar::new();
/// Frames whose depth and motion vectors were copied, since the start.
static COPIED: AtomicU64 = AtomicU64::new(0);

fn thread() -> Option<&'static Mutex<mpsc::Sender<Job>>> {
    static SENDER: OnceLock<Option<Mutex<mpsc::Sender<Job>>>> = OnceLock::new();
    SENDER
        .get_or_init(|| {
            let (sender, receiver) = mpsc::channel::<Job>();
            let started = std::thread::Builder::new().name("victory-present".into()).spawn(move || {
                #[cfg(windows)]
                {
                    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
                    // SAFETY: this thread's own priority.
                    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
                }
                for job in receiver {
                    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(job)));
                    if ran.is_err() {
                        once!(warn, "frame generation: a present on its own thread panicked");
                    }
                    *lock(&DONE) += 1;
                    MADE.notify_all();
                }
            });
            match started {
                Ok(_) => Some(Mutex::new(sender)),
                Err(e) => {
                    tracing::warn!(error = %e, "no thread for presents: they are made in line");
                    None
                }
            }
        })
        .as_ref()
}

fn run(job: Job) {
    let planes = Planes {
        base: (&job.base.0, job.base.1),
        overlay: job.overlay.as_ref().map(|(texture, state)| (texture, *state)),
        size: job.size,
    };
    let presenting = super::present_begins(job.frame, planes, job.captured);
    let called = super::present_called(&presenting);
    // SAFETY: our swap chain; its back buffer was filled by a list sent before.
    let _ = unsafe { job.swap_chain.Present(0, DXGI_PRESENT(0)) };
    super::present_returned(called);
    super::present_ends(presenting);
}

/// Hands the present of `frame` to the thread; false if there is none (the
/// caller presents in line). [`wait`] before the swap chain is used again.
pub(crate) fn send(swap_chain: &IDXGISwapChain3, frame: u64, planes: Planes<'_>, captured: Captured) -> Result<(), Captured> {
    let Some(sender) = thread() else { return Err(captured) };
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| tracing::info!(frame, "frame generation: the first present made by its own thread"));
    let job = Job {
        swap_chain: swap_chain.clone(),
        frame,
        base: (planes.base.0.clone(), planes.base.1),
        overlay: planes.overlay.map(|(texture, state)| (texture.clone(), state)),
        size: planes.size,
        captured,
    };
    SENT.fetch_add(1, AcqRel);
    match lock(sender).send(job) {
        Ok(()) => Ok(()),
        Err(mpsc::SendError(job)) => {
            // (The thread is gone: counted as made, presented in line.)
            *lock(&DONE) += 1;
            Err(job.captured)
        }
    }
}

/// Waits until every present handed to the thread has been made: before the
/// swap chain's back buffer index is asked, its buffers made again, or it
/// is let go.
pub(crate) fn wait() {
    let sent = SENT.load(Acquire);
    let mut done = lock(&DONE);
    while *done < sent {
        done = MADE.wait(done).unwrap_or_else(|e| e.into_inner());
    }
}

/// For the frame-rate lines: frames whose depth and motion vectors were
/// copied for the thread, since the start.
pub(crate) fn copied() -> u64 {
    COPIED.load(Relaxed)
}
