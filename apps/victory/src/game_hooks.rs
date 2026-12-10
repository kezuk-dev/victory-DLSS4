//! Detours in the title's own code for the one build they were read in (GTA VI 1.0.2.1,
//! `b99f876b…9e93`), with what they are for taken from gamingwithhomie/larp (GPL-3.0-or-later, a
//! VIctory fork: `crates/larp-game/src/hooks.rs`, `settings.rs`, `crates/larp-gpu/src/pager.rs`). Each
//! detour compares the function's first bytes with those named here before it writes: another build is
//! refused and left alone. None is placed unless a switch asks for it.
//!
//! - **The title's graphics settings** (`VICTORY_LOD_SCALE`, `VICTORY_GRASS_LOD`,
//!   `VICTORY_TEXTURE_LOD_SCALE`): `frame_settings_mgr_apply(manager, block, flag)` copies a settings
//!   block (0x6F8 bytes) over the manager's current one and applies it; it is the only writer of the
//!   current block (the boot preset, the pending and the restart-pending blocks all go through it). At
//!   its entry the fields asked for are written into the block, so every block the title applies carries
//!   them: the object detail distance (`lod_scale`, +0x524, the view distance), the grass detail distance
//!   (`grass_lod`, +0x518) and the texture detail distance of all textures (`tex_lod_scale_global`,
//!   +0x528), each a scale (1: the title's). larp offers them as "untested".
//! - **The title's streamed memory budget** (`VICTORY_STREAM_BUDGET_MB`, as larp's `--stream-budget`):
//!   the title's graphics init sets its streaming pool's budget and one for each of ten categories by
//!   the console it sees, then calls `xmem_pager_init`. At that call's entry the pool's budget becomes
//!   the one asked for (lower only) and each category's is lowered in the same ratio: the title's own
//!   fit then lowers the level caps of the lowest priority owners of a category over its budget, and
//!   streams less, so that the card's memory the layer gives its textures fits an 8 GB card.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// The build the offsets are for.
const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// `frame_settings_mgr_apply`: push r15, r14, r13, r12, rsi, rdi, rbp, rbx.
const SETTINGS_APPLY: (usize, &[u8]) = (0x1D7_0C40, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53]);
/// `xmem_pager_init(window_size, pool_size)`: push r15, r14, r13, r12.
const PAGER_INIT: (usize, &[u8]) = (0x1E6_C110, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54]);
/// `g_mem_stream_pool_budget` (u64 bytes) and `g_mem_stream_category_budgets` (ten u64).
const POOL_BUDGET: usize = 0x9C3_E060;
const CATEGORY_BUDGETS: usize = 0x98D_26E0;
const CATEGORIES: usize = 10;
/// The size of a settings block.
const BLOCK_SIZE: usize = 0x6F8;

/// The settings fields a switch sets: switch, offset in the block (f32), its name in the log.
const FIELDS: [(&str, usize, &str); 3] = [
    ("VICTORY_LOD_SCALE", 0x524, "object detail distance"),
    ("VICTORY_GRASS_LOD", 0x518, "grass detail distance"),
    ("VICTORY_TEXTURE_LOD_SCALE", 0x528, "texture detail distance"),
];

/// How a field of the settings block is stored.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// One byte, 0 or 1.
    Bool,
    I32,
    F32,
}

