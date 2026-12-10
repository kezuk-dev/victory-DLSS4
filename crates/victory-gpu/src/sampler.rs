//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use windows::Win32::Graphics::Direct3D12::*;

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

/// `VICTORY_ANISOTROPY=<2..16>` (VIctory-Fusion; unset or anything else:
/// the title's own filtering): textures sampled with trilinear filtering
/// (linear, linear mips, several levels) are filtered anisotropically at
/// that degree, and anisotropic samplers below it are raised to it, as a
/// driver's "anisotropic filtering" override does (which Direct3D 12 titles
/// do not get). Floors and walls seen at a slant stay sharp instead of
/// blurring into their small levels. Point, comparison (shadows) and
/// minimum/maximum samplers, and those without levels, are left as they
/// are; a shader that names its level (`SampleLevel`) gets the same texels.
fn forced_anisotropy() -> u32 {
    static DEGREE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *DEGREE.get_or_init(|| {
        let degree = parse_anisotropy(std::env::var("VICTORY_ANISOTROPY").ok().as_deref());
        if degree > 1 {
            tracing::info!(degree, "trilinear and anisotropic samplers filtered anisotropically at this degree (VICTORY_ANISOTROPY)");
        }
        degree
    })
}

/// [`forced_anisotropy`]'s value: 2 to 16, or 0 (off).
fn parse_anisotropy(value: Option<&str>) -> u32 {
    value.and_then(|v| v.trim().parse::<u32>().ok()).filter(|d| *d >= 2).map_or(0, |d| d.min(16))
}

impl Fields {
    fn host(&self) -> D3D12_SAMPLER_DESC {
        self.host_with(forced_anisotropy())
    }

    /// [`Fields::host`] with `force` as [`forced_anisotropy`] (0: off).
    fn host_with(&self, force: u32) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        let aniso = self.mag >= 2 || self.min >= 2;
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let min_lod = finite_lod(self.min_lod, 0.0);
        // Without a mip filter the console clamps sampling to `min_lod`.
        let max_lod = if self.mip == 0 {
            min_lod
        } else {
            finite_lod(self.max_lod, min_lod).max(min_lod)
        };
        // `VICTORY_ANISOTROPY`: plain samplers only, trilinear ones with
        // levels to choose from, or anisotropic ones.
        let trilinear = self.min == 1 && self.mag == 1 && self.mip == 2 && max_lod > min_lod;
        let forced = force > 1 && reduction == 0 && (aniso || trilinear);
        let aniso = aniso || forced;
        let anisotropy = if forced {
            self.anisotropy.max(force).min(16)
        } else {
            self.anisotropy
        };
        let filter = if aniso {
            0x55
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: address_mode(self.address[0]),
            AddressV: address_mode(self.address[1]),
            AddressW: address_mode(self.address[2]),
            MipLODBias: if self.bias.is_nan() {
                0.0
            } else {
                self.bias
                    .clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX)
            },
            MaxAnisotropy: if aniso {
                anisotropy.clamp(1, 16)
            } else {
                1
            },
            ComparisonFunc: if reduction == 1 {
                D3D12_COMPARISON_FUNC(self.compare as i32)
            } else {
                D3D12_COMPARISON_FUNC_NEVER
            },
            BorderColor: self.border,
            MinLOD: min_lod,
            MaxLOD: max_lod,
        }
    }
}

/// Maps a console address mode (`1..=5`) to host D3D12, falling back to `CLAMP`.
fn address_mode(mode: u32) -> D3D12_TEXTURE_ADDRESS_MODE {
    match mode {
        1..=5 => D3D12_TEXTURE_ADDRESS_MODE(mode as i32),
        _ => D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
    }
}

/// Sanitizes an LOD bound for D3D12, substituting `fallback` for `NaN` and clamping infinities.
fn finite_lod(value: f32, fallback: f32) -> f32 {
    if value.is_nan() {
        fallback
    } else {
        value.clamp(-D3D12_FLOAT32_MAX, D3D12_FLOAT32_MAX)
    }
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    let fields = Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: f(11),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    };
    let desc = fields.host_with(0);
    census(&desc);
    biased(fields.host(), mip_bias())
}

