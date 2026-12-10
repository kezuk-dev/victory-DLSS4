//! Static samplers made in a fixed order before anything else, so that
//! pipelines with static samplers can be kept in the pipeline library again
//! (`VICTORY_FIXED_SAMPLERS=0`: they are made at every run, as before).
//!
//! The card's driver (NVIDIA) keeps static samplers in a table of its own,
//! one entry per distinct sampler, in the order the process first makes
//! each, and puts the entries' places into the compiled pipeline. A pipeline
//! loaded from the library in another process kept the places of the one
//! that stored it, and read through other samplers (see
//! `library::with_static_samplers`): those pipelines were left out of the
//! library and made at every run, some 1,700 a run, the longest of them in
//! the middle of the opening cutscene (a frame of 480 to 610 ms each time a
//! draw waited for one: timelines hitch.118-128, 2026-12-02).
//!
//! Here the samplers of earlier runs (a list kept beside the library, in the
//! order they first came) are made right after the device, before any root
//! signature, in that order, and kept for the whole run: each has the same
//! place in every run. Measured with `examples/lut3d_probe.rs` on an RTX 4060
//! Ti: a pipeline stored after its samplers were made first, then loaded in
//! a process that made the same samplers first and ten others after them,
//! filters as it should (`PRE=1`); loaded without them first, it reads its
//! tables unfiltered, as before. The driver shares an entry between root
//! signatures whatever the register.
//!
//! A pipeline goes through the library only if all its samplers were made at
//! the start; its name there holds a hash of the list up to the last of them
//! (which fixes their places), so a pipeline stored under another list is
//! never loaded. Samplers new to this run are added to the list for the next.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;

/// A sampler as the card sees it: filter, three address modes, mip bias,
/// anisotropy, comparison, border colour, lowest and highest level (floats
/// by their bits). Register, space and visibility are not part of it.
type State = [u32; 10];

/// The file beside the library, a line of ten hexadecimal words per sampler.
const FILE: &str = "static-samplers.txt";
/// Samplers made at the start, at most (the card's table holds 2,032).
const MOST: usize = 1024;
/// Samplers to a root signature of ours.
const CHUNK: usize = 16;

/// Whether static samplers are made at the start in a fixed order.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_FIXED_SAMPLERS").is_none_or(|v| v != "0"))
}

struct Fixed {
    /// Every sampler known, in the order they first came: the first `made`
    /// were made at the start, the rest came in this run.
    list: Vec<State>,
    at: HashMap<State, usize>,
    made: usize,
    /// For each of the first `made`: a hash of the list up to it.
    prefix: Vec<String>,
    /// The root signatures that hold the samplers made at the start.
    _kept: Vec<ID3D12RootSignature>,
    /// Samplers added since the last save.
    added: bool,
}

// SAFETY: D3D12 root signatures are free-threaded; the rest is plain data.
unsafe impl Send for Fixed {}

static FIXED: Mutex<Option<Fixed>> = Mutex::new(None);

pub(crate) fn state_of(s: &D3D12_STATIC_SAMPLER_DESC) -> State {
    [
        s.Filter.0 as u32,
        s.AddressU.0 as u32,
        s.AddressV.0 as u32,
        s.AddressW.0 as u32,
        s.MipLODBias.to_bits(),
        s.MaxAnisotropy,
        s.ComparisonFunc.0 as u32,
        s.BorderColor.0 as u32,
        s.MinLOD.to_bits(),
        s.MaxLOD.to_bits(),
    ]
}

