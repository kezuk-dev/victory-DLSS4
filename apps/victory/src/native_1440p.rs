//! A 2560x1440 SDR display for the supported Series X retail image (GTA VI
//! 1.0.2.1): the title presents at 3840x2160 on Series X, its scene drawn at
//! 2560x1440 and scaled up by its own temporal pass. With 1440p asked for
//! (`VICTORY_NATIVE_1440P=1`, or `VICTORY_RENDER_1080P=1` for a 1920x1080
//! scene scaled to 1440p), the image's SDR display mode, the scanout
//! reservation, the temporal scene scale and the Settings viewport load are
//! patched before it is mapped: the title then makes a 1440p output, and no
//! 4K pass runs.
//!
//! Ported from DexNom's fork (DexNom/VIctory, `apps/victory/src/native_1440p.rs`,
//! GPL-3.0-or-later), its native 1440p part only. Every field is checked
//! against the stock bytes first: another build is refused, not patched.

use anyhow::{Context, Result, ensure};
use victory_formats::texture::{Dimension, Swizzle, Texture, TextureDesc};
use victory_hle::streamline::Mode;
use victory_loader::PreparedImage;

const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
pub(super) const WIDTH: u32 = 2560;
pub(super) const HEIGHT: u32 = 1440;
/// The 1920x1080 output (`VICTORY_NATIVE_1080P=1`, VIctory-Fusion): the same
/// four fields as the 1440p one, for a 1080p screen. The title's own mode
/// list has 1920x1080 (Belobug/VIctory-Belobug-AMD `resolution.rs`, its
/// `VICTORY_OUTPUT=1920x1080`: about 16 ms less of the card a frame than 4K
/// there), and the scanout reservation is sized for it as for 1440p.
pub(super) const HD: (u32, u32) = (1920, 1080);
/// The 2560x1440 output.
pub(super) const QHD: (u32, u32) = (WIDTH, HEIGHT);
const SDR_MODE: u32 = 0x0615_c100;
const STOCK_SDR_MODE: [u8; 16] = [0, 15, 0, 0, 112, 8, 0, 0, 60, 0, 0, 0, 1, 0, 0, 0];
/// The title's own mode list (+0x615c0c0: 1280x720, 1664x936, 1920x1080,
/// 2560x1440, then [`SDR_MODE`], 3840x2160) holds 2560x1440 one entry
/// before: the title takes the largest, so for a 1080p output that entry
/// is made 1920x1080 too (with only the 4K one patched it made a 2560x1440
/// output, run of 2026-11-27 18:25).
const QHD_MODE: u32 = 0x0615_c0f0;
const STOCK_QHD_MODE: [u8; 16] = [0, 10, 0, 0, 160, 5, 0, 0, 60, 0, 0, 0, 1, 0, 0, 0];
const SCANOUT_RESERVATION: u32 = 0x0247_ad4a;
/// After the back buffers are made in their pool: `cmp rax, 1FFFFFh; jbe +1;
/// int3`, a stop unless under 2 MB of the pool is left. The 1080p output
/// keeps the stock 64 MB pool and jumps over it (`jbe` made `jmp`), as
/// Belobug/VIctory-Belobug-AMD's `VICTORY_OUTPUT=1920x1080` does
/// (`resolution.rs` `POOL_CHECK`): with a pool sized for two 1080p buffers,
/// as the 1440p output has, the title's back buffer allocation failed
/// (E_INVALIDARG, its `int3` at +0x56a2afd, run of 2026-11-27 18:22).
const POOL_CHECK: u32 = 0x0247_af25;
const STOCK_POOL_CHECK: [u8; 9] = [0x48, 0x3d, 0xff, 0xff, 0x1f, 0x00, 0x76, 0x01, 0xcc];
const TEMPORAL_SCALE: u32 = 0x028f_1e7e;
const UI_VIEWPORT_LOAD: u32 = 0x0580_48d4;

