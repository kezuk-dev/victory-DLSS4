//! The keys of the keyboard's stand-in pad with GTA PC keys (`VICTORY_KBM_GTA=1`): which key or mouse
//! button presses which pad button, pushes which stick or pulls which trigger. The input module
//! (`victory-hle` `gameinput.rs`) reads the table at every poll (8 ms); the keys menu (F2,
//! `host/keys_menu.rs`) changes it while the game runs, so a change counts at once, and writes it to
//! `victory-binds.txt` beside the F1 menu's file (`VICTORY_MENU_FILE`), or where `VICTORY_BINDS_FILE`
//! says. Read once at start, over the defaults; a line it does not know is left out.
//!
//! The defaults are the table GTA PC keys had before (Belobug/VIctory-Belobug-AMD #295), so with no file
//! nothing changes; each action takes up to three keys. Keys are virtual keys as the game's window sees
//! them: with `VICTORY_IME_ENGLISH=1` (the launcher's), that of the US layout, so W is the key left of E
//! whatever is printed on it; [`key_name`] gives what is printed on it on the player's own layout.

use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

/// The pad's buttons, as `gameinput.rs` reports them to the title.
pub const MENU: u32 = 0x1;
pub const VIEW: u32 = 0x2;
pub const A: u32 = 0x4;
pub const B: u32 = 0x8;
pub const X: u32 = 0x10;
pub const Y: u32 = 0x20;
pub const UP: u32 = 0x40;
pub const DOWN: u32 = 0x80;
pub const LEFT: u32 = 0x100;
pub const RIGHT: u32 = 0x200;
pub const LEFT_SHOULDER: u32 = 0x400;
pub const RIGHT_SHOULDER: u32 = 0x800;
pub const LEFT_STICK: u32 = 0x1000;
pub const RIGHT_STICK: u32 = 0x2000;

/// Keys an action takes at most.
pub const SLOTS: usize = 3;

/// The mouse buttons that can be bound (left, right, middle), as virtual keys.
pub const MOUSE: [u16; 3] = [0x01, 0x02, 0x04];

/// What an action does to the pad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out {
    Button(u32),
    LeftTrigger,
    RightTrigger,
    /// A stick's axis pushed to this end (1 or -1).
    LeftX(f32),
    LeftY(f32),
    RightX(f32),
    RightY(f32),
}

pub struct Action {
    /// Its name in the file.
    pub id: &'static str,
    /// Its name in the menu.
    pub name: &'static str,
    pub out: Out,
    /// Its keys at first (0: none).
    pub default: [u16; SLOTS],
}

const fn action(id: &'static str, name: &'static str, out: Out, default: [u16; SLOTS]) -> Action {
    Action { id, name, out, default }
}