/// A sampler the title describes in the host's own layout: as it is, but
/// for [`forced_anisotropy`] (the same rule as for the console's form, read
/// from the host filter: plain linear filtering with linear mips over
/// several levels, or plain anisotropic filtering).
pub(crate) fn host_layout(desc: D3D12_SAMPLER_DESC) -> D3D12_SAMPLER_DESC {
    census(&desc);
    biased(forced_host(desc, forced_anisotropy()), mip_bias())
}

/// `VICTORY_MIP_BIAS` (VIctory-Fusion; unset: none): a bias added to the
/// level the title's textures are sampled at. `auto`: the one an upscaled
/// picture wants, log2 of the scene's scale of the output with DLSS
/// (`VICTORY_DLSS=1`, `VICTORY_DLSS_MODE`): -0.58 for quality (2/3), -1 for
/// performance (1/2), 0 for DLAA; without DLSS, none. A number: that bias
/// (-3 to 0). The title samples every texture with a bias of 0 (run of
/// 2026-11-27 21:36: its 64 samplers), so with its picture drawn at 1280x720
/// for a 1920x1080 screen its textures were a level softer than native ones.
fn mip_bias() -> f32 {
    static BIAS: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *BIAS.get_or_init(|| {
        let dlss = std::env::var_os("VICTORY_DLSS").is_some_and(|v| v == "1");
        let bias = parse_mip_bias(
            std::env::var("VICTORY_MIP_BIAS").ok().as_deref(),
            dlss.then(|| std::env::var("VICTORY_DLSS_MODE").unwrap_or_else(|_| "quality".to_owned())).as_deref(),
        );
        if bias != 0.0 {
            tracing::info!(bias, "the title's filtered textures sampled with this level bias (VICTORY_MIP_BIAS)");
        }
        bias
    })
}

/// [`mip_bias`] from the switch's value and the DLSS mode (`None`: no DLSS).
fn parse_mip_bias(value: Option<&str>, dlss_mode: Option<&str>) -> f32 {
    match value.map(str::trim) {
        Some("auto") => {
            let scale: f32 = match dlss_mode.map(str::trim) {
                Some("quality") => 2.0 / 3.0,
                Some("balanced") => 0.58,
                Some("performance") => 0.5,
                Some("ultraperformance") => 1.0 / 3.0,
                _ => 1.0,
            };
            scale.log2()
        }
        Some(v) => v.parse::<f32>().ok().filter(|b| b.is_finite()).map_or(0.0, |b| b.clamp(-3.0, 0.0)),
        None => 0.0,
    }
}

/// `desc` with `bias` added to its level bias if it is a plain filtering
/// sampler with levels (linear with linear mips, or anisotropic): the
/// samplers [`forced_anisotropy`] takes. Others as they are.
fn biased(mut desc: D3D12_SAMPLER_DESC, bias: f32) -> D3D12_SAMPLER_DESC {
    const TRILINEAR: i32 = 0x15;
    const ANISOTROPIC: i32 = 0x55;
    let filtering = (desc.Filter.0 == TRILINEAR && desc.MaxLOD > desc.MinLOD) || desc.Filter.0 == ANISOTROPIC;
    if bias != 0.0 && filtering {
        desc.MipLODBias = (desc.MipLODBias + bias).clamp(D3D12_MIP_LOD_BIAS_MIN, D3D12_MIP_LOD_BIAS_MAX);
    }
    desc
}

