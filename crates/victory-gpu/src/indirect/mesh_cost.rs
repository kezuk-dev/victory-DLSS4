//! What a mesh draw costs on the card, the way the layer runs the title's
//! (ignored: a measurement on the machine's own card):
//!
//! `cargo test -p victory-gpu --release --lib -- --ignored mesh_command_cost --nocapture`
//!
//! with `VICTORY_BENCH_MESH=<folder>` holding `culled.cso`, `small.cso`,
//! `loaded.cso` and `shade.cso`: the programs of the same names in the
//! bench's `mesh.hlsl` (next to these files), compiled with the Windows
//! SDK's `dxc -T ms_6_5` / `-T ps_6_5`. Without it the test does nothing.
//!
//! The title's world frame has about 5,100 indirect mesh executions of
//! about 5 groups each; in a timing run they take about 4 us each on an RTX
//! 4060 Ti, where a bare draw takes 0.02 us (`bare_cost`). This times such
//! executions with the translation's form of output (the declared maxima,
//! every primitive culled), with the program's own counts, and with two
//! dependent loads from the PC's memory or from the card's.

use std::ffi::c_void;
use std::path::PathBuf;

use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::Interface;

use crate::host::transition;

/// Executions timed in one run.
const COMMANDS: u32 = 4000;
const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;
/// Bytes of the buffer the loading program reads (its addresses wrap in it).
const DATA: u64 = 1 << 20;
/// Bytes from one indirect record to the next: a root constant, then the
/// three group counts.
const STEP: u32 = 16;

/// A pipeline stream's subobject, aligned as `d3dx12.h` aligns them.
#[repr(C, align(8))]
struct Sub<T> {
    kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE,
    value: T,
}

#[repr(C)]
struct Stream {
    root: Sub<*mut c_void>,
    ms: Sub<D3D12_SHADER_BYTECODE>,
    ps: Sub<D3D12_SHADER_BYTECODE>,
    raster: Sub<D3D12_RASTERIZER_DESC>,
    depth: Sub<D3D12_DEPTH_STENCIL_DESC>,
    targets: Sub<D3D12_RT_FORMAT_ARRAY>,
}

/// Which mesh program.
#[derive(Clone, Copy, PartialEq)]
enum Program {
    Culled,
    Small,
    Loaded,
}

/// How the executions are recorded.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    /// `DispatchMesh` straight.
    Direct,
    /// One indirect execution of one record each.
    Indirect,
    /// The same, with the root constant set before each (the title binding
    /// something between its executions).
    RebindIndirect,
    /// One indirect execution of all the records, each setting the root
    /// constant then dispatching.
    Joined,
}

struct Rig {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList6,
    fence: ID3D12Fence,
    submitted: u64,
    event: HANDLE,
    root: ID3D12RootSignature,
    pipelines: Vec<(Program, ID3D12PipelineState)>,
    target: D3D12_CPU_DESCRIPTOR_HANDLE,
    _target: ID3D12Resource,
    _rtvs: ID3D12DescriptorHeap,
    pc_data: ID3D12Resource,
    card_data: ID3D12Resource,
    /// Records of 5, 1 and 50 groups, [`COMMANDS`] each, in the card's memory.
    records: [ID3D12Resource; 3],
    plain: ID3D12CommandSignature,
    with_constant: ID3D12CommandSignature,
    stamps: ID3D12QueryHeap,
    back: ID3D12Resource,
    card: String,
}

fn buffer(device: &ID3D12Device, size: u64, heap: D3D12_HEAP_PROPERTIES, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let mut out: Option<ID3D12Resource> = None;
    // SAFETY: plain buffer creation.
    unsafe {
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut out)
            .unwrap();
    }
    out.unwrap()
}

fn kind(kind: D3D12_HEAP_TYPE) -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() }
}