/// The actions, in the menu's order.
#[rustfmt::skip]
pub const ACTIONS: &[Action] = &[
    action("FORWARD", "Avancer", Out::LeftY(1.0), [b'W' as u16, 0, 0]),
    action("BACK", "Reculer", Out::LeftY(-1.0), [b'S' as u16, 0, 0]),
    action("LEFT", "Aller à gauche", Out::LeftX(-1.0), [b'A' as u16, 0, 0]),
    action("RIGHT", "Aller à droite", Out::LeftX(1.0), [b'D' as u16, 0, 0]),
    action("SPRINT", "Sprinter", Out::Button(A), [0xA0, 0xA1, 0]),
    action("JUMP", "Sauter, grimper", Out::Button(X), [0x20, b'X' as u16, 0]),
    action("SHOOT", "Tirer", Out::RightTrigger, [0x01, 0, 0]),
    action("AIM", "Viser", Out::LeftTrigger, [0x02, 0, 0]),
    action("RELOAD", "Recharger, frapper", Out::Button(B), [b'R' as u16, 0, 0]),
    action("VEHICLE", "Monter, descendre (véhicule)", Out::Button(Y), [b'F' as u16, 0, 0]),
    action("WEAPONS", "Roue des armes", Out::Button(LEFT_SHOULDER), [0x09, 0, 0]),
    action("COVER", "Se couvrir, frein à main", Out::Button(RIGHT_SHOULDER), [b'Q' as u16, 0, 0]),
    action("CROUCH", "S'accroupir, klaxon", Out::Button(LEFT_STICK), [0xA2, 0xA3, 0]),
    action("LOOK_BACK", "Regarder derrière", Out::Button(RIGHT_STICK), [b'C' as u16, 0x14, b'H' as u16]),
    action("LOOK_BACK_MOUSE", "Regarder derrière (souris)", Out::Button(RIGHT_STICK), [0x04, 0, 0]),
    action("INTERACT", "Interagir", Out::Button(RIGHT), [b'E' as u16, 0x27, 0]),
    action("PHONE", "Téléphone", Out::Button(UP), [0x26, b'M' as u16, 0]),
    action("MINIMAP", "Mini-carte", Out::Button(DOWN), [0x28, b'Z' as u16, 0]),
    action("THROW", "Lancer", Out::Button(LEFT), [b'G' as u16, 0x25, 0]),
    action("CAMERA", "Changer de caméra", Out::Button(VIEW), [b'V' as u16, 0, 0]),
    action("PAUSE", "Pause, carte", Out::Button(MENU), [0x1B, b'P' as u16, 0]),
    action("CONFIRM", "Valider (menus)", Out::Button(A), [0x0D, 0, 0]),
    action("CANCEL", "Retour (menus)", Out::Button(B), [0x08, 0, 0]),
    action("LOOK_UP", "Caméra vers le haut", Out::RightY(1.0), [b'I' as u16, 0, 0]),
    action("LOOK_DOWN", "Caméra vers le bas", Out::RightY(-1.0), [b'K' as u16, 0, 0]),
    action("LOOK_LEFT", "Caméra à gauche", Out::RightX(-1.0), [b'J' as u16, 0, 0]),
    action("LOOK_RIGHT", "Caméra à droite", Out::RightX(1.0), [b'L' as u16, 0, 0]),
];

/// A pad's state from the keys: buttons, triggers 0 to 1, sticks -1 to 1 (up positive).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
}

pub type Keys = Vec<[u16; SLOTS]>;

fn defaults() -> Keys {
    ACTIONS.iter().map(|a| a.default).collect()
}

/// The defaults by where the keys are, not what is printed on them: the US letters of [`ACTIONS`] as the
/// game's window sees the keys at those places. With `VICTORY_IME_ENGLISH=1` and the US layout installed,
/// the window uses it and they stay; else (on this PC only the French layout is installed, so the switch
/// never took) each goes through its US scan code to the key the layout in use puts there: W A S D are Z Q
/// S D on an AZERTY keyboard, not its W, A, S and D.
fn placed(keys: Keys) -> Keys {
    keys.into_iter().map(|row| row.map(at_us_place)).collect()
}

#[cfg(windows)]
fn at_us_place(vk: u16) -> u16 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, MAPVK_VSC_TO_VK, MapVirtualKeyExW};
    // The scan codes of the US letters (set 1).
    const SCANS: [(u8, u32); 26] = [
        (b'Q', 0x10), (b'W', 0x11), (b'E', 0x12), (b'R', 0x13), (b'T', 0x14), (b'Y', 0x15), (b'U', 0x16),
        (b'I', 0x17), (b'O', 0x18), (b'P', 0x19), (b'A', 0x1E), (b'S', 0x1F), (b'D', 0x20), (b'F', 0x21),
        (b'G', 0x22), (b'H', 0x23), (b'J', 0x24), (b'K', 0x25), (b'L', 0x26), (b'Z', 0x2C), (b'X', 0x2D),
        (b'C', 0x2E), (b'V', 0x2F), (b'B', 0x30), (b'N', 0x31), (b'M', 0x32),
    ];
    let Some(&(_, scan)) = SCANS.iter().find(|(c, _)| u16::from(*c) == vk) else { return vk };
    if game_uses_us_layout() {
        return vk;
    }
    // SAFETY: a plain translation with the layout of this thread (the process's).
    let placed = unsafe { MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK, GetKeyboardLayout(0)) };
    u16::try_from(placed).ok().filter(|&v| v != 0).unwrap_or(vk)
}