/// Patches `image` for an `output` of [`QHD`] or [`HD`]; the scene is drawn
/// at the output's size, or at 1920x1080 with `render_1080p`. Returns the
/// scene's size.
pub(super) fn prepare(image: &mut PreparedImage, output: (u32, u32), render_1080p: bool) -> Result<(u32, u32)> {
    ensure!(output == QHD || output == HD, "only a 2560x1440 or a 1920x1080 output is known");
    let (width, height) = output;
    ensure!(
        image.original_hash.to_hex().as_str() == RETAIL_BUILD,
        "{width}x{height} output is only known for the retail build {RETAIL_BUILD}"
    );

    let mode = field::<16>(image, SDR_MODE)?;
    ensure!(*mode == STOCK_SDR_MODE, "unexpected Series X SDR mode");
    mode[..4].copy_from_slice(&width.to_le_bytes());
    mode[4..8].copy_from_slice(&height.to_le_bytes());
    if output == HD {
        let qhd = field::<16>(image, QHD_MODE)?;
        ensure!(*qhd == STOCK_QHD_MODE, "unexpected 2560x1440 mode");
        qhd[..4].copy_from_slice(&width.to_le_bytes());
        qhd[4..8].copy_from_slice(&height.to_le_bytes());
    }

    // Two 64 KiB-aligned, tiled RGBA8 scanout buffers. The reservation is
    // rounded to 2 MiB, matching the title's allocation check.
    let texture = Texture::new(&TextureDesc {
        dimension: Dimension::Tex2d,
        width,
        height,
        depth_or_array: 1,
        mips: 1,
        format: 28,
        samples: 1,
        swizzle: Swizzle::SW_64KB_D_X,
    })
    .map_err(|error| anyhow::anyhow!("{width}x{height} scanout layout: {error:?}"))?;
    let pool_size =
        u32::try_from((texture.size.next_multiple_of(64 * 1024) * 2).next_multiple_of(2 << 20))?;
    let reservation = field::<5>(image, SCANOUT_RESERVATION)?;
    ensure!(*reservation == [0xb9, 0, 0, 0, 4], "unexpected Series X scanout reservation");
    if output == HD {
        // The stock pool, and no stop for what is left of it.
        let check = field::<9>(image, POOL_CHECK)?;
        ensure!(*check == STOCK_POOL_CHECK, "unexpected back buffer pool check");
        check[6] = 0xeb;
    } else {
        let reservation = field::<5>(image, SCANOUT_RESERVATION)?;
        reservation[1..].copy_from_slice(&pool_size.to_le_bytes());
    }

    let scale = field::<4>(image, TEMPORAL_SCALE)?;
    ensure!(*scale == (2.0f32 / 3.0).to_le_bytes(), "unexpected Series X temporal scene scale");
    let (render_width, render_height) = if render_1080p { HD } else { output };
    *scale = (render_width as f32 / width as f32).to_le_bytes();

    // Settings lays out its preview panels with a viewport setter of its
    // own that loads the legacy UI size (3840x2160) even when a 1440p UI
    // surface was made: it reads the selected SDR mode instead.
    let viewport = field::<8>(image, UI_VIEWPORT_LOAD)?;
    ensure!(
        *viewport == [0xc5, 0xfb, 0x10, 0x0d, 0x10, 0xf0, 0x13, 0x05],
        "unexpected Settings viewport size load"
    );
    let displacement = (SDR_MODE as i32) - (UI_VIEWPORT_LOAD as i32 + 8);
    viewport[4..].copy_from_slice(&displacement.to_le_bytes());
    Ok((render_width, render_height))
}

/// The title's renderer selection: `mov eax, 6; cmovne eax, ecx` (the
/// title's own temporal pass, or on Series S with the upscaler there the
/// FidelityFX path, 7).
const RENDERER_SELECTION: u32 = 0x007e_9421;
const STOCK_RENDERER_SELECTION: [u8; 8] = [0xb8, 6, 0, 0, 0, 0x0f, 0x45, 0xc1];
/// The FidelityFX path's render size: the console check's result (Series S)
/// is noted as the FidelityFX quality mode and picks the scaled branch
/// (`movzx eax, al; mov [r14+0x90], eax; test al, al; jne`), whose scale
/// multiplies the output size.
const UPSCALER_SIZING: u32 = 0x028e_f69a;
const STOCK_UPSCALER_SIZING: [u8; 14] = [0x0f, 0xb6, 0xc0, 0x41, 0x89, 0x86, 0x90, 0, 0, 0, 0x84, 0xc0, 0x75, 0x0a];
/// The native branch's load of 1.0, and the scaled branch's of the scale.
const NATIVE_LOAD: u32 = 0x028e_f6a8;
const STOCK_NATIVE_LOAD: [u8; 10] = [0xc5, 0xfa, 0x10, 0x05, 0x28, 0x78, 0x6d, 0x03, 0xeb, 0x08];
const SCALED_LOAD: u32 = 0x028e_f6b2;
const STOCK_SCALED_LOAD: [u8; 8] = [0xc5, 0xfa, 0x10, 0x05, 0xa2, 0xe2, 0x86, 0x03];
/// The scale the scaled branch loads (shared with other code: not written).
const UPSCALER_SCALE: u32 = 0x0615_d95c;

