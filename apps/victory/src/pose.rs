//! Where the local player is, for the multiplayer client (`victory_gpu::net`, the F8 console): read from
//! the title's memory, for the one build these places were found in (BLAKE3 `b99f876b…9e93`), taken from
//! ReVictory-RDNA3 (`crates/victory-hle/src/bench.rs`, same build):
//!
//! - `g_pLocalPlayerPed` at +0xAB56E38 and `g_pLocalPlayerVehicle` at +0xAB760C8 (null when on foot);
//! - an entity's matrix at +0x40 (four columns of four floats): column 1 the forward direction, column 3
//!   the position packed by sector (`x = sx * 32 + lx`, `sx` and `sy` the low and high 16 bits of its
//!   fourth float).
//!
//! `PLAYER_GetPlayerPedWorldPosition` (+0x4F93C60) loads `g_pLocalPlayerPed` and reads `ped + 0x70`: its
//! first bytes are compared with those of that build before anything is read, so another build is left
//! alone (its players then send no position). Every read goes through `ReadProcessMemory` on our own
//! process, which fails cleanly instead of faulting while the world loads or an entity goes.

use std::sync::atomic::{AtomicUsize, Ordering};

use victory_gpu::net::Pose;
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

pub(crate) const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
pub(crate) const PLAYER_PED: usize = 0xAB5_6E38;
pub(crate) const PLAYER_VEHICLE: usize = 0xAB7_60C8;
const PLAYER_POS_FN: usize = 0x4F9_3C60;
/// `sub rsp, 0x38; mov rax, [rip + 0x5BC31CD]` (that is `g_pLocalPlayerPed`); `mov rdx, rcx; test rax,
/// rax; je …; vmovaps xmm0, [rax + 0x70]; …`.
const PLAYER_POS_CODE: [u8; 32] = [
    0x48, 0x83, 0xec, 0x38, 0x48, 0x8b, 0x05, 0xcd, 0x31, 0xbc, 0x05, 0x48, 0x89, 0xca, 0x48, 0x85, 0xc0, 0x74, 0x1b, 0xc5, 0xf8, 0x28,
    0x40, 0x70, 0x48, 0x8d, 0x4c, 0x24, 0x20, 0xc5, 0xf8, 0x29,
];

static BASE: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn read<const N: usize>(at: usize) -> Option<[u8; N]> {
    let mut out = [0u8; N];
    let mut done = 0usize;
    // SAFETY: the kernel copies at most N bytes into `out`, and fails cleanly if they cannot be read.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), N, &mut done) };
    (ok != 0 && done == N).then_some(out)
}

pub(crate) fn pointer(at: usize) -> Option<usize> {
    read::<8>(at).map(usize::from_le_bytes).filter(|&p| p != 0)
}

/// Unpacks a sector-packed position (column 3 of an entity's matrix).
pub(crate) fn unpack(raw: [f32; 4]) -> (f32, f32, f32) {
    let bits = raw[3].to_bits();
    let sx = (bits & 0xffff) as u16 as i16;
    let sy = (bits >> 16) as u16 as i16;
    (f32::from(sx) * 32.0 + raw[0], f32::from(sy) * 32.0 + raw[1], raw[2])
}

/// The heading in degrees (0 north, counter-clockwise) of a forward direction.
fn heading(fx: f32, fy: f32) -> f32 {
    if fx == 0.0 && fy == 0.0 { 0.0 } else { (-fx).atan2(fy).to_degrees().rem_euclid(360.0) }
}

fn local() -> Option<Pose> {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 {
        return None;
    }
    let ped = pointer(base + PLAYER_PED)?;
    let vehicle = pointer(base + PLAYER_VEHICLE);
    let entity = vehicle.unwrap_or(ped);
    let raw = read::<64>(entity + 0x40)?;
    let f = |i: usize| f32::from_le_bytes([raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]]);
    let (x, y, z) = unpack([f(12), f(13), f(14), f(15)]);
    // The spawn's placeholder before the world is there, and anything not a place in the world.
    if !(x.is_finite() && y.is_finite() && z.is_finite()) || (x == 0.0 && y == 0.0) || x.abs() > 20_000.0 || y.abs() > 20_000.0 {
        return None;
    }
    Some(Pose { x, y, z, heading: heading(f(4), f(5)), vehicle: vehicle.is_some() })
}

/// Gives the multiplayer client the build's name and, for the build these places are known in and when
/// its code is as expected, the reader of the player's position.
pub fn install(hash: &str, base: usize) {
    victory_gpu::net::set_build(hash);
    if hash != BUILD {
        tracing::info!("multiplayer: the player's position is known for the build {}… only; it is not sent", &BUILD[..16]);
        return;
    }
    if read::<32>(base + PLAYER_POS_FN) != Some(PLAYER_POS_CODE) {
        tracing::warn!("multiplayer: the title's code is not as expected; the player's position is not sent");
        return;
    }
    BASE.store(base, Ordering::Release);
    victory_gpu::net::set_pose_source(local);
    tracing::info!("multiplayer: the player's position is read from the title (for the F8 console's /connect)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sector_positions_unpack_and_headings_turn_the_right_way() {
        let bits = u32::from(3i16 as u16) | (u32::from((-2i16) as u16) << 16);
        let (x, y, z) = unpack([5.5, 31.0, 12.0, f32::from_bits(bits)]);
        assert!((x - 101.5).abs() < 1e-4 && (y + 33.0).abs() < 1e-4 && (z - 12.0).abs() < 1e-6);
        assert!((heading(0.0, 1.0) - 0.0).abs() < 1e-4);
        assert!((heading(-1.0, 0.0) - 90.0).abs() < 1e-4);
        assert!((heading(1.0, 0.0) - 270.0).abs() < 1e-4);
    }

    #[test]
    fn unreadable_memory_reads_as_nothing() {
        assert_eq!(read::<8>(8), None);
        let here = [1u8, 2, 3, 4];
        assert_eq!(read::<4>(here.as_ptr() as usize), Some(here));
    }
}