/// The PC's memory, cached for the CPU: where the layer keeps the title's
/// own memory the card reads (`Host::shared_buffer`).
fn pc() -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_CUSTOM,
        CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
        MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
        ..Default::default()
    }
}

fn signature(device: &ID3D12Device, root: &ID3D12RootSignature, constant: bool) -> ID3D12CommandSignature {
    let mut arguments = Vec::new();
    if constant {
        let mut a = D3D12_INDIRECT_ARGUMENT_DESC {
            Type: D3D12_INDIRECT_ARGUMENT_TYPE_CONSTANT,
            ..Default::default()
        };
        a.Anonymous.Constant = D3D12_INDIRECT_ARGUMENT_DESC_0_1 {
            RootParameterIndex: 0,
            DestOffsetIn32BitValues: 0,
            Num32BitValuesToSet: 1,
        };
        arguments.push(a);
    }
    arguments.push(D3D12_INDIRECT_ARGUMENT_DESC {
        Type: D3D12_INDIRECT_ARGUMENT_TYPE_DISPATCH_MESH,
        ..Default::default()
    });
    let mut out: Option<ID3D12CommandSignature> = None;
    // SAFETY: the description points at live data.
    unsafe {
        device
            .CreateCommandSignature(
                &D3D12_COMMAND_SIGNATURE_DESC {
                    ByteStride: STEP,
                    NumArgumentDescs: arguments.len() as u32,
                    pArgumentDescs: arguments.as_ptr(),
                    NodeMask: 0,
                },
                if constant { Some(root) } else { None },
                &mut out,
            )
            .unwrap();
    }
    out.unwrap()
}