/// The settings block's fields that `VICTORY_TITLE_SETTINGS` can set by name, with their offsets and
/// kinds, from larp's table of them (`crates/larp-game/src/settings.rs`, GPL-3.0-or-later). The quality
/// levels are the title's: 0 low, 1 medium, 2 high, 3 ultra.
const NAMED: &[(&str, usize, Kind)] = &[
    ("taa", 0x4CC, Kind::I32),
    ("motion_blur", 0x56C, Kind::Bool),
    ("directional_shadow_quality", 0x4A0, Kind::I32),
    ("global_illumination_quality", 0x4A8, Kind::I32),
    ("lighting_quality", 0x4B4, Kind::I32),
    ("local_shadow_quality", 0x4B8, Kind::I32),
    ("mirror_quality", 0x4BC, Kind::I32),
    ("particle_quality", 0x4C0, Kind::I32),
    ("reflection_quality", 0x4C4, Kind::I32),
    ("subsurface_scatter_quality", 0x4C8, Kind::I32),
    ("tessellation", 0x4D0, Kind::I32),
    ("texture_quality", 0x4D4, Kind::I32),
    ("volumetrics_quality", 0x4D8, Kind::I32),
    ("water_quality", 0x4DC, Kind::I32),
    ("async_compute_enabled", 0x4F0, Kind::Bool),
    ("alpha_transmission", 0x4F4, Kind::I32),
    ("bvh_quality", 0x4F8, Kind::I32),
    ("damage_models_enabled", 0x4FC, Kind::Bool),
    ("decal_quality", 0x500, Kind::I32),
    ("decoration_resolution_shift", 0x504, Kind::I32),
    ("deepsurface_quality", 0x508, Kind::I32),
    ("directional_screen_space_shadow_quality", 0x50C, Kind::F32),
    ("fur_display_quality", 0x514, Kind::I32),
    ("grass_lod", 0x518, Kind::F32),
    ("hair_gpu_memory_budget", 0x51C, Kind::I32),
    ("hair_simulation_quality", 0x520, Kind::I32),
    ("lod_scale", 0x524, Kind::F32),
    ("tex_lod_scale_global", 0x528, Kind::F32),
    ("tex_lod_scale_mat_high", 0x52C, Kind::F32),
    ("tex_lod_scale_mat_med", 0x530, Kind::F32),
    ("tex_lod_scale_mat_low", 0x534, Kind::F32),
    ("tex_lod_scale_buildings", 0x538, Kind::F32),
    ("tex_lod_scale_objects", 0x53C, Kind::F32),
    ("tex_lod_scale_hd", 0x540, Kind::F32),
    ("tex_lod_scale_orphan_hd", 0x544, Kind::F32),
    ("tex_lod_scale_lod", 0x548, Kind::F32),
    ("small_cull_threshold", 0x55C, Kind::F32),
    ("max_tex_upgrades_per_frame", 0x560, Kind::I32),
    ("texture_streaming_quality", 0x564, Kind::I32),
    ("lens_flares_screen_res_div_exponent", 0x568, Kind::I32),
    ("ped_max_texture_quality", 0x57C, Kind::I32),
    ("ped_prop_max_texture_quality", 0x580, Kind::I32),
    ("pom_quality", 0x584, Kind::I32),
    ("rt_directional_shadows", 0x588, Kind::I32),
    ("rt_local_shadows", 0x58C, Kind::I32),
    ("shadow_alpha_shadow_quality", 0x59C, Kind::I32),
    ("shadow_grass_shadows", 0x5A4, Kind::I32),
    ("shadow_long_shadows", 0x5A8, Kind::Bool),
    ("shadow_particle_shadows", 0x5A9, Kind::Bool),
    ("shadow_soft_shadows", 0x5AC, Kind::I32),
    ("ssro_sample_count", 0x5B8, Kind::I32),
    ("tree_quality", 0x5C8, Kind::I32),
    ("tree_tessellation_enabled", 0x5CC, Kind::Bool),
    ("imposter_quality", 0x5D0, Kind::I32),
    ("vehicle_lod_bias", 0x5D4, Kind::F32),
    ("vehicle_max_texture_quality", 0x5D8, Kind::I32),
    ("vehicle_hd_count", 0x5DC, Kind::I32),
    ("volumetrics_lighting_quality", 0x5E0, Kind::I32),
    ("volumetrics_raymarch_resolution_unclamped", 0x5E8, Kind::Bool),
    ("water_lighting_quality", 0x5EC, Kind::I32),
    ("water_reflection_res_x", 0x5F0, Kind::I32),
    ("water_reflection_res_y", 0x5F4, Kind::I32),
    ("water_reflection_ssr", 0x5F8, Kind::Bool),
    ("water_simulation_quality", 0x604, Kind::I32),
    ("water_surface_wave_sim_quality", 0x608, Kind::I32),
    ("water_tessellation_quality", 0x60C, Kind::I32),
    ("weapon_max_texture_quality", 0x610, Kind::I32),
    ("world_height_shadow_quality", 0x614, Kind::F32),
    ("vrs_enabled", 0x619, Kind::Bool),
    ("timecycle_quality", 0x61C, Kind::I32),
    ("manual_mip_bias", 0x620, Kind::F32),
];

static BASE: AtomicUsize = AtomicUsize::new(0);
static APPLY: AtomicUsize = AtomicUsize::new(0);
static PAGER: AtomicUsize = AtomicUsize::new(0);
static APPLIED: AtomicU64 = AtomicU64::new(0);