#[cfg(not(windows))]
fn at_us_place(vk: u16) -> u16 {
    vk
}

/// Whether the US letters stay as they are: the game's window gets the US layout (`VICTORY_IME_ENGLISH=1` and
/// that layout installed), or the stand-in pad does not take these keys (`VICTORY_KBM_GTA` off: tests, a run
/// not started by the launcher).
#[cfg(windows)]
fn game_uses_us_layout() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL};
    static US: OnceLock<bool> = OnceLock::new();
    *US.get_or_init(|| {
        let on = |name: &str| std::env::var(name).is_ok_and(|v| matches!(v.trim(), "1" | "true" | "on" | "yes"));
        if !on("VICTORY_KBM_GTA") {
            return true;
        }
        let english = on("VICTORY_IME_ENGLISH");
        // SAFETY: plain queries into a buffer of the size asked for.
        let installed = unsafe {
            let mut list: Vec<HKL> = vec![std::ptr::null_mut(); GetKeyboardLayoutList(0, std::ptr::null_mut()).max(0) as usize];
            let n = GetKeyboardLayoutList(list.len() as i32, list.as_mut_ptr()).max(0) as usize;
            list.iter().take(n).any(|&h| h as usize & 0xFFFF_FFFF == 0x0409_0409)
        };
        english && installed
    })
}

/// The table now (read at start from the file, over the defaults).
pub fn table() -> &'static RwLock<Keys> {
    static TABLE: OnceLock<RwLock<Keys>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut keys = placed(defaults());
        if let Some(text) = file().and_then(|p| std::fs::read_to_string(p).ok()) {
            read(&text, &mut keys);
        }
        RwLock::new(keys)
    })
}

/// A copy of the table.
pub fn current() -> Keys {
    table().read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The pad that keys held make: `held(vk)` says whether a key (or mouse button) is down.
pub fn pad_of(held: impl Fn(u16) -> bool) -> Pad {
    let keys = table().read().unwrap_or_else(|e| e.into_inner());
    pad_from(&keys, held)
}

pub fn pad_from(keys: &[[u16; SLOTS]], held: impl Fn(u16) -> bool) -> Pad {
    let mut pad = Pad::default();
    for (action, keys) in ACTIONS.iter().zip(keys) {
        if !keys.iter().any(|&vk| vk != 0 && held(vk)) {
            continue;
        }
        match action.out {
            Out::Button(bit) => pad.buttons |= bit,
            Out::LeftTrigger => pad.left_trigger = 1.0,
            Out::RightTrigger => pad.right_trigger = 1.0,
            Out::LeftX(v) => pad.left_x += v,
            Out::LeftY(v) => pad.left_y += v,
            Out::RightX(v) => pad.right_x += v,
            Out::RightY(v) => pad.right_y += v,
        }
    }
    for axis in [&mut pad.left_x, &mut pad.left_y, &mut pad.right_x, &mut pad.right_y] {
        *axis = axis.clamp(-1.0, 1.0);
    }
    pad
}

/// The mouse as the stand-in pad's right stick (the camera): on, how fast, and up and down the other way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouse {
    pub stick: bool,
    pub sensitivity: f32,
    pub invert: bool,
}

pub const MOUSE_DEFAULT: Mouse = Mouse { stick: true, sensitivity: 1.0, invert: false };

/// The sensitivities the keys menu goes through.
pub const SENSITIVITIES: [f32; 12] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];

/// The mouse's settings now (read at start from the file, over the defaults).
pub fn mouse() -> Mouse {
    *mouse_cell().read().unwrap_or_else(|e| e.into_inner())
}

