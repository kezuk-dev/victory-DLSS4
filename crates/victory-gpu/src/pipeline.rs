//! Pipeline states. Both descriptions start as on PC: the root signature,
//! then the shader stages (five for graphics, one for compute); streams
//! carry the rest of the graphics state as subobjects of the standard
//! types.
//!
//! Host pipelines are made on a pipeline's first draw, not at creation:
//! The title creates some 60,000 pipelines in its first 20
//! seconds and draws with a few dozen (decision 0007, step 3). Shader
//! containers are shared by content hash and translated once, on first
//! use (decision 0003).
//!
//! shortcut: only vertex plus pixel pipelines from streams and compute
//! pipelines get host pipelines; mesh, tessellation and geometry stages,
//! and the plain graphics description, keep their containers only. The 32-byte
//! packet after the header stays zero: titles only copy it inline, which
//! our null command-list limits keep from running.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::HashMap;
use std::mem::offset_of;
use std::sync::{Arc, Mutex, OnceLock};

use crate::object::{self, E_INVALIDARG, E_NOTIMPL, HRESULT, Iid, Object, PIPELINE, Table, This, guid};
use crate::resource::PAGEABLE_IIDS;

const PIPELINE_IIDS: [Iid; 4] = [
    guid(
        0x765a30f3,
        0xf624,
        0x4c6f,
        [0xa8, 0x28, 0xac, 0xe9, 0x48, 0x62, 0x24, 0x45],
    ),
    PAGEABLE_IIDS[0],
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

#[repr(C)]
pub(crate) struct Bytecode {
    code: *const u8,
    size: usize,
}

#[repr(C)]
pub(crate) struct GraphicsHead {
    root: This,
    /// Vertex, pixel, domain, hull, geometry.
    stages: [Bytecode; 5],
}

#[repr(C)]
pub(crate) struct ComputeHead {
    root: This,
    stage: Bytecode,
}

/// A shader container a title passed, shared by every pipeline with the
/// same bytes.
pub(crate) struct Shader {
    pub(crate) stage: &'static str,
    /// The first 8 bytes of its BLAKE3, as logged.
    pub(crate) hash: String,
    container: Vec<u8>,
    /// Its part in the stand-in for the indirect light.
    #[cfg(windows)]
    pub(crate) ambient: Option<crate::ambient::Role>,
    #[cfg(windows)]
    translated: OnceLock<Option<Translated>>,
}

impl std::fmt::Debug for Shader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.stage, self.hash)
    }
}

/// Every container seen, by full content hash.
static SHADERS: Mutex<Option<HashMap<[u8; 32], Arc<Shader>>>> = Mutex::new(None);

/// For the memory lines: containers kept and their bytes, translations
/// kept and the bytes of their host code. None of them is ever let go.
static KEPT: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

/// What the shader table and the pipeline library keep in memory:
/// containers and their bytes, translations and their bytes, the bytes of
/// the library's file (kept whole while the library lives) and what its
/// last save wrote.
#[cfg(windows)]
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(crate) fn kept() -> [u64; 7] {
    use std::sync::atomic::Ordering::Relaxed;
    [
        KEPT[0].load(Relaxed),
        KEPT[1].load(Relaxed),
        KEPT[2].load(Relaxed),
        KEPT[3].load(Relaxed),
        library::BLOB.load(Relaxed),
        library::SAVED.load(Relaxed),
        library::TRIMMED_BYTES.load(Relaxed),
    ]
}