/// `VICTORY_TITLE_SETTINGS=name=value;name=value` (`;` or `+` between fields, names from [`NAMED`], `,` or
/// `.` as the decimal mark):
/// the fields asked for, or why one is not taken.
fn parse_named(text: &str) -> (Vec<(usize, Kind, f32)>, Vec<String>) {
    let mut set = Vec::new();
    let mut refused = Vec::new();
    for item in text.split([';', '+']).map(str::trim).filter(|s| !s.is_empty()) {
        let Some((name, value)) = item.split_once('=') else {
            refused.push(format!("{item}: no '='"));
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let Some(&(_, at, kind)) = NAMED.iter().find(|n| n.0 == name) else {
            refused.push(format!("{name}: not a known field"));
            continue;
        };
        let value = value.trim().replace(',', ".");
        let v = match value.as_str() {
            "on" | "true" => 1.0,
            "off" | "false" => 0.0,
            "low" => 0.0,
            "medium" => 1.0,
            "high" => 2.0,
            "ultra" => 3.0,
            other => match other.parse::<f32>() {
                Ok(v) if v.is_finite() => v,
                _ => {
                    refused.push(format!("{name}: '{value}' is not a number"));
                    continue;
                }
            },
        };
        let whole = v.fract() == 0.0;
        let fits = match kind {
            Kind::F32 => true,
            Kind::I32 => whole,
            Kind::Bool => v == 0.0 || v == 1.0,
        };
        if !fits {
            refused.push(format!("{name}: {v} does not fit the field"));
            continue;
        }
        set.retain(|o: &(usize, Kind, f32)| o.0 != at);
        set.push((at, kind, v));
    }
    (set, refused)
}

/// The fields asked for: (offset, kind, value). The three scale switches (0.1 to 8), then
/// `VICTORY_TITLE_SETTINGS`, which wins for a field both set.
fn overrides() -> &'static [(usize, Kind, f32)] {
    static SET: OnceLock<Vec<(usize, Kind, f32)>> = OnceLock::new();
    SET.get_or_init(|| {
        let mut set: Vec<(usize, Kind, f32)> = FIELDS
            .iter()
            .filter_map(|&(var, at, _)| {
                let v = std::env::var(var).ok()?.trim().replace(',', ".").parse::<f32>().ok()?;
                (v.is_finite() && (0.1..=8.0).contains(&v) && (v - 1.0).abs() > 1e-4).then_some((at, Kind::F32, v))
            })
            .collect();
        if let Ok(text) = std::env::var("VICTORY_TITLE_SETTINGS") {
            let (named, refused) = parse_named(&text);
            for r in refused {
                println!("game settings  VICTORY_TITLE_SETTINGS refused {r}");
            }
            for n in named {
                set.retain(|o| o.0 != n.0);
                set.push(n);
            }
        }
        set
    })
}

/// `VICTORY_TITLE_SETTINGS_LOG=1`: the title's own values of the named fields are logged once, from the
/// first block it applies, before anything is written into it.
fn log_wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("VICTORY_TITLE_SETTINGS_LOG").is_ok_and(|v| v.trim() == "1"))
}

/// The name of the field at `at`, for the log.
fn field_name(at: usize) -> String {
    NAMED.iter().find(|n| n.1 == at).map_or_else(|| format!("{at:#x}"), |n| n.0.to_string())
}

/// Reads a field of a settings block.
///
/// # Safety
/// `block` is a settings block of the title, [`BLOCK_SIZE`] bytes.
unsafe fn read_field(block: usize, at: usize, kind: Kind) -> f32 {
    debug_assert!(at + 4 <= BLOCK_SIZE);
    // SAFETY: inside the block, as the caller says.
    unsafe {
        match kind {
            Kind::Bool => f32::from(((block + at) as *const u8).read()),
            Kind::I32 => ((block + at) as *const i32).read_unaligned() as f32,
            Kind::F32 => ((block + at) as *const f32).read_unaligned(),
        }
    }
}

/// Writes a field of a settings block.
///
/// # Safety
/// As [`read_field`].
unsafe fn write_field(block: usize, at: usize, kind: Kind, v: f32) {
    debug_assert!(at + 4 <= BLOCK_SIZE);
    // SAFETY: inside the block, as the caller says.
    unsafe {
        match kind {
            Kind::Bool => ((block + at) as *mut u8).write(u8::from(v != 0.0)),
            Kind::I32 => ((block + at) as *mut i32).write_unaligned(v as i32),
            Kind::F32 => ((block + at) as *mut f32).write_unaligned(v),
        }
    }
}

/// The object detail distance's field in a settings block (`lod_scale`).
const LOD_SCALE_FIELD: usize = 0x524;
/// The title's world LOD scale (a f32 in its image): its LOD start-up stores 1.0 there (+0x1DF504D) and a
/// subsystem init 0.0 (+0x5C7C855), and its per-frame consumer divides by it, so the object detail
/// distance asked for was ignored for the rest of the session once the start-up had run (about 40 s in).
/// From gamingwithhomie/larp 58a733c (#1937; the places are ToLIManl/VIctory-Hydra's, ecbd78be7).
const WORLD_LOD_SCALE: usize = 0xA15_E200;