fn mouse_cell() -> &'static RwLock<Mouse> {
    static MOUSE_NOW: OnceLock<RwLock<Mouse>> = OnceLock::new();
    MOUSE_NOW.get_or_init(|| {
        let mut m = MOUSE_DEFAULT;
        if let Some(text) = file().and_then(|p| std::fs::read_to_string(p).ok()) {
            read_mouse(&text, &mut m);
        }
        RwLock::new(m)
    })
}

/// Puts the mouse's settings, and writes them with the keys.
pub fn set_mouse(m: Mouse) -> Result<(), String> {
    *mouse_cell().write().unwrap_or_else(|e| e.into_inner()) = m;
    save()
}

fn read_mouse(text: &str, m: &mut Mouse) {
    for line in text.lines() {
        let Some((id, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        match id.trim() {
            "MOUSE_STICK" => m.stick = value != "0",
            "MOUSE_INVERT" => m.invert = value == "1",
            "MOUSE_SENSITIVITY" => {
                if let Ok(s) = value.parse::<f32>()
                    && (0.05..=20.0).contains(&s)
                {
                    m.sensitivity = s;
                }
            }
            _ => {}
        }
    }
}

/// How far a stick goes from the middle before the game counts it (its own dead zone): a mouse that
/// moves at all pushes the stick at least this far, so that slow moves turn the camera too.
const DEAD_ZONE: f32 = 0.18;
/// Mouse counts a second that push the stick all the way, at sensitivity 1.
const FULL_SPEED: f32 = 1800.0;
/// The mouse's speed is what it moved over this long, in seconds (a poll is 8 ms and counts come in
/// bursts; still for that long, the stick is back in the middle).
const WINDOW: f32 = 0.040;

/// The right stick a mouse makes: its speed over the last [`WINDOW`] as how far the stick is pushed.
#[derive(Clone, Debug, Default)]
pub struct MouseStick {
    /// Moves of the last polls: (seconds, dx, dy), the newest last.
    recent: std::collections::VecDeque<(f32, i64, i64)>,
}

impl MouseStick {
    /// The stick (x right, y up) after the mouse moved `(dx, dy)` counts (y down) in `dt` seconds.
    pub fn step(&mut self, (dx, dy): (i64, i64), dt: f32, m: &Mouse) -> (f32, f32) {
        self.recent.push_back((dt.clamp(0.0, 0.1), dx, dy));
        while self.recent.iter().map(|r| r.0).sum::<f32>() > WINDOW + 1e-4 && self.recent.len() > 1 {
            self.recent.pop_front();
        }
        let (sx, sy) = self.recent.iter().fold((0, 0), |(x, y), r| (x + r.1, y + r.2));
        let speed = (sx as f32 / WINDOW, sy as f32 / WINDOW);
        let full = FULL_SPEED / m.sensitivity.max(0.05);
        let push = |v: f32| {
            let a = (v.abs() / full).min(1.0);
            if a < 0.004 { 0.0 } else { v.signum() * (DEAD_ZONE + (1.0 - DEAD_ZONE) * a) }
        };
        let y = -push(speed.1);
        (push(speed.0), if m.invert { -y } else { y })
    }

    pub fn reset(&mut self) {
        self.recent.clear();
    }
}

/// Puts `vk` (0: none) as key `slot` of action `i`, and writes the table to its file.
pub fn set(i: usize, slot: usize, vk: u16) -> Result<(), String> {
    {
        let mut keys = table().write().unwrap_or_else(|e| e.into_inner());
        let Some(row) = keys.get_mut(i) else { return Ok(()) };
        row[slot.min(SLOTS - 1)] = vk;
    }
    save()
}

/// Every action and the mouse back to their defaults, written.
pub fn reset() -> Result<(), String> {
    *table().write().unwrap_or_else(|e| e.into_inner()) = placed(defaults());
    *mouse_cell().write().unwrap_or_else(|e| e.into_inner()) = MOUSE_DEFAULT;
    save()
}

/// The other actions a key is one of the keys of.
pub fn users_of(vk: u16, except: usize) -> Vec<usize> {
    if vk == 0 {
        return Vec::new();
    }
    let keys = table().read().unwrap_or_else(|e| e.into_inner());
    keys.iter().enumerate().filter(|&(i, row)| i != except && row.contains(&vk)).map(|(i, _)| i).collect()
}

/// Where the table is written: `VICTORY_BINDS_FILE`, else `victory-binds.txt` beside the F1 menu's file.
/// None without either (tests, a run not started by the launcher): the defaults, not written.
pub fn file() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VICTORY_BINDS_FILE") {
        return Some(PathBuf::from(p));
    }
    let menu = PathBuf::from(std::env::var_os("VICTORY_MENU_FILE")?);
    Some(menu.with_file_name("victory-binds.txt"))
}