/// The shared container for `bytes`.
fn shader(stage: &'static str, bytes: &[u8]) -> Arc<Shader> {
    let full = blake3::hash(bytes);
    let mut shaders = SHADERS.lock().unwrap_or_else(|e| e.into_inner());
    shaders
        .get_or_insert_with(HashMap::new)
        .entry(*full.as_bytes())
        .or_insert_with(|| {
            KEPT[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            KEPT[1].fetch_add(bytes.len() as u64, std::sync::atomic::Ordering::Relaxed);
            Arc::new(Shader {
                stage,
                hash: full.to_hex()[..16].to_owned(),
                container: bytes.to_vec(),
                #[cfg(windows)]
                ambient: (stage == "compute").then(|| crate::ambient::role(bytes)).flatten(),
                #[cfg(windows)]
                translated: OnceLock::new(),
            })
        })
        .clone()
}

/// A translated shader and the console resources its code reads.
#[cfg(windows)]
pub(crate) struct Translated {
    pub(crate) host: victory_shader::emit::HostShader,
    /// A compute program's threads in a group.
    pub(crate) threads: Option<[u32; 3]>,
    pub(crate) used: Vec<victory_shader::UsedResource>,
    pub(crate) tables: crate::draw::TablePlan,
    /// Whether the shader's code can store to buffer memory ([`stores`]);
    /// true when its code is not known.
    pub(crate) stores: bool,
    /// Whether it can store through raw addresses ([`stores_by_address`]).
    pub(crate) stores_by_address: bool,
    /// Whether it stores through a view it picks from the heap by an index,
    /// once asked (`crate::picked`).
    pub(crate) picks: std::sync::atomic::AtomicU8,
}

#[cfg(windows)]
impl Shader {
    /// The translation, made on first use; a shader that does not
    /// translate is logged once.
    pub(crate) fn translated(&self) -> Option<&Translated> {
        self.translated
            .get_or_init(|| {
                let done = translate(&self.container);
                // `VICTORY_SHADER_SAVE=<dir>`: each shader as the title gave it (`.cdxil`) and as
                // translated (`.dxil`), by the hash crash reports name it with
                if let Some(dir) = std::env::var_os("VICTORY_SHADER_SAVE") {
                    let dir = std::path::PathBuf::from(dir);
                    let _ = std::fs::create_dir_all(&dir);
                    let stem = format!("{}.{}", self.hash, self.stage);
                    let _ = std::fs::write(dir.join(format!("{stem}.cdxil")), &self.container);
                    if let Ok(t) = &done {
                        let _ = std::fs::write(dir.join(format!("{stem}.dxil")), &t.host.dxil);
                    }
                }
                if let Ok(t) = &done {
                    KEPT[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    KEPT[3].fetch_add(t.host.dxil.len() as u64, std::sync::atomic::Ordering::Relaxed);
                }
                match &done {
                    Ok(t) => tracing::info!(
                        stage = self.stage,
                        hash = %self.hash,
                        user_data = t.host.user_data.len(),
                        samplers = t.host.samplers.len(),
                        "shader translated"
                    ),
                    Err(e) => tracing::warn!(
                        stage = self.stage,
                        hash = %self.hash,
                        error = %e,
                        "shader does not translate; its pipelines' draws are dropped"
                    ),
                }
                done.ok()
            })
            .as_ref()
    }
}

#[cfg(windows)]
impl Shader {
    /// The console programs of the container; `None` if they are not known.
    pub(crate) fn programs(&self) -> Option<Vec<victory_shader::NativeProgram>> {
        use victory_shader::{Container, FourCC};
        let c = Container::parse(&self.container).ok()?;
        let part = c.part(FourCC::DXIL).or(c.part(FourCC::ACCC))?;
        victory_shader::native_programs(part.data).ok()
    }
}

#[cfg(windows)]
fn translate(container: &[u8]) -> Result<Translated, String> {
    use victory_shader::{Container, FourCC, HwStage};
    // The translation depends on it (a view index past a capped heap).
    crate::descriptor::host::probe_view_limit();
    let c = Container::parse(container).map_err(|e| e.to_string())?;
    let programs = match c.part(FourCC::DXIL).or(c.part(FourCC::ACCC)) {
        Some(part) => victory_shader::native_programs(part.data).map_err(|e| e.to_string())?,
        None => Vec::new(),
    };
    let host = crate::shader_cache::host_shader(container)?;
    let stores = programs.is_empty() || programs.iter().any(stores);
    let threads = programs.iter().find_map(|p| match &p.io {
        victory_shader::native::StageIo::Cs(cs) if cs.threads.iter().all(|&n| n > 0) => Some(cs.threads),
        _ => None,
    });
    let stores_by_address = programs.is_empty() || programs.iter().any(stores_by_address);
    let used = programs
        .into_iter()
        .find(|p| {
            matches!(
                p.stage,
                HwStage::Vs | HwStage::Ps | HwStage::Ms | HwStage::Cs
            )
        })
        .map(|p| p.used)
        .unwrap_or_default();
    // A table's constant buffer the shader reads only as a root CBV of its own
    // is not read through the table: left out of what the tables are made
    // for, so that one holding views beside it is not made afresh for every
    // draw (`victory_shader::emit::table_root_cbvs`). Not where views are
    // picked by index from the same table (its plan is that entry's).
    let rooted = |u: &victory_shader::UsedResource| {
        u.root == victory_shader::RootType::Table
            && u.kind == victory_shader::ResourceType::Cbv
            && !host.root_indexed_views.iter().any(|v| v.table_slot == u.slot)
            && host
                .table_cbvs
                .iter()
                .any(|&(slot, dword, heap_too)| !heap_too && slot == u.slot && dword == u.table_offset_dwords)
    };
    let planned: Vec<victory_shader::UsedResource> = used.iter().copied().filter(|u| !rooted(u)).collect();
    let tables = crate::draw::TablePlan::new(&planned, &host.root_indexed_views);
    Ok(Translated {
        host,
        threads,
        used,
        tables,
        stores,
        stores_by_address,
        picks: Default::default(),
    })
}

/// The compute pipelines of the console's ray-tracing structure builder
/// (`XboxBvhBuilder.dll`; its programs are the ones with a spilled
/// user-data table) run **all or none**. Its stages feed each other
/// through memory: a stage that runs on what a dropped stage never wrote
/// computes its store offsets from garbage. The structures lie in plain
/// title memory, between the title's own objects, and a root view has no
/// size, so those stores land on the neighbours (run 98, with 14 of 35
/// stages translated: the title died within a second of the first builder
/// submission, on pointers that had become bounding-box bit patterns).
///
/// So a builder dispatch runs only while every builder pipeline the title
/// has created has a host pipeline; the first builder dispatch makes them
/// all on the spot instead of over the next frames (a stage "still being
/// made" would be a dropped stage). While one cannot be made the builder
/// is off; it is looked at again when the title creates another. A stage
/// that could not be bound stops the stages after it for the rest of that
/// frame and the next ([`builder_rests`]); it turned the builder off for the
/// rest of the run at first.
///
/// shortcut: and only with `VICTORY_BVH_BUILDER=1`, until a run has shown
/// the whole builder and the host side of title memory by address
/// (`memory.rs`) working on a card; nothing reads the structures before
/// the programs that walk them translate.
#[cfg(windows)]
struct Builder {
    pipelines: Vec<Arc<make::Pending>>,
    /// Every one of `pipelines` has a host pipeline.
    whole: bool,
    /// One could not be made, of so many (0: none).
    off: usize,
    /// No stage runs before this frame.
    rests: u64,
}

#[cfg(windows)]
static BUILDER: Mutex<Builder> = Mutex::new(Builder {
    pipelines: Vec::new(),
    whole: false,
    off: 0,
    rests: 0,
});

/// Whether `shaders` are a pipeline of the structure builder.
#[cfg(windows)]
fn of_builder(shaders: &[Arc<Shader>]) -> bool {
    use victory_shader::{Container, FourCC};
    let [shader] = shaders else { return false };
    if shader.stage != "compute" {
        return false;
    }
    let Ok(c) = Container::parse(&shader.container) else {
        return false;
    };
    c.part(FourCC::DXIL)
        .and_then(|part| victory_shader::native_programs(part.data).ok())
        .is_some_and(|programs| programs.iter().any(victory_shader::spill::is_spilled))
}

/// `VICTORY_BVH_QUARANTINE=1`: what the structure builder's stages store
/// stays in the host's copies and is not copied back into title memory. A
/// check for a first run of the whole builder: a stage that stores where
/// it should not can then not reach the title's own objects (run 98), and
/// the programs that walk the structures read the host's copies anyway.
/// shortcut: not a way to run: the title also reads results back (sizes,
/// counters) and gets none, and a copy's pages are overwritten from title
/// memory when the title writes them.
#[cfg(windows)]
pub(crate) fn builder_quarantined(this: This) -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    is_builder(this) && *ON.get_or_init(|| std::env::var_os("VICTORY_BVH_QUARANTINE").is_some_and(|v| v == "1"))
}

/// Whether the title's pipeline `this` is one of the structure builder's.
#[cfg(windows)]
pub(crate) fn is_builder(this: This) -> bool {
    !this.is_null() && pipeline(this).builder
}

/// A stage of the builder was dropped after all: none runs for the rest of
/// this frame and the next (what it fed is not there).
#[cfg(windows)]
pub(crate) fn builder_rests(why: &'static str) {
    let mut b = BUILDER.lock().unwrap_or_else(|e| e.into_inner());
    b.rests = crate::frame::current() + 2;
    static SAID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if SAID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 20 {
        tracing::warn!(why, "the ray-tracing structure builder rests for this frame and the next: its stages run all or none");
    }
}

/// At a dispatch of a builder pipeline: whether the builder runs (see
/// [`Builder`]).
#[cfg(windows)]
pub(crate) fn builder_runs() -> bool {
    static ALLOWED: OnceLock<bool> = OnceLock::new();
    if !*ALLOWED.get_or_init(|| std::env::var_os("VICTORY_BVH_BUILDER").is_some_and(|v| v == "1")) {
        return false;
    }
    let mut b = BUILDER.lock().unwrap_or_else(|e| e.into_inner());
    if b.off == b.pipelines.len() || crate::frame::current() < b.rests {
        return false;
    }
    if b.whole {
        return true;
    }
    let missing: Vec<String> = b.pipelines.iter().filter(|p| !make::now(p)).map(|p| make::hashes(p)).collect();
    if !missing.is_empty() {
        b.off = b.pipelines.len();
        tracing::warn!(
            missing = missing.len(),
            of = b.pipelines.len(),
            which = ?missing,
            "the ray-tracing structure builder stays off: not all of its programs have a host pipeline, and its stages run all or none"
        );
        return false;
    }
    b.off = 0;
    tracing::info!(
        pipelines = b.pipelines.len(),
        "the ray-tracing structure builder runs: all of its programs have host pipelines"
    );
    b.whole = true;
    true
}

/// Whether a console program can store to buffer memory: it has a buffer,
/// typed-buffer, scalar-memory, flat or global store or atomic, or code
/// that is not all known (an instruction of those kinds outside our table,
/// an indirect jump, code that does not decode). Stores to textures
/// (image instructions) and to the program's own scratch memory do not
/// count: neither reaches a buffer's host copy. After upstream #413,
/// which leaves scalar-memory stores out and counts image stores.
#[cfg(windows)]
fn stores(program: &victory_shader::NativeProgram) -> bool {
    use victory_shader::gfx10::{Encoding, decode};
    let Ok(code) = decode(&program.code) else {
        return true;
    };
    code.iter().any(|i| {
        let name = i.name();
        match i.encoding {
            Encoding::Mubuf
            | Encoding::Mtbuf
            | Encoding::Smem
            | Encoding::Flat
            | Encoding::Global => name.is_none_or(|n| {
                (n.contains("store") || n.contains("atomic")) && !n.contains("scratch")
            }),
            Encoding::Sop1 => name.is_none_or(|n| matches!(n, "s_setpc_b64" | "s_swappc_b64")),
            _ => false,
        }
    })
}

/// Whether a console program can store to memory through raw addresses
/// (`crate::memory`): a flat or global store or atomic, or code that does
/// not decode. The programs that only walk ray-tracing structures do not,
/// whatever they store through views.
#[cfg(windows)]
fn stores_by_address(program: &victory_shader::NativeProgram) -> bool {
    use victory_shader::gfx10::{Encoding, decode};
    let Ok(code) = decode(&program.code) else {
        return true;
    };
    code.iter().any(|i| {
        matches!(i.encoding, Encoding::Flat | Encoding::Global)
            && i.name()
                .is_none_or(|n| (n.contains("store") || n.contains("atomic")) && !n.contains("scratch"))
    })
}

#[repr(C)]
struct Pipeline {
    object: Object,
    packet: [u32; 8],
    /// Each used stage's container.
    shaders: Vec<Arc<Shader>>,
    /// Whether a list has bound it yet (its shaders are logged then).
    bound: std::sync::atomic::AtomicBool,
    /// What its host pipeline is made from, and the host pipeline once made
    /// (by a worker: the title may release the pipeline meanwhile).
    #[cfg(windows)]
    host: Arc<make::Pending>,
    /// One of the ray-tracing structure builder's ([`Builder`]).
    #[cfg(windows)]
    builder: bool,
    /// A precompiled graphics pipeline's (device method 0x1c8): its host
    /// pipelines are made per set of bound targets ([`host_pipeline_for`]).
    #[cfg(windows)]
    variants: Option<Box<Variants>>,
}
const _: () = assert!(offset_of!(Pipeline, packet) == 0x10);

/// A typeless render target or depth format as the typed one its view
/// would have (a pipeline's formats cannot be typeless).
#[cfg(windows)]
fn typed_target(format: i32, depth: bool) -> i32 {
    match (format, depth) {
        (1, _) => 2,          // R32G32B32A32 -> FLOAT
        (5, _) => 6,          // R32G32B32 -> FLOAT
        (9, _) => 10,         // R16G16B16A16 -> FLOAT
        (15, _) => 16,        // R32G32 -> FLOAT
        (19, _) => 20,        // R32G8X24 -> D32_FLOAT_S8X24_UINT
        (23, _) => 24,        // R10G10B10A2 -> UNORM
        (27, _) => 28,        // R8G8B8A8 -> UNORM
        (33, _) => 34,        // R16G16 -> FLOAT
        (39, true) => 40,     // R32 -> D32_FLOAT
        (39, false) => 41,    // R32 -> R32_FLOAT
        (44, _) => 45,        // R24G8 -> D24_UNORM_S8_UINT
        (48, _) => 49,        // R8G8 -> UNORM
        (53, true) => 55,     // R16 -> D16_UNORM
        (53, false) => 54,    // R16 -> R16_FLOAT
        (60, _) => 61,        // R8 -> UNORM
        (87 | 90, _) => 87,   // B8G8R8A8_TYPELESS -> UNORM
        (92, _) => 88,        // B8G8R8X8_TYPELESS -> UNORM
        (f, _) => f,
    }
}

/// The bound render target and depth formats (host formats), the samples,
/// the topology type and whether the draw is of rectangles: what a
/// precompiled graphics pipeline's host pipeline is made for.
#[cfg(windows)]
#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Formats {
    targets: [i32; 8],
    count: u32,
    depth: i32,
    samples: u32,
    /// The host topology type of the draw (D3D12's: 1 points, 2 lines, 3
    /// triangles): a pipeline must be made for the one it draws.
    kind: i32,
    /// Drawn as rectangles (`HostPipeline::rects`).
    rects: bool,
}