/// Makes the title render through its FidelityFX upscaler path (renderer 7,
/// as Series S does) with the scene at `mode`'s scale of the output, so that
/// DLSS can take its upscale dispatches over (`victory_hle::modules::fidelityfx`).
/// On Series X the stock title uses its own temporal pass instead and never
/// loads its upscaler. The FidelityFX quality mode the title notes is
/// `mode`'s; the temporal scene scale (the title's own pass, and
/// `prepare`'s 1440p patch) is set to the same scale, as the stock Series X
/// image pairs them (2/3 each). Every patched instruction is checked against
/// the stock bytes first; nothing is written if one differs.
///
/// From DexNom's fork (DexNom/VIctory, `apps/victory/src/native_1440p.rs`,
/// `prepare_fsr_4k`, GPL-3.0-or-later), there for a 4K output; kept here
/// with the 1440p one.
pub(super) fn prepare_upscaler(image: &mut PreparedImage, mode: Mode) -> Result<()> {
    ensure!(
        image.original_hash.to_hex().as_str() == RETAIL_BUILD,
        "the upscaler path is only known for the retail build {RETAIL_BUILD}"
    );
    ensure!(*field::<8>(image, RENDERER_SELECTION)? == STOCK_RENDERER_SELECTION, "unexpected renderer selection");
    ensure!(*field::<14>(image, UPSCALER_SIZING)? == STOCK_UPSCALER_SIZING, "unexpected upscaler render size selection");
    ensure!(*field::<10>(image, NATIVE_LOAD)? == STOCK_NATIVE_LOAD, "unexpected upscaler native scale load");
    ensure!(*field::<8>(image, SCALED_LOAD)? == STOCK_SCALED_LOAD, "unexpected upscaler scaled load");
    ensure!(*field::<4>(image, UPSCALER_SCALE)? == (2.0f32 / 3.0).to_le_bytes(), "unexpected upscaler scale");
    let temporal = f32::from_le_bytes(*field::<4>(image, TEMPORAL_SCALE)?);
    ensure!(
        temporal == 2.0 / 3.0 || temporal == 1.0,
        "unexpected temporal scene scale {temporal} (stock 2/3, or 1 with the 1440p output)"
    );
    // Renderer 7 every time it is asked (the console check has run).
    *field::<8>(image, RENDERER_SELECTION)? = [0xb8, 7, 0, 0, 0, 0x90, 0x90, 0x90];
    // `mov eax, mode; mov [r14+0x90], eax; jmp scaled`.
    *field::<14>(image, UPSCALER_SIZING)? = [0xb8, mode.ffx_mode(), 0, 0, 0, 0x41, 0x89, 0x86, 0x90, 0, 0, 0, 0xeb, 0x0a];
    if mode != Mode::Quality {
        // The jump leaves the native branch unreached: its load's operand
        // becomes a literal of ours, which the scaled branch loads.
        let literal = NATIVE_LOAD + 4;
        *field::<4>(image, literal)? = mode.scale().to_le_bytes();
        let displacement = literal as i32 - (SCALED_LOAD as i32 + 8);
        *field::<4>(image, SCALED_LOAD + 4)? = displacement.to_le_bytes();
    }
    *field::<4>(image, TEMPORAL_SCALE)? = mode.scale().to_le_bytes();
    Ok(())
}