/// [`host_layout`] with `force` (0: off).
fn forced_host(mut desc: D3D12_SAMPLER_DESC, force: u32) -> D3D12_SAMPLER_DESC {
    const TRILINEAR: i32 = 0x15;
    const ANISOTROPIC: i32 = 0x55;
    if force < 2 {
        return desc;
    }
    let levels = desc.MaxLOD > desc.MinLOD;
    match desc.Filter.0 {
        TRILINEAR if levels => {
            desc.Filter = D3D12_FILTER(ANISOTROPIC);
            desc.MaxAnisotropy = force;
        }
        ANISOTROPIC => desc.MaxAnisotropy = desc.MaxAnisotropy.max(force).min(16),
        _ => {}
    }
    desc
}

/// For the log, twice (after 16 and after 64 samplers; a title makes a few dozen): the title's
/// samplers by host filter, LOD bias and anisotropy, the most common first,
/// before [`forced_anisotropy`]. Says which of them the switch takes (plain
/// linear with linear mips, `0x15`, and anisotropic, `0x55`) and whether the
/// title biases its textures' levels for its upscaled picture (log2 of 2/3
/// is -0.58) (VIctory-Fusion).
fn census(desc: &D3D12_SAMPLER_DESC) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static LOGGED: AtomicU32 = AtomicU32::new(0);
    static SEEN: Mutex<Option<HashMap<(i32, i32, u32, bool), u64>>> = Mutex::new(None);
    if LOGGED.load(Relaxed) >= 2 {
        return;
    }
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let map = seen.get_or_insert_with(HashMap::new);
    let bias = if desc.MipLODBias.is_finite() { (desc.MipLODBias * 8.0).round() as i32 } else { i32::MIN };
    *map.entry((desc.Filter.0, bias, desc.MaxAnisotropy, desc.MaxLOD > desc.MinLOD)).or_default() += 1;
    let all: u64 = map.values().sum();
    let due = match LOGGED.load(Relaxed) {
        0 => all >= 16,
        _ => all >= 64,
    };
    if due {
        LOGGED.fetch_add(1, Relaxed);
        let taken: u64 = map
            .iter()
            .filter(|((filter, _, _, levels), _)| (*filter == 0x15 && *levels) || *filter == 0x55)
            .map(|(_, n)| n)
            .sum();
        let mut rows: Vec<_> = map.iter().map(|(&(filter, bias, aniso, levels), &n)| (n, filter, bias, aniso, levels)).collect();
        rows.sort_unstable_by_key(|x| std::cmp::Reverse(x.0));
        let text: Vec<String> = rows
            .iter()
            .take(12)
            .map(|(n, filter, bias, aniso, levels)| {
                format!("{n}x filter {filter:#x} bias {:.3} anisotropy {aniso}{}", *bias as f32 / 8.0, if *levels { "" } else { " one level" })
            })
            .collect();
        tracing::info!(
            "the title's samplers, the first {all}: {taken} of them filtered anisotropically with VICTORY_ANISOTROPY={}; {}",
            forced_anisotropy(),
            text.join("; ")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_descriptions_decode() {
        let mut w = [0u32; 27];
        w[1] = 1; // bilinear magnification
        w[2] = 0; // point minification
        w[3] = 2; // linear mips
        w[6..9].copy_from_slice(&[3, 3, 3]);
        w[10] = 1000.0f32.to_bits();
        let d = console(&w);
        assert_eq!(d.Filter.0, 0x5, "min point, mag and mip linear");
        assert_eq!(d.AddressW, D3D12_TEXTURE_ADDRESS_MODE_CLAMP);
        assert_eq!(d.MaxLOD, 1000.0);
        // A less-or-equal test makes a comparison sampler; never does not.
        w[16] = 4;
        assert_eq!(console(&w).Filter.0, 0x85);
        assert_eq!(console(&w).ComparisonFunc, D3D12_COMPARISON_FUNC_LESS_EQUAL);
        w[16] = 1;
        assert_eq!(console(&w).Filter.0, 0x5);
    }

    #[test]
    fn mip_none_clamps_to_min_lod_and_inverted_lod_range_clamps() {
        let mut w = [0u32; 27];
        w[3] = 0; // mip none
        w[9] = 3.0f32.to_bits();
        w[10] = 8.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (3.0, 3.0));

        w[9] = f32::NAN.to_bits();
        w[10] = 8.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (0.0, 0.0));

        w[9] = f32::INFINITY.to_bits();
        w[10] = 8.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (D3D12_FLOAT32_MAX, D3D12_FLOAT32_MAX));

        w[3] = 2; // linear mips
        w[9] = 4.0f32.to_bits();
        w[10] = 1.0f32.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (4.0, 4.0));

        w[9] = f32::NAN.to_bits();
        w[10] = f32::INFINITY.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (0.0, D3D12_FLOAT32_MAX));

        w[9] = 2.5f32.to_bits();
        w[10] = f32::NAN.to_bits();
        let d = console(&w);
        assert_eq!((d.MinLOD, d.MaxLOD), (2.5, 2.5));

        w[9] = f32::NEG_INFINITY.to_bits();
        w[10] = f32::NEG_INFINITY.to_bits();
        let d = console(&w);
        assert_eq!(
            (d.MinLOD, d.MaxLOD),
            (-D3D12_FLOAT32_MAX, -D3D12_FLOAT32_MAX)
        );
    }

    #[test]
    fn bias_address_and_comparison_stay_in_host_bounds() {
        let mut w = [0u32; 27];
        w[6..9].copy_from_slice(&[0, 6, 3]);
        w[11] = 24.0f32.to_bits();
        w[16] = 99;
        let d = console(&w);
        assert_eq!(d.MipLODBias, D3D12_MIP_LOD_BIAS_MAX);
        assert_eq!(
            [d.AddressU, d.AddressV, d.AddressW],
            [D3D12_TEXTURE_ADDRESS_MODE_CLAMP; 3]
        );
        assert_eq!(d.ComparisonFunc, D3D12_COMPARISON_FUNC_NEVER);

        w[11] = (-24.0f32).to_bits();
        w[5] = 1; // minimum reduction
        w[16] = 4; // less-or-equal, ignored when reduction != 1
        let d = console(&w);
        assert_eq!(d.MipLODBias, D3D12_MIP_LOD_BIAS_MIN);
        assert_eq!(d.ComparisonFunc, D3D12_COMPARISON_FUNC_NEVER);

        w[11] = f32::NAN.to_bits();
        w[5] = 0; // plain mode, reduction == 1 from compare == 4
        w[6..9].copy_from_slice(&[1, 4, 5]);
        w[16] = 4;
        let d = console(&w);
        assert_eq!(d.MipLODBias, 0.0);
        assert_eq!(
            [d.AddressU, d.AddressV, d.AddressW],
            [
                D3D12_TEXTURE_ADDRESS_MODE_WRAP,
                D3D12_TEXTURE_ADDRESS_MODE_BORDER,
                D3D12_TEXTURE_ADDRESS_MODE_MIRROR_ONCE,
            ]
        );
        assert_eq!(d.ComparisonFunc, D3D12_COMPARISON_FUNC_LESS_EQUAL);
    }

    fn fields(mag: u32, min: u32, mip: u32) -> Fields {
        Fields {
            mag,
            min,
            mip,
            mode: 0,
            address: [1, 1, 1],
            anisotropy: 4,
            compare: 0,
            min_lod: 0.0,
            max_lod: 1000.0,
            bias: 0.0,
            border: [0.0; 4],
        }
    }

    #[test]
    fn forced_anisotropy_takes_trilinear_and_low_anisotropic_samplers_only() {
        assert_eq!((parse_anisotropy(Some("16")), parse_anisotropy(Some(" 8 ")), parse_anisotropy(Some("64"))), (16, 8, 16));
        assert_eq!((parse_anisotropy(Some("1")), parse_anisotropy(Some("x")), parse_anisotropy(None)), (0, 0, 0));
        // Trilinear: anisotropic at the degree asked; off: as before.
        let tri = fields(1, 1, 2);
        assert_eq!((tri.host_with(16).Filter.0, tri.host_with(16).MaxAnisotropy), (0x55, 16));
        assert_eq!((tri.host_with(0).Filter.0, tri.host_with(0).MaxAnisotropy), (0x15, 1));
        // Anisotropic at 4: raised to the degree, never lowered.
        let aniso = fields(3, 3, 2);
        assert_eq!(aniso.host_with(16).MaxAnisotropy, 16);
        assert_eq!(aniso.host_with(2).MaxAnisotropy, 4);
        assert_eq!(aniso.host_with(0).MaxAnisotropy, 4);
        // Left alone: point, bilinear with point mips, one level, comparison, minimum.
        for f in [fields(0, 0, 1), fields(1, 1, 1), fields(1, 1, 0), Fields { max_lod: 0.0, ..fields(1, 1, 2) }] {
            assert_eq!(f.host_with(16), f.host_with(0), "{f:?}");
        }
        let shadow = Fields { compare: 3, ..fields(1, 1, 2) };
        assert_eq!(shadow.host_with(16), shadow.host_with(0));
        let minimum = Fields { mode: 1, ..fields(1, 1, 2) };
        assert_eq!(minimum.host_with(16), minimum.host_with(0));
    }

    #[test]
    fn host_layout_samplers_follow_the_same_rule() {
        let desc = |filter: i32, aniso: u32, max_lod: f32| D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER(filter),
            MaxAnisotropy: aniso,
            MinLOD: 0.0,
            MaxLOD: max_lod,
            ..Default::default()
        };
        let tri = forced_host(desc(0x15, 1, 1000.0), 16);
        assert_eq!((tri.Filter.0, tri.MaxAnisotropy), (0x55, 16));
        assert_eq!(forced_host(desc(0x55, 4, 1000.0), 16).MaxAnisotropy, 16);
        assert_eq!(forced_host(desc(0x55, 16, 1000.0), 8).MaxAnisotropy, 16);
        // Off, one level, point, bilinear with point mips, comparison and minimum: as they are.
        for (filter, max_lod, force) in [(0x15, 1000.0, 0), (0x15, 0.0, 16), (0x00, 1000.0, 16), (0x14, 1000.0, 16), (0x95, 1000.0, 16), (0xd5, 1000.0, 16), (0x115, 1000.0, 16)] {
            let d = desc(filter, 1, max_lod);
            assert_eq!(forced_host(d, force), d, "{filter:#x}");
        }
    }

    #[test]
    fn the_level_bias_follows_the_upscaled_scale_and_takes_filtering_samplers_only() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(near(parse_mip_bias(Some("auto"), Some("quality")), -0.585));
        assert!(near(parse_mip_bias(Some("auto"), Some("performance")), -1.0));
        assert_eq!(parse_mip_bias(Some("auto"), Some("dlaa")), 0.0);
        assert_eq!(parse_mip_bias(Some("auto"), None), 0.0);
        assert_eq!(parse_mip_bias(Some("-0.5"), None), -0.5);
        assert_eq!(parse_mip_bias(Some("-9"), None), -3.0);
        assert_eq!(parse_mip_bias(Some("2"), None), 0.0);
        assert_eq!(parse_mip_bias(None, Some("quality")), 0.0);
        let desc = |filter: i32, max_lod: f32| D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER(filter),
            MipLODBias: 0.25,
            MinLOD: 0.0,
            MaxLOD: max_lod,
            ..Default::default()
        };
        assert!(near(biased(desc(0x55, 1000.0), -0.5).MipLODBias, -0.25));
        assert!(near(biased(desc(0x15, 1000.0), -0.5).MipLODBias, -0.25));
        // One level, point, bilinear with point mips, comparison, minimum: as they are.
        for (filter, max_lod) in [(0x15, 0.0), (0x00, 1000.0), (0x14, 1000.0), (0x95, 1000.0), (0xd5, 1000.0), (0x155, 1000.0)] {
            assert_eq!(biased(desc(filter, max_lod), -0.5).MipLODBias, 0.25, "{filter:#x}");
        }
    }
}