#[cfg(windows)]
impl Formats {
    /// The bound targets and depth: the formats of their host views, else
    /// of their textures (typed); a typed null view keeps its slot.
    pub(crate) fn set(
        &mut self,
        targets: &[(
            Option<&windows::Win32::Graphics::Direct3D12::ID3D12Resource>,
            Option<windows::Win32::Graphics::Direct3D12::D3D12_RENDER_TARGET_VIEW_DESC>,
        )],
        depth: Option<(&windows::Win32::Graphics::Direct3D12::ID3D12Resource, i32)>,
    ) {
        *self = Formats { kind: self.kind, rects: self.rects, samples: 1, ..Formats::default() };
        let mut sampled = false;
        let mut of = |texture: &windows::Win32::Graphics::Direct3D12::ID3D12Resource, view: i32, is_depth: bool| {
            // SAFETY: a live resource.
            let desc = unsafe { texture.GetDesc() };
            if !sampled {
                self.samples = desc.SampleDesc.Count.max(1);
                sampled = true;
            }
            typed_target(if view != 0 { view } else { desc.Format.0 }, is_depth)
        };
        let mut formats = [0; 8];
        for (i, (texture, view)) in targets.iter().take(8).enumerate() {
            let view = view.map_or(0, |d| d.Format.0);
            formats[i] = match texture {
                Some(t) => of(t, view, false),
                None => typed_target(view, false),
            };
        }
        let depth = depth.map_or(0, |(t, view)| of(t, view, true));
        self.targets = formats;
        self.count = targets.len().min(8) as u32;
        self.depth = depth;
    }