fn field<const N: usize>(image: &mut PreparedImage, rva: u32) -> Result<&mut [u8; N]> {
    let offset = image.info.rva_to_file_offset(rva).context("display profile field missing")? as usize;
    image
        .bytes
        .get_mut(offset..offset + N)
        .context("incomplete display profile field")?
        .try_into()
        .context("invalid display profile field length")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the retail executable named by `VICTORY_DISPLAY_PROFILE_TEST_IMAGE`
    /// (not part of the repository): the four fields hold what a 1440p
    /// output needs, for both scene sizes; without it, nothing is checked.
    #[test]
    fn patches_the_retail_image_for_1440p() {
        let Some(path) = std::env::var_os("VICTORY_DISPLAY_PROFILE_TEST_IMAGE") else {
            return;
        };
        let bytes = std::fs::read(path).unwrap();
        for (output, render_1080p, scene) in
            [(QHD, false, (2560, 1440)), (QHD, true, (1920, 1080)), (HD, false, (1920, 1080)), (HD, true, (1920, 1080))]
        {
            let mut image = victory_loader::prepare(&bytes).unwrap();
            assert_eq!(prepare(&mut image, output, render_1080p).unwrap(), scene);
            let mode = *field::<16>(&mut image, SDR_MODE).unwrap();
            assert_eq!(mode[..4], output.0.to_le_bytes());
            assert_eq!(mode[4..8], output.1.to_le_bytes());
            let scale = f32::from_le_bytes(*field::<4>(&mut image, TEMPORAL_SCALE).unwrap());
            assert_eq!((output.0 as f32 * scale) as u32, scene.0);
            let load = *field::<8>(&mut image, UI_VIEWPORT_LOAD).unwrap();
            let disp = i32::from_le_bytes(load[4..].try_into().unwrap());
            assert_eq!(UI_VIEWPORT_LOAD.wrapping_add(8).wrapping_add_signed(disp), SDR_MODE);
            // 1080p: the stock pool, its left-over stop jumped over; 1440p:
            // the pool sized for its two buffers, the stop as it was.
            let reservation = *field::<5>(&mut image, SCANOUT_RESERVATION).unwrap();
            let check = *field::<9>(&mut image, POOL_CHECK).unwrap();
            let qhd = *field::<16>(&mut image, QHD_MODE).unwrap();
            assert_eq!(qhd[..8], if output == HD { mode[..8].to_vec() } else { STOCK_QHD_MODE[..8].to_vec() });
            if output == HD {
                assert_eq!(reservation, [0xb9, 0, 0, 0, 4]);
                assert_eq!(check[6], 0xeb);
                let mut expected = STOCK_POOL_CHECK;
                expected[6] = 0xeb;
                assert_eq!(check, expected);
            } else {
                assert_ne!(reservation, [0xb9, 0, 0, 0, 4]);
                assert_eq!(check, STOCK_POOL_CHECK);
            }
            // Patched once, the image is no longer the stock one: refused.
            assert!(prepare(&mut image, output, render_1080p).is_err());
        }
    }

    /// Without the title: the 1080p scanout pair fits the title's check
    /// (two 64 KiB-aligned buffers, rounded to 2 MiB, under the stock 64 MiB
    /// reservation), as the 1440p one does.
    #[test]
    fn scanout_reservations_fit_the_stock_pool() {
        for (width, height) in [QHD, HD] {
            let texture = Texture::new(&TextureDesc {
                dimension: Dimension::Tex2d,
                width,
                height,
                depth_or_array: 1,
                mips: 1,
                format: 28,
                samples: 1,
                swizzle: Swizzle::SW_64KB_D_X,
            })
            .unwrap();
            let pool = (texture.size.next_multiple_of(64 * 1024) * 2).next_multiple_of(2 << 20);
            assert!(pool >= u64::from(width) * u64::from(height) * 4 * 2, "{width}x{height}: {pool}");
            assert!(pool <= 64 << 20, "{width}x{height}: {pool}");
            assert_eq!(pool % (2 << 20), 0);
        }
    }

    /// With the retail executable (as above): the upscaler path at each
    /// scale, alone (4K output) and after the 1440p patch; the scaled
    /// branch then loads the mode's scale and the noted mode is its
    /// FidelityFX mode.
    #[test]
    fn patches_the_upscaler_path() {
        let Some(path) = std::env::var_os("VICTORY_DISPLAY_PROFILE_TEST_IMAGE") else {
            return;
        };
        let bytes = std::fs::read(path).unwrap();
        for native in [None, Some(QHD), Some(HD)] {
            for mode in [Mode::Dlaa, Mode::Quality, Mode::Balanced, Mode::Performance, Mode::UltraPerformance] {
                let mut image = victory_loader::prepare(&bytes).unwrap();
                if let Some(output) = native {
                    prepare(&mut image, output, false).unwrap();
                }
                prepare_upscaler(&mut image, mode).unwrap();
                assert_eq!(*field::<8>(&mut image, RENDERER_SELECTION).unwrap(), [0xb8, 7, 0, 0, 0, 0x90, 0x90, 0x90]);
                let sizing = *field::<14>(&mut image, UPSCALER_SIZING).unwrap();
                assert_eq!(sizing[1], mode.ffx_mode());
                assert_eq!(sizing[12..], [0xeb, 0x0a]);
                // The jump lands on the scaled load.
                assert_eq!(UPSCALER_SIZING + 14 + 0x0a, SCALED_LOAD);
                let disp = i32::from_le_bytes(*field::<4>(&mut image, SCALED_LOAD + 4).unwrap());
                let loaded = (SCALED_LOAD + 8).wrapping_add_signed(disp);
                assert_eq!(f32::from_le_bytes(*field::<4>(&mut image, loaded).unwrap()), mode.scale());
                assert_eq!(f32::from_le_bytes(*field::<4>(&mut image, TEMPORAL_SCALE).unwrap()), mode.scale());
                // The shared constant stays as it was.
                assert_eq!(*field::<4>(&mut image, UPSCALER_SCALE).unwrap(), (2.0f32 / 3.0).to_le_bytes());
                // Patched once, refused.
                assert!(prepare_upscaler(&mut image, mode).is_err());
            }
        }
    }
}