fn save() -> Result<(), String> {
    let Some(path) = file() else { return Err("pas de fichier de touches : lancé hors du lanceur".to_owned()) };
    let mut text = write(&current());
    let m = mouse();
    text.push_str(&format!(
        "# The mouse as the right stick (the camera): 1 on, 0 off; how fast; 1 for up and down the other way.\r\n\
         MOUSE_STICK={}\r\nMOUSE_SENSITIVITY={}\r\nMOUSE_INVERT={}\r\n",
        u8::from(m.stick),
        m.sensitivity,
        u8::from(m.invert)
    ));
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    tracing::info!(path = %path.display(), "keys menu: keys saved");
    Ok(())
}

/// The file's text: one action a line, `ID=0x57,0xA0,0` (virtual keys, 0 for none).
pub fn write(keys: &[[u16; SLOTS]]) -> String {
    let mut text = String::from(
        "# Saved by the keys menu (F2): the keys of the stand-in pad with GTA PC keys, one action a line,\r\n\
         # its virtual keys (US layout; 0x01 left mouse button, 0x02 right, 0x04 middle; 0: none).\r\n",
    );
    for (action, row) in ACTIONS.iter().zip(keys) {
        let row: Vec<String> = row.iter().map(|vk| format!("0x{vk:02X}")).collect();
        text.push_str(&format!("{}={}\r\n", action.id, row.join(",")));
    }
    text
}

/// Reads a file's lines over `keys`.
pub fn read(text: &str, keys: &mut Keys) {
    for line in text.lines() {
        let Some((id, values)) = line.split_once('=') else { continue };
        let Some(i) = ACTIONS.iter().position(|a| a.id == id.trim()) else { continue };
        let mut row = [0u16; SLOTS];
        for (slot, value) in row.iter_mut().zip(values.split(',')) {
            let value = value.trim();
            let parsed = match value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
                Some(hex) => u16::from_str_radix(hex, 16).ok(),
                None => value.parse().ok(),
            };
            *slot = parsed.filter(|&vk| vk <= 0xFE).unwrap_or(0);
        }
        keys[i] = row;
    }
}