impl Rig {
    fn new(folder: &std::path::Path) -> Option<Self> {
        let read = |name: &str| std::fs::read(folder.join(name)).ok();
        let shade = read("shade.cso")?;
        let programs = [
            (Program::Culled, read("culled.cso")?),
            (Program::Small, read("small.cso")?),
            (Program::Loaded, read("loaded.cso")?),
        ];
        // SAFETY: plain object creation on a device of our own; every
        // pointer handed over outlives the call it is handed to.
        unsafe {
            let mut device: Option<ID3D12Device> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device).ok()?;
            let device = device?;
            let mut options = D3D12_FEATURE_DATA_D3D12_OPTIONS7::default();
            device
                .CheckFeatureSupport(
                    D3D12_FEATURE_D3D12_OPTIONS7,
                    (&raw mut options).cast(),
                    std::mem::size_of_val(&options) as u32,
                )
                .ok()?;
            if options.MeshShaderTier == D3D12_MESH_SHADER_TIER_NOT_SUPPORTED {
                return None;
            }
            let desc = windows::Win32::Graphics::Dxgi::CreateDXGIFactory2::<windows::Win32::Graphics::Dxgi::IDXGIFactory4>(
                windows::Win32::Graphics::Dxgi::DXGI_CREATE_FACTORY_FLAGS(0),
            )
            .and_then(|f| f.EnumAdapterByLuid::<windows::Win32::Graphics::Dxgi::IDXGIAdapter1>(device.GetAdapterLuid()))
            .ok()?
            .GetDesc1()
            .ok()?;
            let card = String::from_utf16_lossy(&desc.Description).trim_end_matches('\0').to_owned();
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .ok()?;
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).ok()?;
            let list: ID3D12GraphicsCommandList = device
                .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                .ok()?;
            let list: ID3D12GraphicsCommandList6 = list.cast().ok()?;
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).ok()?;
            let event = CreateEventW(None, false, false, None).ok()?;
            let root: ID3D12RootSignature = device.CreateRootSignature(0, &shade[..]).ok()?;

            let device2: ID3D12Device2 = device.cast().ok()?;
            let code = |bytes: &[u8]| D3D12_SHADER_BYTECODE {
                pShaderBytecode: bytes.as_ptr().cast(),
                BytecodeLength: bytes.len(),
            };
            let mut pipelines = Vec::new();
            for (program, ms) in &programs {
                let mut formats = [DXGI_FORMAT(0); 8];
                formats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
                let mut stream = Stream {
                    root: Sub { kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, value: root.as_raw() },
                    ms: Sub { kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS, value: code(ms) },
                    ps: Sub { kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, value: code(&shade) },
                    raster: Sub {
                        kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER,
                        value: D3D12_RASTERIZER_DESC {
                            FillMode: D3D12_FILL_MODE_SOLID,
                            CullMode: D3D12_CULL_MODE_NONE,
                            DepthClipEnable: true.into(),
                            ..Default::default()
                        },
                    },
                    depth: Sub {
                        kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL,
                        value: D3D12_DEPTH_STENCIL_DESC::default(),
                    },
                    targets: Sub {
                        kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS,
                        value: D3D12_RT_FORMAT_ARRAY { RTFormats: formats, NumRenderTargets: 1 },
                    },
                };
                let pso: ID3D12PipelineState = device2
                    .CreatePipelineState(&D3D12_PIPELINE_STATE_STREAM_DESC {
                        SizeInBytes: std::mem::size_of::<Stream>(),
                        pPipelineStateSubobjectStream: (&raw mut stream).cast(),
                    })
                    .ok()?;
                pipelines.push((*program, pso));
            }

            // The target.
            let target = {
                let desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: u64::from(WIDTH),
                    Height: HEIGHT,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                    ..Default::default()
                };
                let mut out: Option<ID3D12Resource> = None;
                device
                    .CreateCommittedResource(
                        &kind(D3D12_HEAP_TYPE_DEFAULT),
                        D3D12_HEAP_FLAG_NONE,
                        &desc,
                        D3D12_RESOURCE_STATE_RENDER_TARGET,
                        None,
                        &mut out,
                    )
                    .ok()?;
                out?
            };
            let rtvs: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: 1,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                    NodeMask: 0,
                })
                .ok()?;
            let handle = rtvs.GetCPUDescriptorHandleForHeapStart();
            device.CreateRenderTargetView(&target, None, handle);

            // The loading program's words: indices that scatter its second
            // load over the buffer.
            let words: Vec<u32> = (0..(DATA / 4) as u32).map(|k| k.wrapping_mul(7919) % (DATA as u32 / 16)).collect();
            let pc_data = buffer(&device, DATA, pc(), D3D12_RESOURCE_STATE_COMMON);
            let mut at = std::ptr::null_mut();
            pc_data.Map(0, None, Some(&mut at)).ok()?;
            std::ptr::copy_nonoverlapping(words.as_ptr(), at.cast::<u32>(), words.len());
            pc_data.Unmap(0, None);
            let card_data = buffer(&device, DATA, kind(D3D12_HEAP_TYPE_DEFAULT), D3D12_RESOURCE_STATE_COPY_DEST);

            // Records: a constant (the execution's number), then groups.
            let record_bytes = u64::from(COMMANDS) * u64::from(STEP);
            let upload = buffer(&device, DATA + 3 * record_bytes, kind(D3D12_HEAP_TYPE_UPLOAD), D3D12_RESOURCE_STATE_GENERIC_READ);
            upload.Map(0, None, Some(&mut at)).ok()?;
            std::ptr::copy_nonoverlapping(words.as_ptr(), at.cast::<u32>(), words.len());
            for (n, groups) in [5u32, 1, 50].into_iter().enumerate() {
                let base = at.cast::<u8>().add(DATA as usize + n * record_bytes as usize).cast::<u32>();
                for i in 0..COMMANDS as usize {
                    for (w, word) in [i as u32, groups, 1, 1].into_iter().enumerate() {
                        base.add(i * (STEP as usize / 4) + w).write(word);
                    }
                }
            }
            upload.Unmap(0, None);
            let records = [0, 1, 2].map(|_| buffer(&device, record_bytes, kind(D3D12_HEAP_TYPE_DEFAULT), D3D12_RESOURCE_STATE_COPY_DEST));
            list.CopyBufferRegion(&card_data, 0, &upload, 0, DATA);
            let mut moves = vec![transition(
                &card_data,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
            )];
            for (n, r) in records.iter().enumerate() {
                list.CopyBufferRegion(r, 0, &upload, DATA + n as u64 * record_bytes, record_bytes);
                moves.push(transition(r, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_INDIRECT_ARGUMENT));
            }
            list.ResourceBarrier(&moves);

            let plain = signature(&device, &root, false);
            let with_constant = signature(&device, &root, true);
            let stamps: ID3D12QueryHeap = {
                let mut out: Option<ID3D12QueryHeap> = None;
                device
                    .CreateQueryHeap(
                        &D3D12_QUERY_HEAP_DESC {
                            Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                            Count: 2,
                            NodeMask: 0,
                        },
                        &mut out,
                    )
                    .ok()?;
                out?
            };
            let back = buffer(&device, 16, kind(D3D12_HEAP_TYPE_READBACK), D3D12_RESOURCE_STATE_COPY_DEST);
            let mut rig = Rig {
                device,
                queue,
                allocator,
                list,
                fence,
                submitted: 0,
                event,
                root,
                pipelines,
                target: handle,
                _target: target,
                _rtvs: rtvs,
                pc_data,
                card_data,
                records,
                plain,
                with_constant,
                stamps,
                back,
                card,
            };
            rig.finish();
            drop(upload);
            Some(rig)
        }
    }

    /// Runs what is recorded and waits for it; the list opens again.
    fn finish(&mut self) {
        self.submitted += 1;
        // SAFETY: our list, queue and fence; the allocator is reset only
        // after the card finished everything recorded from it.
        unsafe {
            self.list.Close().unwrap();
            self.queue.ExecuteCommandLists(&[Some(self.list.cast::<ID3D12CommandList>().unwrap())]);
            self.queue.Signal(&self.fence, self.submitted).unwrap();
            self.fence.SetEventOnCompletion(self.submitted, self.event).unwrap();
            WaitForSingleObject(self.event, INFINITE);
            self.allocator.Reset().unwrap();
            self.list.Reset(&self.allocator, None).unwrap();
        }
    }

    /// [`COMMANDS`] executions of `program` in `form`, of `groups` (5, 1
    /// or 50) groups each, reading the PC's memory or the card's: the
    /// microseconds one took on the card.
    fn time(&mut self, program: Program, form: Form, groups: u32, card_data: bool) -> f64 {
        let records = &self.records[match groups {
            1 => 1,
            50 => 2,
            _ => 0,
        }];
        let pso = &self.pipelines.iter().find(|(p, _)| *p == program).unwrap().1;
        let data = if card_data { &self.card_data } else { &self.pc_data };
        let l = &self.list;
        // SAFETY: an open list; live objects; the records and the data are
        // in the states recorded at the start.
        unsafe {
            l.SetGraphicsRootSignature(&self.root);
            l.SetPipelineState(pso);
            l.OMSetRenderTargets(1, Some(&self.target), false, None);
            l.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: WIDTH as f32,
                Height: HEIGHT as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]);
            l.RSSetScissorRects(&[RECT {
                left: 0,
                top: 0,
                right: WIDTH as i32,
                bottom: HEIGHT as i32,
            }]);
            l.SetGraphicsRoot32BitConstant(0, 0, 0);
            l.SetGraphicsRootShaderResourceView(1, data.GetGPUVirtualAddress());
            l.EndQuery(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            match form {
                Form::Direct => {
                    for i in 0..COMMANDS {
                        if program == Program::Loaded {
                            l.SetGraphicsRoot32BitConstant(0, i, 0);
                        }
                        l.DispatchMesh(groups, 1, 1);
                    }
                }
                Form::Indirect | Form::RebindIndirect => {
                    for i in 0..COMMANDS {
                        if form == Form::RebindIndirect {
                            l.SetGraphicsRoot32BitConstant(0, i, 0);
                        }
                        // The group counts of record i (past its constant).
                        l.ExecuteIndirect(&self.plain, 1, records, u64::from(i * STEP + 4), None, 0);
                    }
                }
                Form::Joined => l.ExecuteIndirect(&self.with_constant, COMMANDS, records, 0, None, 0),
            }
            l.EndQuery(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            l.ResolveQueryData(&self.stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &self.back, 0);
        }
        self.finish();
        // SAFETY: the readback buffer, after the card wrote it.
        unsafe {
            let mut at = std::ptr::null_mut();
            self.back.Map(0, Some(&D3D12_RANGE { Begin: 0, End: 16 }), Some(&mut at)).unwrap();
            let stamps = std::slice::from_raw_parts(at.cast::<u64>(), 2).to_vec();
            self.back.Unmap(0, None);
            let frequency = self.queue.GetTimestampFrequency().unwrap_or(1).max(1);
            stamps[1].saturating_sub(stamps[0]) as f64 * 1e6 / frequency as f64 / f64::from(COMMANDS)
        }
    }

    /// The least of five runs of [`Rig::time`].
    fn least(&mut self, program: Program, form: Form, groups: u32, card_data: bool) -> f64 {
        (0..5).map(|_| self.time(program, form, groups, card_data)).fold(f64::MAX, f64::min)
    }
}