    /// The draw's host topology (D3D's numbering), and whether it is of the
    /// console's rectangles.
    pub(crate) fn topology(&mut self, host: u32, rects: bool) {
        self.kind = match host {
            1 => 1,
            2 | 3 | 10 | 11 => 2,
            _ => 3,
        };
        self.rects = rects;
    }

    /// Mesh programs emit triangles and bypass the input assembler: a
    /// leftover vertex topology must not split their variants.
    fn for_precompiled(mut self, first_stage: &str) -> Self {
        if first_stage == "mesh" {
            self.kind = 3;
            self.rects = false;
        }
        self
    }
}

/// What a precompiled graphics pipeline's host pipelines are made from:
/// its register and input layout blocks, and those made so far by bound
/// formats.
#[cfg(windows)]
struct Variants {
    regs: Vec<u8>,
    layout: Vec<u8>,
    /// Boxed: [`host_pipeline_for`] hands out references into them, which
    /// must not move when the map grows.
    #[allow(clippy::redundant_allocation)]
    made: Mutex<HashMap<Formats, Box<Arc<make::Pending>>>>,
}

/// Whether `this` is a precompiled graphics pipeline, whose host pipelines
/// need the bound targets ([`host_pipeline_for`]).
#[cfg(windows)]
pub(crate) fn has_variants(this: This) -> bool {
    !this.is_null() && pipeline(this).variants.is_some()
}

/// The host pipeline of a title pipeline for draws into targets of
/// `formats`: for a precompiled graphics pipeline (0x1c8), the one made for
/// them (made on first use); for any other, [`host_pipeline`].
#[cfg(windows)]
pub(crate) fn host_pipeline_for<'a>(this: This, formats: &Formats) -> Option<&'a host::HostPipeline> {
    if this.is_null() {
        return None;
    }
    let p = pipeline(this);
    let Some(v) = p.variants.as_ref() else {
        return make::ready(&p.host);
    };
    let formats = formats.for_precompiled(p.shaders.first()?.stage);
    let pending: *const Arc<make::Pending> = {
        let mut made = v.made.lock().unwrap_or_else(|e| e.into_inner());
        let entry = made.entry(formats).or_insert_with(|| {
            use windows::Win32::Graphics::Direct3D12::{D3D12_PRIMITIVE_TOPOLOGY_TYPE, D3D12_RT_FORMAT_ARRAY};
            use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
            let mut targets = D3D12_RT_FORMAT_ARRAY { NumRenderTargets: formats.count, ..Default::default() };
            for (t, &f) in targets.RTFormats.iter_mut().zip(&formats.targets) {
                *t = DXGI_FORMAT(f);
            }
            let mut state =
                host::GraphicsState::precompiled(&v.regs, &v.layout, targets, DXGI_FORMAT(formats.depth), formats.samples);
            if formats.kind != 0 {
                state.topology = D3D12_PRIMITIVE_TOPOLOGY_TYPE(formats.kind);
            }
            if formats.rects {
                state.rectangles();
            }
            let pending = Arc::new(make::Pending::new(p.shaders.clone(), Some(Box::new(state))));
            // Into the book like any other pipeline, so that `victory warm --used` makes it
            // ahead of the next run. Left out, every variant was compiled while playing, at
            // each start: 290 to 366 being made at once on entering the world, the frames
            // at 2.5 to 3.6 a second (2026-12-01 01:56 run).
            known::note(pending.key(), &p.shaders, pending.graphics.as_deref());
            Box::new(pending)
        });
        &**entry
    };
    // SAFETY: the box is kept, unmoved, for as long as the title pipeline
    // lives (entries are never removed), as the pipeline itself is.
    make::ready(unsafe { &*pending })
}

/// Stage names, in description order.
const GRAPHICS_STAGES: [&str; 5] = ["vertex", "pixel", "domain", "hull", "geometry"];

fn pipeline<'a>(this: This) -> &'a Pipeline {
    // SAFETY: the title passes one of our pipelines.
    unsafe { &*this.cast::<Pipeline>() }
}

/// List method: logs each pipeline's shaders the first time a list binds
/// it, so a run lists the shaders its frames need first.
pub(crate) fn bound(this: This) {
    if this.is_null() {
        return;
    }
    let p = pipeline(this);
    if p.bound.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let frame = crate::frame::current();
    for shader in &p.shaders {
        tracing::info!(pipeline = ?this, frame, stage = shader.stage, size = shader.container.len(), hash = %shader.hash, "first bind");
    }
}

/// The host pipeline of a title pipeline; `None` if one of its shaders does
/// not translate, the host refuses it, or it is still being made (its first
/// use starts that, see [`make`]).
/// A precompiled graphics pipeline has none without the bound targets
/// ([`host_pipeline_for`]).
#[cfg(windows)]
pub(crate) fn host_pipeline<'a>(this: This) -> Option<&'a host::HostPipeline> {
    if this.is_null() {
        return None;
    }
    let p = pipeline(this);
    if p.variants.is_some() {
        return None;
    }
    make::ready(&p.host)
}

/// Host pipelines queued and not made yet.
#[cfg(windows)]
pub(crate) fn making() -> u64 {
    make::waiting()
}