/// A key's name as printed on the player's keyboard, for the menu.
pub fn key_name(vk: u16) -> String {
    let fixed = match vk {
        0 => "—",
        0x01 => "Clic gauche",
        0x02 => "Clic droit",
        0x04 => "Clic molette",
        0x05 => "Souris 4",
        0x06 => "Souris 5",
        0x08 => "Retour arr.",
        0x09 => "Tab",
        0x0D => "Entrée",
        0x13 => "Pause",
        0x14 => "Verr. maj",
        0x1B => "Échap",
        0x20 => "Espace",
        0x21 => "Pg préc.",
        0x22 => "Pg suiv.",
        0x23 => "Fin",
        0x24 => "Début",
        0x25 => "←",
        0x26 => "↑",
        0x27 => "→",
        0x28 => "↓",
        0x2C => "Impr. écran",
        0x2D => "Inser",
        0x2E => "Suppr",
        0x5B | 0x5C => "Windows",
        0x5D => "Menu",
        0x6A => "Pavé *",
        0x6B => "Pavé +",
        0x6D => "Pavé -",
        0x6E => "Pavé .",
        0x6F => "Pavé /",
        0x90 => "Verr. num",
        0x91 => "Arrêt défil",
        0xA0 => "Maj gauche",
        0xA1 => "Maj droite",
        0xA2 => "Ctrl gauche",
        0xA3 => "Ctrl droit",
        0xA4 => "Alt",
        0xA5 => "Alt Gr",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_owned();
    }
    match vk {
        0x30..=0x39 | 0x41..=0x5A => printed(vk).unwrap_or_else(|| char::from(vk as u8).to_string()),
        0x60..=0x69 => format!("Pavé {}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => printed(vk).unwrap_or_else(|| format!("Touche {vk:02X}")),
    }
}

/// What is printed on the key `vk` of the US layout on the player's own layout (the first one installed
/// that is not US English), when the game's window uses the US one (`VICTORY_IME_ENGLISH=1`); else on
/// the layout in use.
#[cfg(windows)]
fn printed(vk: u16) -> Option<String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, GetKeyboardLayoutList, HKL, MAPVK_VK_TO_CHAR, MAPVK_VK_TO_VSC, MAPVK_VSC_TO_VK, MapVirtualKeyExW,
    };
    static LAYOUTS: OnceLock<(usize, usize)> = OnceLock::new();
    let (us, own) = *LAYOUTS.get_or_init(|| {
        // SAFETY: plain queries into a buffer of the size asked for.
        unsafe {
            let mut list: Vec<HKL> = vec![std::ptr::null_mut(); GetKeyboardLayoutList(0, std::ptr::null_mut()).max(0) as usize];
            let n = GetKeyboardLayoutList(list.len() as i32, list.as_mut_ptr()).max(0) as usize;
            list.truncate(n);
            let us = list.iter().find(|&&h| h as usize & 0xFFFF == 0x0409).copied();
            let own = list.iter().find(|&&h| h as usize & 0xFFFF != 0x0409).copied();
            let english = std::env::var("VICTORY_IME_ENGLISH").is_ok_and(|v| matches!(v.trim(), "1" | "true" | "on" | "yes"));
            match (english, us, own) {
                (true, Some(us), Some(own)) => (us as usize, own as usize),
                _ => {
                    let now = GetKeyboardLayout(0) as usize;
                    (now, now)
                }
            }
        }
    });
    // SAFETY: plain translations with layouts the system listed.
    let c = unsafe {
        let mut own_vk = u32::from(vk);
        if us != own {
            let scan = MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, us as HKL);
            own_vk = MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK, own as HKL);
        }
        MapVirtualKeyExW(own_vk, MAPVK_VK_TO_CHAR, own as HKL) & 0x7FFF
    };
    char::from_u32(c).filter(|c| !c.is_control() && *c != ' ').map(|c| c.to_uppercase().collect())
}