fn desc_of(state: &State, register: u32) -> D3D12_STATIC_SAMPLER_DESC {
    D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER(state[0] as i32),
        AddressU: D3D12_TEXTURE_ADDRESS_MODE(state[1] as i32),
        AddressV: D3D12_TEXTURE_ADDRESS_MODE(state[2] as i32),
        AddressW: D3D12_TEXTURE_ADDRESS_MODE(state[3] as i32),
        MipLODBias: f32::from_bits(state[4]),
        MaxAnisotropy: state[5],
        ComparisonFunc: D3D12_COMPARISON_FUNC(state[6] as i32),
        BorderColor: D3D12_STATIC_BORDER_COLOR(state[7] as i32),
        MinLOD: f32::from_bits(state[8]),
        MaxLOD: f32::from_bits(state[9]),
        ShaderRegister: register,
        RegisterSpace: 0,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

/// The list in `text`: a sampler per line, malformed lines left out.
fn parse(text: &str) -> Vec<State> {
    text.lines()
        .filter_map(|line| {
            let words: Vec<u32> = line.split_whitespace().filter_map(|w| u32::from_str_radix(w, 16).ok()).collect();
            <[u32; 10]>::try_from(words).ok()
        })
        .collect()
}

fn text_of(list: &[State]) -> String {
    list.iter()
        .map(|s| s.iter().map(|w| format!("{w:08x}")).collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Hashes of the list up to each of its entries.
fn prefixes(list: &[State]) -> Vec<String> {
    let mut h = blake3::Hasher::new();
    list.iter()
        .map(|s| {
            for w in s {
                h.update(&w.to_le_bytes());
            }
            h.finalize().to_hex()[..16].to_owned()
        })
        .collect()
}

/// Right after the device is made, before any root signature: the samplers
/// of earlier runs, made in their order and kept.
pub(crate) fn prepare(device: &ID3D12Device) {
    if !on() {
        return;
    }
    let mut fixed = FIXED.lock().unwrap_or_else(|e| e.into_inner());
    if fixed.is_some() {
        return;
    }
    let Some(dir) = super::library::folder() else {
        tracing::info!("static samplers not made first: no pipeline folder yet (pipelines with them are made every run)");
        return;
    };
    let mut list = std::fs::read_to_string(dir.join(FILE)).map(|t| parse(&t)).unwrap_or_default();
    // (One entry per sampler.)
    let mut seen = std::collections::HashSet::new();
    list.retain(|s| seen.insert(*s));
    list.truncate(MOST);
    let mut kept = Vec::new();
    let mut made = 0;
    for chunk in list.chunks(CHUNK) {
        let descs: Vec<D3D12_STATIC_SAMPLER_DESC> = chunk.iter().enumerate().map(|(i, s)| desc_of(s, i as u32)).collect();
        match root_signature(device, &descs) {
            Ok(root) => {
                kept.push(root);
                made += chunk.len();
            }
            Err(e) => {
                // The places of those after it would not be known: none are
                // counted made from here on.
                tracing::warn!(error = %e, made, "a root signature of static samplers was refused; the rest are not made first");
                break;
            }
        }
    }
    list.truncate(made);
    let at = list.iter().enumerate().map(|(i, s)| (*s, i)).collect();
    let prefix = prefixes(&list);
    tracing::info!(made, "static samplers made first in a fixed order (VICTORY_FIXED_SAMPLERS=0: not)");
    *fixed = Some(Fixed { list, at, made, prefix, _kept: kept, added: false });
}

fn root_signature(device: &ID3D12Device, samplers: &[D3D12_STATIC_SAMPLER_DESC]) -> windows::core::Result<ID3D12RootSignature> {
    let desc = D3D12_VERSIONED_ROOT_SIGNATURE_DESC {
        Version: D3D_ROOT_SIGNATURE_VERSION_1_1,
        Anonymous: D3D12_VERSIONED_ROOT_SIGNATURE_DESC_0 {
            Desc_1_1: D3D12_ROOT_SIGNATURE_DESC1 {
                NumStaticSamplers: samplers.len() as u32,
                pStaticSamplers: samplers.as_ptr(),
                ..Default::default()
            },
        },
    };
    // SAFETY: the description points at a live array; the blob is read in
    // full before it is released.
    unsafe {
        let mut blob: Option<ID3DBlob> = None;
        D3D12SerializeVersionedRootSignature(&desc, &mut blob, None)?;
        let blob = blob.ok_or_else(windows::core::Error::empty)?;
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes)
    }
}

/// For a pipeline whose root signature has `samplers` (not none): what its
/// name in the library is given if all of them were made at the start (a
/// hash of the list up to the last of them), `None` if one was not (it is
/// added to the list for the next run): then it skips the library.
pub(crate) fn tag(samplers: &[D3D12_STATIC_SAMPLER_DESC]) -> Option<String> {
    let mut guard = FIXED.lock().unwrap_or_else(|e| e.into_inner());
    let fixed = guard.as_mut()?;
    let mut last = 0;
    let mut all = true;
    for s in samplers {
        let state = state_of(s);
        match fixed.at.get(&state) {
            Some(&i) if i < fixed.made => last = last.max(i),
            Some(_) => all = false,
            None => {
                all = false;
                if fixed.list.len() < MOST {
                    fixed.at.insert(state, fixed.list.len());
                    fixed.list.push(state);
                    fixed.added = true;
                }
            }
        }
    }
    all.then(|| fixed.prefix[last].clone())
}

/// Writes the list if samplers were added in this run.
pub(crate) fn save(dir: &std::path::Path) {
    let text = {
        let mut guard = FIXED.lock().unwrap_or_else(|e| e.into_inner());
        let Some(fixed) = guard.as_mut().filter(|f| f.added) else {
            return;
        };
        fixed.added = false;
        text_of(&fixed.list)
    };
    if let Err(e) = super::library::write_atomically(&dir.join(FILE), text.as_bytes()) {
        tracing::warn!(error = %e, "static samplers' list not saved");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_reads_back_as_written_and_prefixes_grow_with_it() {
        let a: State = [0x15, 3, 3, 3, 0, 1, 1, 0, 0, 12f32.to_bits()];
        let b: State = [0x14, 1, 1, 1, 0, 16, 4, 2, 0, f32::MAX.to_bits()];
        let text = text_of(&[a, b]);
        assert_eq!(parse(&text), vec![a, b]);
        assert_eq!(parse("zz 1 2\n"), Vec::<State>::new());
        // A longer list keeps the hashes of its beginning: what was stored
        // under them stays loadable when samplers are added.
        let short = prefixes(&[a]);
        let long = prefixes(&[a, b]);
        assert_eq!(short[0], long[0]);
        assert_ne!(long[0], long[1]);
        assert_ne!(prefixes(&[b, a])[1], long[1]);
    }

    #[test]
    fn a_sampler_is_its_state_whatever_its_register() {
        let a: State = [0x15, 3, 3, 3, 0, 1, 1, 0, 0, 12f32.to_bits()];
        assert_eq!(state_of(&desc_of(&a, 0)), state_of(&desc_of(&a, 7)));
        assert_eq!(state_of(&desc_of(&a, 3)), a);
    }
}