/// Draws and dispatches asked of pipelines left out on purpose since the last
/// call (ray-tracing passes without the structure builder).
#[cfg(windows)]
pub(crate) fn take_left_out() -> u64 {
    make::take_left_out()
}

/// Draws and dispatches dropped since the last [`take_drops`], by reason
/// (diagnostics).
#[cfg(all(windows, feature = "diagnostics"))]
static DROPS: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// Shader hashes as printed in the pipeline diagnostics.
#[cfg(all(windows, feature = "diagnostics"))]
fn parse_skip_hashes(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|hash| !hash.is_empty())
        .filter_map(|hash| {
            if hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                Some(hash.to_ascii_lowercase())
            } else {
                tracing::warn!(
                    hash,
                    "VICTORY_SKIP_PIPELINES expects 16-digit shader hashes"
                );
                None
            }
        })
        .collect()
}

#[cfg(all(windows, feature = "diagnostics"))]
fn skipped_shader(p: &Pipeline) -> Option<&str> {
    static HASHES: OnceLock<Vec<String>> = OnceLock::new();
    let hashes = HASHES.get_or_init(|| {
        let value = std::env::var("VICTORY_SKIP_PIPELINES").unwrap_or_default();
        parse_skip_hashes(&value)
    });
    if hashes.is_empty() {
        return None;
    }
    p.shaders
        .iter()
        .find(|shader| hashes.contains(&shader.hash))
        .map(|shader| shader.hash.as_str())
}

#[cfg(all(windows, feature = "diagnostics"))]
pub(crate) fn is_skipped(this: This) -> bool {
    !this.is_null() && skipped_shader(pipeline(this)).is_some()
}

/// Counts a draw or dispatch of `this` intentionally skipped or dropped
/// for want of a host pipeline (diagnostics).
#[cfg(all(windows, feature = "diagnostics"))]
pub(crate) fn note_drop(this: This) {
    let why = if this.is_null() {
        Some("no pipeline set".to_owned())
    } else {
        let p = pipeline(this);
        skipped_shader(p)
            .map(|hash| format!("skipped shader {hash}"))
            .or_else(|| make::missing(&p.host))
    };
    if let Some(why) = why {
        note_why(why);
    }
}

/// Counts a draw or dispatch dropped for `why` (diagnostics).
#[cfg(all(windows, feature = "diagnostics"))]
pub(crate) fn note_why(why: String) {
    crate::capture::op(0, || format!("DROPPED {why}"));
    let mut drops = DROPS.lock().unwrap_or_else(|e| e.into_inner());
    *drops.get_or_insert_with(HashMap::new).entry(why).or_default() += 1;
}

/// The drops counted since the last call, most first (diagnostics).
#[cfg(all(windows, feature = "diagnostics"))]
pub(crate) fn take_drops() -> Vec<(String, u64)> {
    let drops = DROPS.lock().unwrap_or_else(|e| e.into_inner()).take();
    let mut drops: Vec<(String, u64)> = drops.into_iter().flatten().collect();
    // Frame reports only show the first 40 reasons. Keep ties ordered so
    // a HashMap iteration order change cannot change which reasons appear.
    drops.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    drops
}

/// The stage's container, if it has one.
fn copy(stage: &'static str, code: &Bytecode) -> Option<Arc<Shader>> {
    if code.code.is_null() || code.size == 0 {
        return None;
    }
    // SAFETY: the title passes `size` bytes of shader code.
    Some(shader(stage, unsafe {
        std::slice::from_raw_parts(code.code, code.size)
    }))
}

fn hand_out(
    shaders: Vec<Arc<Shader>>,
    #[cfg(windows)] graphics: Option<Box<host::GraphicsState>>,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    hand_out_with(
        shaders,
        #[cfg(windows)]
        graphics,
        #[cfg(windows)]
        None,
        iid,
        out,
    )
}

/// [`hand_out`], for a precompiled graphics pipeline too (`variants`): its
/// host pipelines wait for the targets of a draw, so none is started early
/// or kept in the book.
fn hand_out_with(
    shaders: Vec<Arc<Shader>>,
    #[cfg(windows)] graphics: Option<Box<host::GraphicsState>>,
    #[cfg(windows)] variants: Option<Box<Variants>>,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    tracing::trace!(?shaders, "pipeline state");
    #[cfg(windows)]
    let host = Arc::new(make::Pending::new(shaders.clone(), graphics));
    #[cfg(windows)]
    if variants.is_none() {
        known::note(host.key(), &shaders, host.graphics.as_deref());
        make::early(&host);
    }
    #[cfg(windows)]
    let builder = of_builder(&shaders);
    #[cfg(windows)]
    if builder {
        // Another stage: the group is looked at again at its next dispatch.
        let mut b = BUILDER.lock().unwrap_or_else(|e| e.into_inner());
        b.pipelines.push(host.clone());
        b.whole = false;
    }
    let pipeline = Box::new(Pipeline {
        object: Object::new(&FUNCTIONS),
        packet: [0; 8],
        #[cfg(windows)]
        host,
        #[cfg(windows)]
        builder,
        #[cfg(windows)]
        variants,
        shaders,
        bound: std::sync::atomic::AtomicBool::new(false),
    });
    object::hand_out(PIPELINE, pipeline, iid, &PIPELINE_IIDS, out)
}

/// Device method.
pub(crate) extern "system" fn create_graphics(
    _: This,
    desc: *const GraphicsHead,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    // SAFETY: the title passes a description (null is tolerated).
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    let stages = GRAPHICS_STAGES.iter().zip(&desc.stages);
    let shaders = stages.filter_map(|(s, c)| copy(s, c)).collect();
    hand_out(
        shaders,
        #[cfg(windows)]
        None,
        iid,
        out,
    )
}

/// Device method.
pub(crate) extern "system" fn create_compute(
    _: This,
    desc: *const ComputeHead,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    // SAFETY: the title passes a description (null is tolerated).
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    hand_out(
        copy("compute", &desc.stage).into_iter().collect(),
        #[cfg(windows)]
        None,
        iid,
        out,
    )
}

/// The shared container whose full BLAKE3 is `full`: the one a pipeline
/// already holds, else the one `read` gives if its bytes are those.
#[cfg(windows)]
fn indexed_shader(stage: &'static str, full: blake3::Hash, read: impl FnOnce() -> Option<Vec<u8>>) -> Option<Arc<Shader>> {
    let held = SHADERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|shaders| shaders.get(full.as_bytes()))
        .cloned();
    if held.is_some() {
        return held;
    }
    let bytes = read()?;
    (blake3::hash(&bytes) == full).then(|| shader(stage, &bytes))
}