#[cfg(not(windows))]
fn printed(_vk: u16) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_gta_pc_keys_of_before() {
        let keys = defaults();
        let down = |list: &'static [u16]| move |vk: u16| list.contains(&vk);
        let pad = pad_from(&keys, down(&[b'W' as u16, 0xA0, 0x20, b'R' as u16, b'F' as u16, 0x09, b'Q' as u16, 0xA2, b'C' as u16, b'E' as u16, b'Z' as u16, b'V' as u16, 0x1B]));
        assert_eq!(pad.buttons, A | X | B | Y | LEFT_SHOULDER | RIGHT_SHOULDER | LEFT_STICK | RIGHT_STICK | RIGHT | DOWN | VIEW | MENU);
        assert_eq!((pad.left_y, pad.left_trigger, pad.right_trigger), (1.0, 0.0, 0.0));
        let mouse = pad_from(&keys, down(&[0x01, 0x02, 0x04]));
        assert_eq!((mouse.buttons, mouse.left_trigger, mouse.right_trigger), (RIGHT_STICK, 1.0, 1.0));
        // Opposite keys cancel; a stick goes no further than 1.
        let both = pad_from(&keys, down(&[b'A' as u16, b'D' as u16, b'W' as u16]));
        assert_eq!((both.left_x, both.left_y), (0.0, 1.0));
    }

    #[test]
    fn the_file_reads_back_what_it_wrote_and_skips_what_it_does_not_know() {
        let mut keys = defaults();
        keys[0] = [b'Z' as u16, 0x26, 0];
        keys[6] = [0x20, 0, 0];
        let text = write(&keys);
        let mut back = defaults();
        read(&text, &mut back);
        assert_eq!(back, keys);
        let mut odd = defaults();
        read("# a comment\nNOPE=0x41\nJUMP=32,0x999,x\nFORWARD\n", &mut odd);
        let jump = ACTIONS.iter().position(|a| a.id == "JUMP").unwrap();
        assert_eq!(odd[jump], [0x20, 0, 0]);
        assert_eq!(odd[0], defaults()[0]);
    }

    #[test]
    fn the_mouse_pushes_the_stick_past_the_dead_zone_and_lets_go_when_still() {
        let m = MOUSE_DEFAULT;
        let mut s = MouseStick::default();
        // A slow move right and up: the stick goes right past the dead zone, and up.
        let mut last = (0.0, 0.0);
        for _ in 0..10 {
            last = s.step((2, -2), 0.008, &m);
        }
        assert!(last.0 > DEAD_ZONE && last.0 < 0.5 && last.1 > DEAD_ZONE, "{last:?}");
        // A fast one: all the way.
        for _ in 0..10 {
            last = s.step((60, 0), 0.008, &m);
        }
        assert!((last.0 - 1.0).abs() < 1e-5, "{last:?}");
        // Still: back to the middle within a tenth of a second.
        for _ in 0..13 {
            last = s.step((0, 0), 0.008, &m);
        }
        assert_eq!(last, (0.0, 0.0));
        // Upside down and more sensitive.
        let m = Mouse { stick: true, sensitivity: 2.0, invert: true };
        let mut s = MouseStick::default();
        for _ in 0..10 {
            last = s.step((0, -2), 0.008, &m);
        }
        assert!(last.1 < -DEAD_ZONE, "{last:?}");
        // The file's lines.
        let mut back = MOUSE_DEFAULT;
        read_mouse("MOUSE_STICK=0\nMOUSE_SENSITIVITY=2.5\nMOUSE_INVERT=1\nMOUSE_SENSITIVITY=999\n", &mut back);
        assert_eq!(back, Mouse { stick: false, sensitivity: 2.5, invert: true });
    }

    #[test]
    fn every_key_has_a_name() {
        for vk in 1..=0xFE_u16 {
            assert!(!key_name(vk).is_empty(), "{vk:#x}");
        }
        assert_eq!(key_name(0xA0), "Maj gauche");
        assert_eq!(key_name(0x70), "F1");
    }
}

#[cfg(all(test, windows))]
mod placed_tests {
    /// On this layout, the US letters' places: what the layout in use puts there (on an AZERTY keyboard
    /// W A S D are Z Q S D). Shown, not asserted on other PCs' layouts: only that letters map to keys.
    #[test]
    fn the_defaults_follow_the_keys_places() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, MAPVK_VSC_TO_VK, MapVirtualKeyExW};
        // SAFETY: plain translations with this thread's layout.
        let w = unsafe { MapVirtualKeyExW(0x11, MAPVK_VSC_TO_VK, GetKeyboardLayout(0)) };
        let layout = unsafe { GetKeyboardLayout(0) } as usize & 0xFFFF;
        eprintln!("the key left of E is {:?} here (layout {layout:04x})", char::from_u32(w));
        if layout == 0x040C {
            assert_eq!(w, u32::from(b'Z'));
            let q = unsafe { MapVirtualKeyExW(0x1E, MAPVK_VSC_TO_VK, GetKeyboardLayout(0)) };
            assert_eq!(q, u32::from(b'Q'));
        }
        assert!(w != 0);
    }
}