#[test]
#[ignore]
fn mesh_command_cost() {
    let Some(folder) = std::env::var_os("VICTORY_BENCH_MESH").map(PathBuf::from) else {
        eprintln!("VICTORY_BENCH_MESH unset: nothing measured");
        return;
    };
    let Some(mut rig) = Rig::new(&folder) else {
        eprintln!("no card with mesh shaders, or the programs are missing in {}", folder.display());
        return;
    };
    let _ = &rig.device;
    use Form::*;
    use Program::*;
    let cases: [(&str, Program, Form, u32, bool); 13] = [
        ("(a) culled 128/128 (the translation's form), DispatchMesh of 5 groups", Culled, Direct, 5, true),
        ("(b) the same, each an indirect execution of one record", Culled, Indirect, 5, true),
        ("(c) the same, all the records in one indirect execution (a constant each)", Culled, Joined, 5, true),
        ("(d) the program's own counts (one triangle a group), indirect, 5 groups", Small, Indirect, 5, true),
        ("(e) culled, indirect, 1 group", Culled, Indirect, 1, true),
        ("(f) culled, indirect, 50 groups", Culled, Indirect, 50, true),
        ("(g) culled after 2 dependent loads from the CARD's memory, indirect, 5 groups", Loaded, Indirect, 5, true),
        ("(h) culled after 2 dependent loads from the PC's memory, indirect, 5 groups", Loaded, Indirect, 5, false),
        ("(i) (h) with a root constant set before each execution", Loaded, RebindIndirect, 5, false),
        ("(j) (h) as DispatchMesh straight", Loaded, Direct, 5, false),
        ("(k) (h) all in one indirect execution", Loaded, Joined, 5, false),
        ("(l) (h) with 50 groups", Loaded, Indirect, 50, false),
        ("(m) (g) with 50 groups", Loaded, Indirect, 50, true),
    ];
    let mut text = format!("mesh_command_cost on {} ({COMMANDS} executions a run, the least of 5 runs)\n", rig.card);
    for (what, program, form, groups, card) in cases {
        let us = rig.least(program, form, groups, card);
        text += &format!("  {us:>8.3} us an execution: {what}\n");
    }
    eprint!("{text}");
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let _ = std::fs::write(PathBuf::from(local).join("victory").join("mesh-cost.txt"), &text);
    }
}