/// A precompiled pipeline that is not made: the title goes without it.
#[cfg(windows)]
fn missed(slot: usize, why: &str) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static CALLS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
    let calls = CALLS[usize::from(slot == 0x218)].fetch_add(1, Ordering::Relaxed) + 1;
    if calls <= 4 || calls.is_power_of_two() {
        tracing::warn!(slot = format_args!("{slot:#x}"), calls, why, "a precompiled pipeline is not made: the title goes without it");
    }
}

/// The description's first `N` words, read through the kernel: the title's
/// pointer is not known to be mapped.
#[cfg(windows)]
fn words<const N: usize>(desc: *const u8) -> Option<[u64; N]> {
    let mut bytes = vec![0u8; N * 8];
    (!desc.is_null() && crate::host::read_into(desc, &mut bytes)).then_some(())?;
    Some(std::array::from_fn(|i| {
        let mut word = [0u8; 8];
        word.copy_from_slice(&bytes[i * 8..i * 8 + 8]);
        u64::from_le_bytes(word)
    }))
}

/// The container of the console code a precompiled pipeline method hands
/// over at word `at` (address) and `at + 1` (size) of its description, and
/// its stage ([`crate::precompiled`]).
#[cfg(windows)]
fn precompiled_code(words: &[u64], at: usize, stages: &[&str]) -> Option<(&'static str, blake3::Hash)> {
    let (address, size) = (*words.get(at)?, *words.get(at + 1)?);
    if address < 0x10000 || (size as usize) < crate::precompiled::HEAD {
        return None;
    }
    let mut head = [0u8; crate::precompiled::HEAD];
    crate::host::read_into(address as *const u8, &mut head).then_some(())?;
    crate::precompiled::lookup(&head, stages)
}

/// Device method 0x218: a compute pipeline from precompiled console code,
/// `(desc, iid, out)`. The code at description words 5 (address) and 6
/// (size) is looked up among the title's containers ([`crate::precompiled`])
/// and made as `CreateComputePipelineState` would. VIctory-Fusion, from
/// Whiplash-NVIDIA: every such call failed before (the title went without
/// the pipeline; 2,048 and more calls a run).
pub(crate) extern "system" fn create_precompiled_compute(
    _: This,
    desc: *const u8,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    if !out.is_null() {
        // SAFETY: the title's out pointer.
        unsafe { *out = std::ptr::null() };
    }
    #[cfg(windows)]
    {
        if !crate::precompiled::on(0x218) {
            missed(0x218, "VICTORY_PRECOMPILED");
            return E_NOTIMPL;
        }
        let Some(w) = words::<12>(desc) else {
            missed(0x218, "description unreadable");
            return E_INVALIDARG;
        };
        match precompiled_code(&w, 5, &["Cs"]) {
            Some(("Cs", hash)) => {
                if let Some(shader) = indexed_shader("compute", hash, || crate::precompiled::read_container(hash)) {
                    static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    if made <= 2 || made.is_power_of_two() {
                        tracing::info!(made, shader = %shader.hash, "a precompiled compute pipeline is made from its indexed container");
                    }
                    return hand_out(vec![shader], None, iid, out);
                }
                missed(0x218, "indexed container missing or corrupt");
            }
            Some((stage, _)) => missed(0x218, &format!("code found in a container of stage {stage}")),
            None => missed(0x218, "code not in the precompiled index (`victory shaders` fills it)"),
        }
    }
    #[cfg(not(windows))]
    let _ = (desc, iid);
    E_NOTIMPL
}

/// Device method 0x1c8: a graphics pipeline from precompiled console code,
/// `(desc, iid, out)`. Words 1/2 are the register block, 3/4 the input
/// layout block, then two (code, length, map, length) records at words 5
/// and 9. Host pipelines are made per set of bound target formats
/// ([`host_pipeline_for`]). VIctory-Fusion, from Whiplash-NVIDIA: every
/// such call failed before (the title went without the pipeline; 16,384 and
/// more calls a run). Only with `VICTORY_PRECOMPILED=1` or `graphics`
/// ([`crate::precompiled::on`]): the picture is not right with them yet.
pub(crate) extern "system" fn create_precompiled_graphics(
    _: This,
    desc: *const u8,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    if !out.is_null() {
        // SAFETY: the title's out pointer.
        unsafe { *out = std::ptr::null() };
    }
    #[cfg(windows)]
    {
        if !crate::precompiled::on(0x1c8) {
            missed(0x1c8, "VICTORY_PRECOMPILED");
            return E_NOTIMPL;
        }
        // The title's producer copies 0x108 bytes (33 words) into each graphics
        // node: after the two records of the short layout come five more, where
        // the vertex or mesh program of the pixel-only short descriptions is
        // (every 0x1c8 call of the Whiplash runs of 2026-11-30 found only a pixel
        // program in the first 13 words). `VICTORY_NATIVE_GRAPHICS_WORDS=13`
        // reads only those, as Whiplash does by default.
        static WORDS: OnceLock<usize> = OnceLock::new();
        let wide = *WORDS.get_or_init(|| {
            if std::env::var("VICTORY_NATIVE_GRAPHICS_WORDS").as_deref() == Ok("13") { 13 } else { 33 }
        }) == 33;
        if wide && let Some(w) = words::<33>(desc) {
            return native_graphics(&w, iid, out);
        }
        let Some(w) = words::<13>(desc) else {
            missed(0x1c8, "description unreadable");
            return E_INVALIDARG;
        };
        native_graphics(&w, iid, out)
    }
    #[cfg(not(windows))]
    {
        let _ = (desc, iid);
        E_NOTIMPL
    }
}

/// Captured cable, terrain and character mesh register blocks of the 33-word
/// layout have different lengths but the same 21-dword prefix before the
/// common state: where the state starts (Whiplash-NVIDIA).
#[cfg(windows)]
fn native_register_offset(extended: bool, stage: &str, regs: &[u8]) -> usize {
    if !extended || stage != "mesh" || !matches!(regs.len(), 0x1e0 | 0x1e8 | 0x1f0) {
        return 0;
    }
    let word = |i: usize| u32::from_le_bytes([regs[i * 4], regs[i * 4 + 1], regs[i * 4 + 2], regs[i * 4 + 3]]);
    if word(60) == 0x0008_0000 && (word(61) & !3) == 0x0020_1a40 && word(93) == 0x0010_0000 { 21 * 4 } else { 0 }
}

