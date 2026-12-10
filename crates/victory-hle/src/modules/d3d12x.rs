//! `d3d12_xs.dll`: virtual memory setup, device creation, root signature
//! serialization. The device and everything it creates live in
//! `victory-gpu`.

use std::ffi::c_void;

use victory_gpu::device;
use victory_gpu::object::{HRESULT, Iid, Object};

use crate::{HleExport, HleModule};

/// Device creation; first hands the device the title's general allocator
/// (`XMemAlloc`, which honours the title's hooks) for resource memory.
extern "system" fn create_device(
    adapter: *const c_void,
    parameters: *const u32,
    iid: *const Iid,
    out: *mut *const Object,
) -> HRESULT {
    victory_gpu::resource::use_allocator(super::xmem::XMemAlloc, super::xmem::XMemFree);
    victory_gpu::resource::use_page_mapper(super::xmem::map_alias);
    victory_gpu::resource::use_many_page_mapper(super::xmem::map_aliases);
    #[cfg(windows)]
    victory_gpu::on_failure(host_gpu_failed);
    device::create(adapter, parameters, iid, out)
}

/// A host GPU failure ends the run like a crash: reported to the crash log,
/// then the process ends as the console ends a title.
#[cfg(windows)]
fn host_gpu_failed(what: &str) -> ! {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    victory_loader::log_crash(&format!("VIctory: host GPU failure: {what}"));
    const DXGI_ERROR_DEVICE_REMOVED: u32 = 0x887A_0005;
    // SAFETY: ends our own process.
    unsafe { TerminateProcess(GetCurrentProcess(), DXGI_ERROR_DEVICE_REMOVED) };
    unreachable!("the process has ended")
}

/// Translates `container` into the cache ([`use_shader_cache`]) ahead of
/// any run: whether it was there already, or why it does not translate.
/// Its programs go into the index of the precompiled pipeline methods too
/// (`victory_gpu::precompiled`).
pub fn precompile(container: &[u8]) -> Result<bool, String> {
    #[cfg(windows)]
    {
        victory_gpu::precompiled::record(container);
        victory_gpu::shader_cache::precompile(container)
    }
    #[cfg(not(windows))]
    {
        let _ = container;
        Err("no host".into())
    }
}

/// The fork's offline warm-up (`victory translate --warm`), by
/// [`precompile`]: whether it was translated now.
pub fn warm_shader(container: &[u8]) -> Result<bool, String> {
    #[cfg(windows)]
    {
        victory_gpu::precompiled::record(container);
        victory_gpu::shader_cache::precompile(container).map(|was_there| !was_there)
    }
    #[cfg(not(windows))]
    {
        let _ = container;
        Err("no shader cache on this host".into())
    }
}

/// Keeps the host's translations of the title's shaders in `dir` (a
/// folder of the cache) across runs, and its compiled pipelines beside it
/// (`pipelines-fusion`), and the index of the precompiled pipeline methods'
/// programs (`precompiled`).
///
/// VIctory-Fusion: the pipelines' folder is this build's own. `pipelines` is
/// shared with Whiplash-NVIDIA, which keeps the same cache folder: each
/// program replaced the other's pipeline library and pipeline books there,
/// so every switch between the two made its pipelines again (stutter and
/// draws dropped while they were made). The shader translations stay shared
/// (each translator's are keyed by its own sources), and so does
/// `precompiled` (content-addressed).
pub fn use_shader_cache(dir: std::path::PathBuf) {
    #[cfg(windows)]
    {
        victory_gpu::pipeline::use_pipeline_cache(pipelines_dir(&dir));
        victory_gpu::precompiled::use_precompiled(dir.with_file_name("precompiled"));
        victory_gpu::shader_cache::use_shader_cache(dir);
    }
    #[cfg(not(windows))]
    let _ = dir;
}

/// The files of the shared `pipelines` folder this build reads: the pipeline
/// books (what earlier runs made and drew with) and what `victory warm` did.
/// Not the pipeline library (`host-pipelines.bin`): the last program to save
/// it there may have been Whiplash, whose translations differ.
const PIPELINE_BOOKS: [&str; 6] = [
    "known-pipelines.bin",
    "known-shaders.bin",
    "early-pipelines.txt",
    "slow-pipelines.txt",
    "warm-done.txt",
    "warm-bad.txt",
];

/// This build's pipelines' folder beside the shader translations `shaders`
/// (`pipelines-fusion`), made if missing. The first time, it starts from the
/// books of the shared `pipelines` folder, so that `victory warm --used` and
/// the early pipelines keep what earlier runs learned. A copy that fails
/// leaves that book to be written again: nothing worse than a first run.
pub fn pipelines_dir(shaders: &std::path::Path) -> std::path::PathBuf {
    let dir = shaders.with_file_name("pipelines-fusion");
    if !dir.is_dir() {
        let shared = shaders.with_file_name("pipelines");
        match std::fs::create_dir_all(&dir) {
            Ok(()) => {
                let copied = PIPELINE_BOOKS
                    .iter()
                    .filter(|name| std::fs::copy(shared.join(name), dir.join(name)).is_ok())
                    .count();
                tracing::info!(dir = %dir.display(), copied, "this build's pipelines' folder made, from the shared folder's books");
            }
            Err(e) => tracing::warn!(dir = %dir.display(), error = %e, "this build's pipelines' folder could not be made"),
        }
    }
    dir
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "d3d12x",
        dlls: &["d3d12_xs.dll"],
        exports: vec![
            HleExport {
                name: "D3D12ConfigureVirtualMemoryX",
                address: device::configure_virtual_memory as *const () as usize,
            },
            HleExport {
                name: "D3D12XboxCreateDevice",
                address: create_device as *const () as usize,
            },
            HleExport {
                name: "D3D12SerializeRootSignature",
                address: victory_gpu::root::serialize as *const () as usize,
            },
            HleExport {
                name: "D3D12SerializeVersionedRootSignature",
                address: victory_gpu::root::serialize_versioned as *const () as usize,
            },
            // The AMD upscaler's (Series S).
            HleExport {
                name: "D3D12CreateRootSignatureDeserializer",
                address: victory_gpu::root::create_deserializer as *const () as usize,
            },
            // A data import: the title reads the id at this address.
            HleExport {
                name: "IID_ID3D12Device",
                address: (&raw const device::IID) as usize,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HleResolver, HostPolicy};
    use victory_loader::ImportResolver;
    use victory_loader::Resolution;
    use victory_pe::ImportSymbol;

    #[test]
    fn the_interface_id_import_is_bound_to_data() {
        let symbol = ImportSymbol::Name {
            hint: 0,
            name: "IID_ID3D12Device".into(),
        };
        let r = HleResolver::new(HostPolicy::none());
        let Resolution::Found { address, .. } = r.resolve("d3d12_xs.dll", &symbol) else {
            panic!("not bound");
        };
        // SAFETY: the address is our static id.
        assert_eq!(unsafe { *(address as *const [u8; 16]) }, device::IID);
    }
}