/// Holds the title's world LOD scale ([`WORLD_LOD_SCALE`]) at `want`, the object detail distance asked
/// for: every half second the value is looked at and put back if the title replaced it. The metres global
/// made of it (+0x6B520B0) is written only by the title's own settings apply and is never written here.
fn hold_world_lod(base: usize, want: f32) {
    let at = base + WORLD_LOD_SCALE;
    let bits = want.to_bits();
    let started = std::thread::Builder::new().name("victory-lod".to_owned()).spawn(move || {
        let mut said = 0u8;
        loop {
            // SAFETY: the title's f32 global in its image (this build, checked by `install`), read and
            // written as the u32 its own store makes it, with the same width and alignment.
            let was = unsafe { (at as *const u32).read_volatile() };
            if was != bits {
                // SAFETY: as above.
                unsafe { (at as *mut u32).write_volatile(bits) };
                if said < 16 {
                    said += 1;
                    tracing::info!(
                        "game settings: object detail distance put back to {want} (the title had stored {})",
                        f32::from_bits(was)
                    );
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
    if let Err(e) = started {
        tracing::warn!("game settings: the object detail distance is not held, its thread did not start: {e}");
    }
}

/// The streamed memory budget asked for, in bytes (a multiple of 64 KiB, as the title counts its use).
fn stream_budget() -> u64 {
    std::env::var("VICTORY_STREAM_BUDGET_MB")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&mb| mb >= 256)
        .map_or(0, |mb| (mb << 20) & !0xFFFF)
}

/// Places the detours the switches ask for, in the image at `base` whose original's hash is `hash`.
/// Before the title runs.
pub fn install(hash: &str, base: usize) {
    let wanted_settings = !overrides().is_empty() || log_wanted();
    let wanted_budget = stream_budget() != 0;
    if !wanted_settings && !wanted_budget {
        return;
    }
    if hash != BUILD {
        println!("game settings  left out: they are for the build {}…, not this one", &BUILD[..16]);
        return;
    }
    BASE.store(base, Ordering::Release);
    if wanted_settings {
        let (rva, entry) = SETTINGS_APPLY;
        // SAFETY: the title's function, by the build; its first bytes are compared before anything is
        // written; the hook has its signature; no title thread runs yet.
        match unsafe { victory_loader::detour::detour(base + rva, entry, &[], settings_applied as *const () as usize, &APPLY) } {
            Ok(()) => {
                if let Some(&(_, _, v)) = overrides().iter().find(|o| o.0 == LOD_SCALE_FIELD) {
                    hold_world_lod(base, v);
                }
                let told: Vec<String> = overrides()
                    .iter()
                    .map(|&(at, _, v)| match FIELDS.iter().find(|f| f.1 == at) {
                        Some(&(var, _, name)) if std::env::var(var).is_ok() => format!("{name} {v} ({var})"),
                        _ => format!("{} {v}", field_name(at)),
                    })
                    .collect();
                if told.is_empty() {
                    println!("game settings  the title's own, logged (VICTORY_TITLE_SETTINGS_LOG)");
                } else {
                    println!("game settings  {}", told.join(", "));
                }
            }
            Err(e) => println!("game settings  left out: {e}"),
        }
    }
    if wanted_budget {
        let (rva, entry) = PAGER_INIT;
        // SAFETY: as above.
        match unsafe { victory_loader::detour::detour(base + rva, entry, &[], pager_init as *const () as usize, &PAGER) } {
            Ok(()) => println!("streamed memory budget {} MB asked (VICTORY_STREAM_BUDGET_MB): the title's, if higher, is lowered at its pager's start", stream_budget() >> 20),
            Err(e) => println!("streamed memory budget left out: {e}"),
        }
    }
}

/// At the entry of `frame_settings_mgr_apply(manager, block, flag)`: the fields asked for into the block
/// it applies, then the function as it was.
extern "system" fn settings_applied(manager: usize, block: usize, flag: u32) -> u64 {
    if block != 0 {
        let first = APPLIED.fetch_add(1, Ordering::Relaxed) == 0;
        if first && log_wanted() {
            let own: Vec<String> = NAMED
                .iter()
                // SAFETY: a settings block of the title, 0x6F8 bytes.
                .map(|&(name, at, kind)| format!("{name}={}", unsafe { read_field(block, at, kind) }))
                .collect();
            tracing::info!("game settings: the title's own values: {}", own.join("; "));
        }
        for &(at, kind, v) in overrides() {
            // SAFETY: a settings block of the title, 0x6F8 bytes, the field of this kind in it.
            unsafe { write_field(block, at, kind, v) };
        }
        if first {
            tracing::info!(fields = overrides().len(), "game settings: put into the first settings block the title applies");
        }
    }
    let original: extern "system" fn(usize, usize, u32) -> u64 =
        // SAFETY: the copy `detour` made of the function, which has this signature.
        unsafe { std::mem::transmute(APPLY.load(Ordering::Acquire)) };
    original(manager, block, flag)
}

/// At the entry of `xmem_pager_init(window_size, pool_size)`: the budgets lowered, then the function as it
/// was. The title's init calls it right after it set the budgets; nothing hands out streamed memory before.
extern "system" fn pager_init(window_size: u64, pool_size: u64) -> u64 {
    lower_budget();
    let original: extern "system" fn(u64, u64) -> u64 =
        // SAFETY: the copy `detour` made of the function, which has this signature.
        unsafe { std::mem::transmute(PAGER.load(Ordering::Acquire)) };
    original(window_size, pool_size)
}

fn lower_budget() {
    let asked = stream_budget();
    let base = BASE.load(Ordering::Acquire);
    if asked == 0 || base == 0 {
        return;
    }
    let pool = (base + POOL_BUDGET) as *mut u64;
    // SAFETY: the title's pool budget, eight bytes in its mapped image.
    let own = unsafe { pool.read_volatile() };
    if own == 0 || asked >= own {
        tracing::warn!(asked_mb = asked >> 20, title_mb = own >> 20, "streamed memory: the budget asked for is not below the title's, which stays");
        return;
    }
    let mut before = [0u64; CATEGORIES];
    let mut after = [0u64; CATEGORIES];
    for i in 0..CATEGORIES {
        let at = (base + CATEGORY_BUDGETS + i * 8) as *mut u64;
        // SAFETY: the title's ten budgets, eight bytes each, in its mapped image; its init thread is in
        // the pager's init and nothing reads them before a hand-out.
        unsafe {
            before[i] = at.read_volatile();
            after[i] = ((u128::from(before[i]) * u128::from(asked) / u128::from(own)) as u64) & !0xFFFF;
            at.write_volatile(after[i]);
        }
    }
    // SAFETY: the title's pool budget, as above.
    unsafe { pool.write_volatile(asked) };
    let mb = |v: &[u64]| v.iter().map(|b| format!("{:.0}", *b as f64 / 1048576.0)).collect::<Vec<_>>().join(", ");
    tracing::info!(
        "streamed memory: the title's pool budget lowered from {} MB to {} MB (VICTORY_STREAM_BUDGET_MB), its category budgets from {} MB to {} MB",
        own >> 20,
        asked >> 20,
        mb(&before),
        mb(&after)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_settings_parse_by_kind_and_refuse_what_does_not_fit() {
        let (set, refused) = parse_named(
            "directional_shadow_quality=low; small_cull_threshold=1,5+motion_blur=off;lod_scale=0.8;nope=1;taa=x;water_reflection_ssr=2;taa=1.5;local_shadow_quality=2;local_shadow_quality=1",
        );
        assert_eq!(
            set,
            vec![
                (0x4A0, Kind::I32, 0.0),
                (0x55C, Kind::F32, 1.5),
                (0x56C, Kind::Bool, 0.0),
                (0x524, Kind::F32, 0.8),
                (0x4B8, Kind::I32, 1.0),
            ]
        );
        // nope (unknown), taa=x (not a number), water_reflection_ssr=2 (a switch), taa=1.5 (not whole).
        assert_eq!(refused.len(), 4, "{refused:?}");
    }

    #[test]
    fn fields_are_written_and_read_back_at_their_kind() {
        let mut block = vec![0u8; BLOCK_SIZE];
        let at = block.as_mut_ptr() as usize;
        for &(_, off, kind) in NAMED {
            assert!(off + 4 <= BLOCK_SIZE);
            // SAFETY: a buffer of BLOCK_SIZE bytes.
            unsafe { write_field(at, off, kind, 1.0) };
            // SAFETY: as above.
            assert_eq!(unsafe { read_field(at, off, kind) }, 1.0);
        }
        // The one-byte switches next to each other stay apart.
        // SAFETY: as above.
        unsafe { write_field(at, 0x5A8, Kind::Bool, 0.0) };
        assert_eq!(block[0x5A8], 0);
        assert_eq!(block[0x5A9], 1);
    }
}