#[cfg(windows)]
fn native_graphics(w: &[u64], iid: *const Iid, out: *mut This) -> HRESULT {
    let block = |at: usize, most: u64| -> Option<Vec<u8>> {
        let (address, size) = (w[at], w[at + 1]);
        if address < 0x10000 || size == 0 || size > most {
            return None;
        }
        let mut bytes = vec![0u8; size as usize];
        crate::host::read_into(address as *const u8, &mut bytes).then_some(bytes)
    };
    let Some(mut regs) = block(1, 0x1000) else {
        missed(0x1c8, "register block unreadable");
        return E_INVALIDARG;
    };
    let mut geometry: Option<Arc<Shader>> = None;
    let mut pixel: Option<Arc<Shader>> = None;
    let mut found = Vec::new();
    // Whether the five records after the short layout were read as records.
    let mut extended = w.len() == 33;
    for (i, record) in w[5..].chunks_exact(4).enumerate() {
        let at = 5 + 4 * i;
        if at >= 13 {
            if record.iter().all(|&word| word == 0) {
                continue;
            }
            // The extended records come from the same native tuple routine:
            // code, its length, its map, the map's length. Anything else is not
            // a record (a shorter node): the extended part is not read, and the
            // short layout's records decide as before.
            let mut marker = [0u8; 4];
            if record[0] < 0x10000
                || !(crate::precompiled::HEAD as u64..=8 << 20).contains(&record[1])
                || record[2] < 0x10000
                || !(4..=8 << 20).contains(&record[3])
                || !crate::host::read_into(record[2] as *const u8, &mut marker)
            {
                extended = false;
                break;
            }
        } else if record[0] == 0 {
            continue;
        }
        match precompiled_code(w, at, &["Vs", "Ms", "Ps"]) {
            Some((stage @ ("Vs" | "Ms" | "Ps"), hash)) => {
                let role = match stage {
                    "Vs" => "vertex",
                    "Ms" => "mesh",
                    _ => "pixel",
                };
                let Some(c) = indexed_shader(role, hash, || crate::precompiled::read_container(hash)) else {
                    missed(0x1c8, "indexed container missing or corrupt");
                    return E_NOTIMPL;
                };
                found.push((at, stage, c.hash.clone()));
                let slot = if stage == "Ps" { &mut pixel } else { &mut geometry };
                if slot.replace(c).is_some() {
                    missed(0x1c8, "duplicate or conflicting native graphics stages");
                    return E_NOTIMPL;
                }
            }
            Some((stage, _)) => {
                missed(0x1c8, &format!("code found in a container of stage {stage}"));
                return E_NOTIMPL;
            }
            None => {
                missed(0x1c8, "code not in the precompiled index (`victory shaders` fills it)");
                return E_NOTIMPL;
            }
        }
    }
    let Some(geometry) = geometry else {
        let stages: Vec<&str> = found.iter().map(|(_, s, _)| *s).collect();
        missed(
            0x1c8,
            &format!("no vertex or mesh program (found {})", if stages.is_empty() { "none".to_owned() } else { stages.join("+") }),
        );
        static SHOWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if SHOWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 6 {
            tracing::warn!(extended, description = format_args!("{w:x?}"), ?found, "a precompiled pipeline without a vertex or mesh program: its words");
        }
        return E_NOTIMPL;
    };
    let offset = native_register_offset(extended, geometry.stage, &regs);
    if offset != 0 {
        regs.drain(..offset);
    }
    let layout = if geometry.stage == "mesh" {
        // A whole (33-word) description may leave the pixel program out for a
        // depth-only draw; a short one may only not have read it.
        if pixel.is_none() && !extended {
            missed(0x1c8, "native mesh description has unread pixel-stage slots");
            return E_NOTIMPL;
        }
        Vec::new()
    } else {
        block(3, 0x4000).unwrap_or_default()
    };
    let mut shaders = vec![geometry];
    shaders.extend(pixel);
    let variants = Variants { regs, layout, made: Mutex::new(HashMap::new()) };
    static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    if made <= 2 || made.is_power_of_two() {
        tracing::info!(made, shaders = ?shaders, "a precompiled graphics pipeline is made from its indexed containers");
    }
    hand_out_with(shaders, None, Some(Box::new(variants)), iid, out)
}

/// Device method 0x1f0: the plain compute description plus console
/// extensions `(desc, extension count, extensions, iid, out)`.
/// shortcut: the extensions (console shader settings) are ignored, as is
/// the rest of the description.
pub(crate) extern "system" fn create_compute_x(
    this: This,
    desc: *const ComputeHead,
    _extensions: u32,
    _extended: *const u8,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    create_compute(this, desc, iid, out)
}

/// A pipeline described as a stream: its size and the subobjects, each a
/// type then its data, padded to 8 bytes.
#[repr(C)]
pub(crate) struct StreamDesc {
    size: usize,
    stream: *const u8,
}

/// A subobject type's size (type included), and the stage it is if it is a
/// shader. The console numbers amplification and mesh shaders 23 and 24
/// (PC: 24 and 25); its own types from 25 on are not sized yet.
fn subobject(kind: u32) -> Option<(usize, Option<&'static str>)> {
    let stage = |name| Some((24, Some(name)));
    match kind {
        1 => stage("vertex"),
        2 => stage("pixel"),
        3 => stage("domain"),
        4 => stage("hull"),
        5 => stage("geometry"),
        6 => stage("compute"),
        23 => stage("amplification"),
        24 => stage("mesh"),
        0 => Some((16, None)),
        12 | 19 => Some((24, None)),
        7 | 15 => Some((40, None)),
        8 => Some((336, None)),
        10 => Some((48, None)),
        11 => Some((56, None)),
        17 => Some((16, None)),
        21 => Some((64, None)),
        22 => Some((32, None)),
        9 | 13 | 14 | 16 | 18 | 20 => Some((8, None)),
        _ => None,
    }
}

/// Device method: a pipeline from a stream; the shaders are kept, and the
/// graphics state for the host pipeline.
pub(crate) extern "system" fn create_stream(
    _: This,
    desc: *const StreamDesc,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    // SAFETY: the title passes a description (null is tolerated).
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    if desc.stream.is_null() {
        return E_INVALIDARG;
    }
    let mut shaders = Vec::new();
    #[cfg(windows)]
    let mut graphics = host::GraphicsState::default();
    let mut at = 0;
    while at + 8 <= desc.size {
        // SAFETY: inside the stream the title passes.
        let kind = unsafe { desc.stream.add(at).cast::<u32>().read_unaligned() };
        let Some((size, stage)) = subobject(kind) else {
            tracing::warn!(
                kind,
                at,
                "pipeline subobject of unknown size; the rest is ignored"
            );
            break;
        };
        if let Some(stage) = stage {
            // SAFETY: a shader subobject has its bytecode at +8.
            let code = unsafe { &*desc.stream.add(at + 8).cast::<Bytecode>() };
            shaders.extend(copy(stage, code));
        }
        #[cfg(windows)]
        // SAFETY: a whole subobject of this kind lies at `at`.
        unsafe {
            graphics.read(kind, desc.stream.add(at))
        };
        at += size;
    }
    hand_out(
        shaders,
        #[cfg(windows)]
        Some(Box::new(graphics)),
        iid,
        out,
    )
}

extern "system" fn query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    let found = object::is(iid, &PIPELINE_IIDS).then_some(this);
    object::answer(PIPELINE, iid, found, out)
}
extern "system" fn release(this: This) -> u32 {
    object::release_boxed::<Pipeline>(this)
}

/// IUnknown 3, object 4, device child 1, pipeline 3.
static FUNCTIONS: Table<24> = {
    let mut f = object::d3d12_object(object::missing_table::<PIPELINE, 24>());
    f[0] = query as *const ();
    f[2] = release as *const ();
    f[7] = object::parent_device as *const (); // 0x38
    Table(f)
};

#[cfg(windows)]
pub(crate) mod host;
#[cfg(windows)]
pub mod known;
#[cfg(windows)]
mod library;
#[cfg(windows)]
pub(crate) mod samplers;
#[cfg(windows)]
mod make;

/// Lets the pipeline library's mapped file go from memory when no pipeline
/// has loaded for a while (`library::trim`); called by the host's sweep.
#[cfg(windows)]
pub(crate) fn trim_library() {
    library::trim();
}

/// The pipeline library's part of the report when the host device is
/// removed (`library::removal_note`).
#[cfg(windows)]
pub(crate) fn library_removal_note() -> String {
    library::removal_note()
}

/// Keeps compiled host pipelines, and the list of title pipelines to start
/// early, in `dir` (a folder of the cache) across runs.
#[cfg(windows)]
pub fn use_pipeline_cache(dir: std::path::PathBuf) {
    library::use_pipeline_cache(dir);
}

/// Saves the pipeline cache now if anything was added (at the end of a run).
#[cfg(windows)]
pub fn save_pipeline_cache() {
    library::save(true);
}

#[cfg(test)]
mod tests {
    #[cfg(all(windows, feature = "diagnostics"))]
    #[test]
    fn skip_hashes_accepts_full_hashes_only() {
        assert!(super::parse_skip_hashes(" , ").is_empty());
        assert_eq!(
            super::parse_skip_hashes(" 0123456789ABCDEF, 0123456789abcde, xyz, 0011223344556677,"),
            ["0123456789abcdef", "0011223344556677"]
        );
    }

    use super::*;
    use crate::object::{S_OK, slot};

    fn shaders(p: This) -> Vec<(&'static str, Vec<u8>)> {
        pipeline(p)
            .shaders
            .iter()
            .map(|s| (s.stage, s.container.clone()))
            .collect()
    }

    #[test]
    fn pipelines_keep_their_shaders() {
        let (vs, ps) = ([1u8, 2, 3], [4u8; 5]);
        let none = || Bytecode {
            code: std::ptr::null(),
            size: 0,
        };
        let desc = GraphicsHead {
            root: std::ptr::null(),
            stages: [
                Bytecode {
                    code: vs.as_ptr(),
                    size: vs.len(),
                },
                Bytecode {
                    code: ps.as_ptr(),
                    size: ps.len(),
                },
                none(),
                none(),
                none(),
            ],
        };
        let mut p = std::ptr::null();
        assert_eq!(
            create_graphics(std::ptr::null(), &desc, &PIPELINE_IIDS[0], &mut p),
            S_OK
        );
        assert_eq!(
            shaders(p),
            [("vertex", vs.to_vec()), ("pixel", ps.to_vec())]
        );
        // A second pipeline with the same pixel shader shares its container.
        let mut q = std::ptr::null();
        create_graphics(std::ptr::null(), &desc, &PIPELINE_IIDS[0], &mut q);
        assert!(Arc::ptr_eq(
            &pipeline(p).shaders[1],
            &pipeline(q).shaders[1]
        ));
        assert_eq!(slot::<extern "system" fn(This) -> u32>(p, 0x10)(p), 0);
    }

    /// The stream layout the title builds (title+0x86f090): root
    /// signature, five shader slots (the first a mesh shader), blend, sample
    /// mask, rasterizer, depth-stencil 1, sample description, input layout,
    /// topology, render target and depth formats: 0x2b0 bytes.
    #[test]
    fn streams_yield_their_shaders() {
        let (ms, ps) = ([9u8; 7], [4u8; 5]);
        let mut stream = vec![0u8; 0x2b0];
        let mut put = |at: usize, v: u64| stream[at..at + 8].copy_from_slice(&v.to_le_bytes());
        for (at, kind) in [
            (0x10, 24),
            (0x28, 2),
            (0x40, 3),
            (0x58, 4),
            (0x70, 5),
            (0x88, 8),
            (0x1d8, 9),
            (0x1e0, 10),
            (0x210, 21),
            (0x250, 17),
            (0x260, 12),
            (0x278, 14),
            (0x280, 15),
            (0x2a8, 16),
        ] {
            put(at, kind);
        }
        put(0x18, ms.as_ptr() as u64);
        put(0x20, ms.len() as u64);
        put(0x30, ps.as_ptr() as u64);
        put(0x38, ps.len() as u64);
        // Topology type 3 (triangles), one render target of format 28.
        put(0x278, 14 | 3 << 32);
        put(0x280, 15 | 28 << 32);
        put(0x2a0, 1 << 32);
        let desc = StreamDesc {
            size: stream.len(),
            stream: stream.as_ptr(),
        };
        let mut p = std::ptr::null();
        let hr = create_stream(std::ptr::null(), &desc, &PIPELINE_IIDS[0], &mut p);
        assert_eq!(hr, S_OK);
        assert_eq!(shaders(p), [("mesh", ms.to_vec()), ("pixel", ps.to_vec())]);
        #[cfg(windows)]
        {
            let g = pipeline(p).host.graphics.as_deref().unwrap();
            assert_eq!(g.topology.0, 3);
            assert_eq!(
                (g.targets.NumRenderTargets, g.targets.RTFormats[0].0),
                (1, 28)
            );
        }
    }
}
