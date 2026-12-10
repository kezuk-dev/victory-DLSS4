//! The F1 settings menu. F1 shows and hides it while our window has the
//! focus; Up/Down pick a setting, Left/Right change it, Enter runs the line
//! picked (save, save and restart, reset, close), Esc closes. While it is
//! shown the title sees no keyboard (`crate::SETTINGS_MENU_OPEN`, read by the
//! input module); a pad still works.
//!
//! The settings are read once at start, so a change is saved to the file
//! `VICTORY_MENU_FILE` names (`scripts\play-foxhound.ps1` sets it to
//! `victory-settings.txt` in the repository's folder and applies it at every
//! start) and takes effect at the next start; "SAVE AND RESTART" starts the
//! launcher again (`VICTORY_MENU_PLAY`, with `VICTORY_MENU_ARGS`) and ends
//! this run. The `VICTORY_MENU_...` settings are the launcher's own choices
//! (DLSS mode, frame generation, frame rate, console, picture size), which it
//! turns into the layer's switches; the others are the switches themselves.
//!
//! In every build, as the stats panel is. Drawn as
//! that panel is: white text on a black box, copied onto the swap chain's
//! buffer, in the middle of the picture.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_DOWN, VK_ESCAPE, VK_F1, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::font::{colours, glyph};
use super::hud::{self, Align, Canvas, Face, Fonts, Hud, Slot, font, theme};
use super::{Host, HostList, transition};

const GLYPH: (u32, u32) = (5, 7);
const CELL: (u32, u32) = (6, 9);
const COLUMNS: u32 = 60;
/// Lines of the box: a title, a help line, a blank, the settings shown, a
/// blank and a note.
const ROWS: usize = 20;
const LINES: u32 = ROWS as u32 + 5;
const RIM: u32 = 4;
const UPLOADS: usize = 4;

/// A setting: the variable, its name in the menu, the values it takes
/// (`""`: not set, the build's own default), and whether a change applies at once.
struct Item {
    var: &'static str,
    label: &'static str,
    values: &'static [(&'static str, &'static str)],
    live: bool,
}

const ON_UNSET: &[(&str, &str)] = &[("1", "ON"), ("", "OFF")];
const UNSET_ON: &[(&str, &str)] = &[("", "OFF"), ("1", "ON")];
const STAGES: &[(&str, &str)] = &[("2", "2"), ("1", "1"), ("0", "0 OFF")];

/// The first value of each is what the launcher starts with.
#[rustfmt::skip]
const ITEMS: &[Item] = &[
    // The launcher's own choices.
    Item { var: "VICTORY_MENU_DLSS", label: "DLSS", values: &[("quality", "QUALITY"), ("balanced", "BALANCED"), ("performance", "PERFORMANCE"), ("dlaa", "DLAA (NATIVE)"), ("off", "OFF")], live: false },
    Item { var: "VICTORY_MENU_FRAMEGEN", label: "FRAME GENERATION", values: &[("0", "OFF"), ("2", "2X"), ("3", "3X"), ("4", "4X"), ("5", "5X"), ("6", "6X (MOST)")], live: false },
    Item { var: "VICTORY_MENU_FPS", label: "FRAME RATE CAP", values: &[("1000", "NONE"), ("120", "120"), ("60", "60"), ("30", "30 (THE GAME)")], live: false },
    Item { var: "VICTORY_FPS_LINE", label: "FPS AT THE TOP", values: &[("1", "ON"), ("0", "OFF")], live: true },
    Item { var: "VICTORY_PANEL", label: "STATS PANEL (F3)", values: &[("0", "OFF"), ("1", "ON")], live: true },
    Item { var: "VICTORY_FULLSCREEN", label: "FULLSCREEN (NO BORDER)", values: UNSET_ON, live: false },
    Item { var: "VICTORY_MOUSE_CAPTURE", label: "MOUSE CAPTURE", values: UNSET_ON, live: false },
    Item { var: "VICTORY_KBM_GTA", label: "GTA PC KEYS (SHIFT, SPACE, F...)", values: UNSET_ON, live: false },
    Item { var: "VICTORY_IME_ENGLISH", label: "ENGLISH KEYBOARD", values: UNSET_ON, live: false },
    Item { var: "VICTORY_MENU_CONSOLE", label: "CONSOLE", values: &[("series-x", "SERIES X"), ("series-s", "SERIES S (FASTER)")], live: false },
    Item { var: "VICTORY_MENU_RES", label: "SERIES X PICTURE", values: &[("1080", "1920X1080 (1080P, MOST)")], live: false },
    // The layer's switches.
    Item { var: "VICTORY_PRECOMPILED", label: "PRECOMPILED SHADERS", values: &[("", "OFF (CORRECT PICTURE)"), ("compute", "COMPUTE ONLY (TEST)"), ("1", "ALL (TEST: WASHED OUT)")], live: false },
    Item { var: "VICTORY_MIP_BIAS", label: "TEXTURE DETAIL (DLSS)", values: &[("auto", "FULL (AS NATIVE)"), ("", "AS THE GAME ASKS")], live: false },
    Item { var: "VICTORY_ANISOTROPY", label: "TEXTURE FILTERING", values: &[("16", "16X ANISOTROPIC"), ("8", "8X ANISOTROPIC"), ("", "AS THE GAME ASKS")], live: false },
    Item { var: "VICTORY_DLSS_PRESET", label: "DLSS MODEL", values: &[("", "DEFAULT"), ("k", "K"), ("j", "J"), ("m", "M"), ("l", "L")], live: false },
    Item { var: "VICTORY_AMBIENT", label: "LIGHT ESTIMATE", values: &[("0.8", "0.8"), ("1", "1"), ("0.5", "0.5"), ("", "OFF")], live: false },
    Item { var: "VICTORY_AMBIENT_SPECULAR", label: "REFLECTION ESTIMATE", values: ON_UNSET, live: false },
    Item { var: "VICTORY_AMBIENT_AIR", label: "FOG CAP", values: &[("1.5", "1.5"), ("1", "1"), ("2", "2"), ("", "NONE")], live: false },
    Item { var: "VICTORY_BVH_BUILDER", label: "RAY TRACING (SLOW, BROKEN)", values: UNSET_ON, live: false },
    Item { var: "VICTORY_WATER_LIGHT", label: "WATER LIGHT", values: &[("", "OFF (NO DARK BLOCKS)"), ("1", "ON (GREEN, DARK BLOCKS)")], live: false },
    Item { var: "VICTORY_LEAVE_OUT", label: "HEAT HAZE AND DECAL DEFRAG", values: &[("02384a60fda6f2d0,731a39171b568298", "LEFT OUT"), ("", "RUN (SLOWER, SMEARS)")], live: false },
    Item { var: "VICTORY_EARLY_DEPTH", label: "EARLY DEPTH TEST", values: ON_UNSET, live: false },
    Item { var: "VICTORY_WC_NO_BACK", label: "SKIP BIG COPY-BACKS", values: ON_UNSET, live: false },
    Item { var: "VICTORY_SOFT_VIEWS", label: "SOFT VIEWS (NO CUT FREEZES)", values: &[("copies", "ON"), ("", "OFF")], live: false },
    Item { var: "VICTORY_TEXTURE_NO_WAIT", label: "TEXTURE NO WAIT", values: ON_UNSET, live: false },
    Item { var: "VICTORY_RELAY", label: "RELAY (SPEED, TRIANGLES)", values: STAGES, live: false },
    Item { var: "VICTORY_CARD_STEPS", label: "CARD STEPS", values: STAGES, live: false },
    Item { var: "VICTORY_INDIRECT_BATCH", label: "INDIRECT BATCH", values: STAGES, live: false },
    Item { var: "VICTORY_CARD_BUFFERS_MIN_KB", label: "CARD COMPARES FROM (KB)", values: &[("64", "64"), ("1024", "1024")], live: false },
    Item { var: "VICTORY_PORT_CONSTANTS", label: "CONSTANTS HEAP IN PLACE", values: UNSET_ON, live: false },
];
/// The lines after the settings.
const ACTIONS: [&str; 4] = ["SAVE AND RESTART NOW", "SAVE FOR NEXT START", "RESET ALL TO PLAY DEFAULTS", "CLOSE"];

fn get(var: &str) -> String {
    std::env::var(var).unwrap_or_default()
}

/// Whether a change of `item` shows at once. Frame generation does when this run started with
/// it ready (the launcher asks for that whenever Streamline is there).
fn live(item: &Item) -> bool {
    item.live || (item.var == "VICTORY_MENU_FRAMEGEN" && crate::streamline::framegen_live())
}

/// Whether the frame-rate line is shown at the top while the menu is closed
/// (`VICTORY_FPS_LINE=0`: not; the menu changes it).
fn fps_line_on() -> &'static AtomicBool {
    static ON: OnceLock<AtomicBool> = OnceLock::new();
    ON.get_or_init(|| AtomicBool::new(std::env::var_os("VICTORY_FPS_LINE").is_none_or(|v| v != "0")))
}

/// That line: the frames rendered a second and, while frame generation shows more, those shown.
fn fps_line() -> Option<String> {
    let (fps, per) = fps_now()?;
    Some(match per {
        1 => format!("FPS: {fps:.1}"),
        per => format!("FPS: {fps:.1}  FG: {:.1}", fps * f64::from(per)),
    })
}

/// The frames rendered a second and how many are shown for each, when the line is to be shown.
fn fps_now() -> Option<(f64, u32)> {
    if !fps_line_on().load(Ordering::Relaxed) {
        return None;
    }
    // The stats panel has that corner (F3), and says the same; the keys menu covers it.
    if super::panel::shown().load(Ordering::Relaxed) || crate::KEYS_MENU_OPEN.load(Ordering::Relaxed) {
        return None;
    }
    let fps = f64::from(super::METER_FPS_TENTHS.load(Ordering::Relaxed)) / 10.0;
    (fps > 0.0).then(|| (fps, crate::streamline::shown_per_frame().max(1)))
}

/// A number the French way (a comma), with `decimals` after it.
pub(super) fn fr(x: f64, decimals: usize) -> String {
    format!("{x:.decimals$}").replace('.', ",")
}

/// An item's name in the pause menu's look.
fn label_fr(item: &Item) -> &'static str {
    match item.var {
        "VICTORY_MENU_DLSS" => "DLSS",
        "VICTORY_MENU_FRAMEGEN" => "Génération d'images",
        "VICTORY_MENU_FPS" => "Limite d'images par seconde",
        "VICTORY_FPS_LINE" => "Images par seconde en haut",
        "VICTORY_PANEL" => "Statistiques (F3)",
        "VICTORY_FULLSCREEN" => "Plein écran sans bordure",
        "VICTORY_MOUSE_CAPTURE" => "Souris capturée",
        "VICTORY_KBM_GTA" => "Touches GTA PC (menu F2)",
        "VICTORY_IME_ENGLISH" => "Clavier anglais pour le jeu",
        "VICTORY_MENU_CONSOLE" => "Console",
        "VICTORY_MENU_RES" => "Image en Series X",
        "VICTORY_PRECOMPILED" => "Shaders précompilés",
        "VICTORY_MIP_BIAS" => "Détail des textures (DLSS)",
        "VICTORY_ANISOTROPY" => "Filtrage des textures",
        "VICTORY_DLSS_PRESET" => "Modèle du DLSS",
        "VICTORY_AMBIENT" => "Estimation de la lumière",
        "VICTORY_AMBIENT_SPECULAR" => "Estimation des reflets",
        "VICTORY_AMBIENT_AIR" => "Limite du brouillard",
        "VICTORY_BVH_BUILDER" => "Ray tracing (lent, cassé)",
        "VICTORY_WATER_LIGHT" => "Lumière de l'eau",
        "VICTORY_LEAVE_OUT" => "Brume de chaleur et décals",
        "VICTORY_EARLY_DEPTH" => "Test de profondeur précoce",
        "VICTORY_WC_NO_BACK" => "Sauter les grosses recopies",
        "VICTORY_SOFT_VIEWS" => "Vues souples (coupes sans gel)",
        "VICTORY_TEXTURE_NO_WAIT" => "Textures sans attente",
        "VICTORY_RELAY" => "Relais (vitesse, triangles)",
        "VICTORY_CARD_STEPS" => "Étapes sur la carte",
        "VICTORY_INDIRECT_BATCH" => "Lots indirects",
        "VICTORY_CARD_BUFFERS_MIN_KB" => "Comparaisons sur la carte dès (Ko)",
        "VICTORY_PORT_CONSTANTS" => "Tas de constantes en place",
        _ => item.label,
    }
}

/// A value's words in French.
fn value_fr(shown: &str) -> String {
    let fixed = match shown {
        "ON" => "Oui",
        "OFF" => "Non",
        "QUALITY" => "Qualité",
        "BALANCED" => "Équilibré",
        "PERFORMANCE" => "Performance",
        "DLAA (NATIVE)" => "DLAA (natif)",
        "NONE" => "Aucune",
        "30 (THE GAME)" => "30 (celle du jeu)",
        "6X (MOST)" => "6x (le plus)",
        "SERIES X" => "Series X",
        "SERIES S (FASTER)" => "Series S (plus rapide)",
        "1920X1080 (1080P, MOST)" => "1920x1080 (le plus)",
        "OFF (CORRECT PICTURE)" => "Non (image juste)",
        "COMPUTE ONLY (TEST)" => "Calcul seul (essai)",
        "ALL (TEST: WASHED OUT)" => "Tous (essai : délavé)",
        "FULL (AS NATIVE)" => "Complet (comme natif)",
        "AS THE GAME ASKS" => "Comme le jeu le demande",
        "16X ANISOTROPIC" => "Anisotrope 16x",
        "8X ANISOTROPIC" => "Anisotrope 8x",
        "DEFAULT" => "Par défaut",
        "OFF (NO DARK BLOCKS)" => "Non (sans blocs sombres)",
        "ON (GREEN, DARK BLOCKS)" => "Oui (vert, blocs sombres)",
        "LEFT OUT" => "Retirées",
        "RUN (SLOWER, SMEARS)" => "Gardées (plus lent)",
        "0 OFF" => "0 (non)",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_owned();
    }
    // "2X" and the like: a small x.
    match shown.strip_suffix('X') {
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => format!("{n}x"),
        _ => shown.to_owned(),
    }
}

/// The menu's notes in French.
fn note_fr(note: &str) -> &str {
    match note {
        "NO SETTINGS FILE: START WITH VICTORY PLAY" => "Pas de fichier de réglages : lance le jeu par le lanceur.",
        "SAVED. APPLIES AT THE NEXT START" => "Enregistré. Compte au prochain lancement.",
        "COULD NOT SAVE THE SETTINGS FILE" => "Le fichier de réglages n'a pas pu être écrit.",
        "SAVED. START THE LAUNCHER AGAIN YOURSELF" => "Enregistré. Relance le jeu toi-même.",
        "SAVED, BUT THE RESTART FAILED" => "Enregistré, mais la relance a échoué.",
        "RESET. PLAY DEFAULTS AT THE NEXT START" => "Remis à zéro : les réglages du lanceur au prochain lancement.",
        other => other,
    }
}

/// The frame-rate line in the pause menu's look: a slate pill with the logo's pink at its left, the frames
/// rendered a second and, with frame generation, those shown. As wide as the longest it can be, so that
/// its texture is made once.
fn fps_picture(fonts: &mut Fonts, k: f32, (fps, per): (f64, u32)) -> Canvas {
    let mut c = Canvas::new((520.0 * k) as u32, (46.0 * k) as u32);
    let big = font(Face::Narrow, 26.0 * k, 400);
    let small = font(Face::Ui, 17.0 * k, 400);
    let main = format!("{} FPS", fr(fps, 1));
    let extra = (per > 1).then(|| format!("{} affichées · génération {per}x", fr(fps * f64::from(per), 1)));
    let (mw, mh) = fonts.measure(&main, big);
    let ew = extra.as_ref().map_or(0.0, |e| fonts.measure(e, small).0 + 18.0 * k);
    let h = 40.0 * k;
    c.rect(0.0, 0.0, (mw + ew + 34.0 * k).min(c.w as f32), h, 8.0 * k, theme::PANEL.alpha(0.92));
    c.rect(0.0, 0.0, 5.0 * k, h, 2.5 * k, theme::ACCENT);
    c.text(fonts, 18.0 * k, (h - mh) / 2.0, &main, big, theme::TEXT, Align::Left);
    if let Some(e) = extra {
        let (_, eh) = fonts.measure(&e, small);
        c.text(fonts, 18.0 * k + mw + 16.0 * k, (h - eh) / 2.0, &e, small, theme::DIM, Align::Left);
    }
    c
}

/// The width of the side panel, in pixels of a 1080-line picture.
pub(super) const PANEL_W: f32 = 700.0;

const ACTIONS_FR: [&str; 4] = ["Enregistrer et relancer maintenant", "Enregistrer pour le prochain lancement", "Tout remettre par défaut", "Fermer"];

/// The index of `value` among the item's values (an unknown value: shown as
/// itself, at the end).
fn index_of(item: &Item, value: &str) -> Option<usize> {
    item.values.iter().position(|(v, _)| *v == value)
}

/// Keys pressed, gathered on a thread of their own every 10 ms: a frame
/// lasts 50 ms and more, and a short press would fall between two frames.
fn keys() -> &'static Mutex<Vec<u16>> {
    static KEYS: OnceLock<Mutex<Vec<u16>>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let _ = std::thread::Builder::new().name("settings menu keys".into()).spawn(|| {
            const WATCHED: [u16; 7] = [VK_F1, VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_RETURN, VK_ESCAPE];
            let mut was = [false; WATCHED.len()];
            loop {
                std::thread::sleep(Duration::from_millis(10));
                let mut process = 0;
                // SAFETY: plain queries; room for the answer.
                unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
                let ours = process == std::process::id();
                for (i, &vk) in WATCHED.iter().enumerate() {
                    // SAFETY: a plain query.
                    let down = ours && unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
                    if down && !was[i] {
                        keys().lock().unwrap_or_else(|e| e.into_inner()).push(vk);
                    }
                    was[i] = down;
                }
            }
        });
        Mutex::new(Vec::new())
    })
}

/// The box's size in pixels.
const fn size(scale: u32) -> (u32, u32) {
    ((COLUMNS * CELL.0 + 2 * RIM) * scale, (LINES * CELL.1 + 2 * RIM) * scale)
}

fn lit(lines: &[String], x: u32, y: u32) -> bool {
    let (Some(x), Some(y)) = (x.checked_sub(RIM), y.checked_sub(RIM)) else {
        return false;
    };
    if x % CELL.0 >= GLYPH.0 || y % CELL.1 >= GLYPH.1 || x / CELL.0 >= COLUMNS {
        return false;
    }
    let Some(&c) = lines.get((y / CELL.1) as usize).and_then(|l| l.as_bytes().get((x / CELL.0) as usize)) else {
        return false;
    };
    (glyph(c.to_ascii_uppercase())[(y % CELL.1) as usize] >> (GLYPH.0 - 1 - x % CELL.0)) & 1 != 0
}

fn painted(lines: &[String], scale: u32, colours: [&[u8]; 2], pitch: usize) -> Vec<u8> {
    let (width, height) = size(scale);
    let bytes = colours[0].len();
    let mut out = vec![0; pitch * height as usize];
    for y in 0..height / scale {
        let top = pitch * (y * scale) as usize;
        for x in 0..width / scale {
            let colour = colours[usize::from(lit(lines, x, y))];
            for i in 0..scale {
                let at = top + (x * scale + i) as usize * bytes;
                out[at..at + bytes].copy_from_slice(colour);
            }
        }
        for i in 1..scale as usize {
            out.copy_within(top..top + pitch, top + i * pitch);
        }
    }
    out
}

struct Buffers {
    format: DXGI_FORMAT,
    scale: u32,
    pitch: u32,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    card: ID3D12Resource,
    turn: usize,
    fresh: bool,
    /// The card's buffer was copied into before (it is in the copy-source state;
    /// at first it is in the common state, promoted by the first copy).
    used: bool,
}

// SAFETY: free-threaded resources, and memory only written under the presenter's lock.
unsafe impl Send for Buffers {}

impl Buffers {
    fn new(host: &Host, format: DXGI_FORMAT, scale: u32) -> Option<Buffers> {
        let (width, height) = size(scale);
        let pitch = (width * colours(format)?[0].len() as u32).next_multiple_of(256);
        let bytes = u64::from(pitch) * u64::from(height);
        let uploads = (0..UPLOADS).map(|_| host.upload_buffer(bytes)).collect::<Option<Vec<_>>>()?;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut card: Option<ID3D12Resource> = None;
        // SAFETY: plain creation of a buffer.
        unsafe {
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut card)
                .ok()?;
        }
        Some(Buffers { format, scale, pitch, uploads, card: card?, turn: 0, fresh: false, used: false })
    }

    fn write(&mut self, lines: &[String]) {
        let Some(colours) = colours(self.format) else { return };
        let picture = painted(lines, self.scale, colours, self.pitch as usize);
        self.turn = (self.turn + 1) % UPLOADS;
        // SAFETY: a mapped upload buffer of the picture's size, which the card read frames ago.
        unsafe { std::ptr::copy_nonoverlapping(picture.as_ptr(), self.uploads[self.turn].1, picture.len()) };
        self.fresh = true;
    }
}

/// The menu of a presenter.
pub(super) struct Menu {
    /// The values chosen, by item (as at start until changed).
    values: Vec<String>,
    /// The values at start.
    started: Vec<String>,
    /// The line picked: an item, or an action after them.
    at: usize,
    note: String,
    changed: bool,
    /// What the buffer holds: the frame-rate line, or (none) the menu's lines.
    painted: Option<String>,
    buffers: Option<Buffers>,
    failed: bool,
    /// The frame-rate line drawn in the pause menu's look, and whether the menu was open at the last paint.
    fancy_fps: Option<(f64, u32)>,
    fancy_open: bool,
}

impl Menu {
    pub(super) fn new() -> Menu {
        // Start the key thread now: F1 must be seen while the menu is closed.
        let _ = keys();
        // `VICTORY_MENU_OPEN=1`: shown from the start (to look at it in a run nobody presses keys in).
        if std::env::var_os("VICTORY_MENU_OPEN").is_some_and(|v| v == "1") {
            crate::SETTINGS_MENU_OPEN.store(true, Ordering::Relaxed);
        }
        let values: Vec<String> = ITEMS.iter().map(|i| get(i.var)).collect();
        Menu { started: values.clone(), values, at: 0, note: String::new(), changed: true, painted: None, buffers: None, failed: false, fancy_fps: None, fancy_open: false }
    }

    fn open() -> bool {
        crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed)
    }

    fn lines(&self) -> Vec<String> {
        let total = ITEMS.len() + ACTIONS.len();
        let first = self.at.saturating_sub(ROWS / 2).min(total.saturating_sub(ROWS));
        let mut out = vec![
            "SETTINGS                       F1 OR ESC CLOSES".to_owned(),
            "UP/DOWN PICK  LEFT/RIGHT CHANGE  ENTER DOES IT".to_owned(),
            String::new(),
        ];
        for row in first..(first + ROWS).min(total) {
            let cursor = if row == self.at { '>' } else { ' ' };
            let line = if let Some(item) = ITEMS.get(row) {
                let value = &self.values[row];
                let shown = index_of(item, value).map_or(value.to_ascii_uppercase(), |i| item.values[i].1.to_owned());
                let mark = if *value != self.started[row] { if live(item) { " *LIVE" } else { " *" } } else if live(item) { " LIVE" } else { "" };
                format!("{cursor} {:<27} < {shown} >{mark}", item.label)
            } else {
                format!("{cursor} {}", ACTIONS[row - ITEMS.len()])
            };
            out.push(line.chars().take(COLUMNS as usize).collect());
        }
        while out.len() < 3 + ROWS {
            out.push(String::new());
        }
        out.push(String::new());
        out.push(if self.note.is_empty() { "* = CHANGED: APPLIES AT THE NEXT START UNLESS LIVE".to_owned() } else { self.note.clone() });
        out
    }

    /// Changes item `i` by `step` (+1 / -1) through its values.
    fn change(&mut self, i: usize, step: isize) {
        let item = &ITEMS[i];
        let n = item.values.len() as isize;
        let now = index_of(item, &self.values[i]).map_or(-1, |x| x as isize);
        let next = if now < 0 { if step > 0 { 0 } else { n - 1 } } else { (now + step).rem_euclid(n) };
        self.values[i] = item.values[next as usize].0.to_owned();
        if live(item) {
            self.apply_live(i);
        }
        self.note.clear();
    }

    /// A setting the build reads at each use: changed in this run's environment at once.
    fn apply_live(&self, i: usize) {
        let (var, value) = (ITEMS[i].var, &self.values[i]);
        // SAFETY: the variables changed here are read by this build with
        // std::env::var at each use; Windows' environment block is locked by
        // the process heap's routines, and std holds its own lock.
        unsafe {
            if value.is_empty() {
                std::env::remove_var(var);
            } else {
                std::env::set_var(var, value);
            }
        }
        match var {
            // Off (0) or the frames shown for each one rendered, from the next present on.
            "VICTORY_MENU_FRAMEGEN" => crate::streamline::set_framegen(value.parse().unwrap_or(0)),
            "VICTORY_FPS_LINE" => fps_line_on().store(value != "0", Ordering::Relaxed),
            "VICTORY_PANEL" => super::panel::shown().store(value == "1", Ordering::Relaxed),
            _ => {}
        }
    }

    /// Writes the changed values over those in the settings file.
    fn save(&mut self) -> bool {
        let Some(path) = std::env::var_os("VICTORY_MENU_FILE") else {
            self.note = "NO SETTINGS FILE: START WITH VICTORY PLAY".to_owned();
            return false;
        };
        let mut kept: Vec<(String, String)> = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned())))
            .filter(|(k, _)| k.starts_with("VICTORY_"))
            .collect();
        for (i, item) in ITEMS.iter().enumerate() {
            if self.values[i] == self.started[i] {
                continue;
            }
            kept.retain(|(k, _)| k != item.var);
            kept.push((item.var.to_owned(), self.values[i].clone()));
        }
        let mut text = String::from("# Saved by the F1 menu; applied over the play settings at every start (an empty value: unset).\r\n");
        for (k, v) in &kept {
            text.push_str(&format!("{k}={v}\r\n"));
        }
        match std::fs::write(&path, text) {
            Ok(()) => {
                tracing::info!(path = %std::path::Path::new(&path).display(), "settings menu: saved");
                self.started = self.values.clone();
                self.note = "SAVED. APPLIES AT THE NEXT START".to_owned();
                true
            }
            Err(e) => {
                tracing::warn!(error = %e, "settings menu: not saved");
                self.note = "COULD NOT SAVE THE SETTINGS FILE".to_owned();
                false
            }
        }
    }

    /// Starts the launcher again in a new console, a few seconds on, and ends this run.
    fn restart(&mut self) {
        use std::os::windows::process::CommandExt;
        // Started by the launcher (Vyron.exe): it starts the game again itself when this run ends, with
        // its loading screen, no console of ours. The file it named says so.
        if let Some(marker) = std::env::var_os("VICTORY_LAUNCHER_RESTART") {
            match std::fs::write(&marker, get("VICTORY_MENU_ARGS")) {
                Ok(()) => {
                    tracing::info!(marker = %std::path::Path::new(&marker).display(), "settings menu: the launcher starts the game again");
                    // SAFETY: this process, with nothing of its own left to save (as below).
                    unsafe {
                        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
                        TerminateProcess(GetCurrentProcess(), 0);
                    }
                    std::process::exit(0);
                }
                Err(e) => tracing::warn!(error = %e, "settings menu: the launcher's restart file not written; a console starts it"),
            }
        }
        let Some(play) = std::env::var_os("VICTORY_MENU_PLAY") else {
            self.note = "SAVED. START THE LAUNCHER AGAIN YOURSELF".to_owned();
            return;
        };
        let play = play.to_string_lossy().replace('\'', "''");
        let args = get("VICTORY_MENU_ARGS");
        let command = format!("Start-Sleep 3; & '{play}' {args}");
        const CREATE_NEW_CONSOLE: u32 = 0x10;
        match std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &command])
            .creation_flags(CREATE_NEW_CONSOLE)
            .spawn()
        {
            Ok(_) => {
                tracing::info!(command, "settings menu: restarting");
                // Ended at once: std::process::exit runs the DLLs' unloading, which with
                // Streamline loaded did not come back (a windowless leftover process).
                // SAFETY: this process, with nothing of its own left to save.
                unsafe {
                    use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
                    TerminateProcess(GetCurrentProcess(), 0);
                }
                std::process::exit(0);
            }
            Err(e) => {
                tracing::warn!(error = %e, "settings menu: restart failed");
                self.note = "SAVED, BUT THE RESTART FAILED".to_owned();
            }
        }
    }

    /// Removes the settings file: the launcher's own settings at the next start.
    fn reset(&mut self) {
        if let Some(path) = std::env::var_os("VICTORY_MENU_FILE") {
            let _ = std::fs::remove_file(path);
        }
        self.note = "RESET. PLAY DEFAULTS AT THE NEXT START".to_owned();
    }

    /// A frame was presented: the keys pressed since the last one.
    pub(super) fn frame(&mut self) {
        let pressed = std::mem::take(&mut *keys().lock().unwrap_or_else(|e| e.into_inner()));
        if pressed.is_empty() {
            return;
        }
        let total = ITEMS.len() + ACTIONS.len();
        for vk in pressed {
            let open = Self::open();
            if vk == VK_F1 || (open && vk == VK_ESCAPE) {
                crate::SETTINGS_MENU_OPEN.store(!open && vk == VK_F1, Ordering::Relaxed);
                self.note.clear();
                self.changed = true;
                continue;
            }
            if !open {
                continue;
            }
            match vk {
                VK_UP => self.at = (self.at + total - 1) % total,
                VK_DOWN => self.at = (self.at + 1) % total,
                VK_LEFT if self.at < ITEMS.len() => self.change(self.at, -1),
                VK_RIGHT if self.at < ITEMS.len() => self.change(self.at, 1),
                VK_RETURN if self.at < ITEMS.len() => self.change(self.at, 1),
                VK_RETURN => match self.at - ITEMS.len() {
                    0 => {
                        if self.save() {
                            self.restart();
                        }
                    }
                    1 => {
                        self.save();
                    }
                    2 => self.reset(),
                    _ => crate::SETTINGS_MENU_OPEN.store(false, Ordering::Relaxed),
                },
                _ => {}
            }
            self.changed = true;
        }
    }

    /// Puts the menu (open) or the frame-rate line (closed) on the picture this frame, in the pause
    /// menu's look ([`super::hud`]).
    pub(super) fn paint(&mut self, hud: &mut Hud, host: &Host, (width, height): (u32, u32)) {
        let open = Self::open();
        let k = hud::scale(height);
        if std::mem::replace(&mut self.fancy_open, open) != open {
            self.changed = true;
        }
        // `VICTORY_HUD_RAMP=1`: eleven opaque greys, 0 to 1, and red, green and blue at 0.5, to measure what the
        // picture's way to the screen does to a stored value.
        if std::env::var_os("VICTORY_HUD_RAMP").is_some_and(|v| v == "1") {
            if !hud.keep(Slot::Fps, (100, 100)) {
                let mut c = Canvas::new(1400, 100);
                for i in 0..14 {
                    let colour = match i {
                        0..=10 => hud::Colour([i as f32 / 10.0, i as f32 / 10.0, i as f32 / 10.0, 1.0]),
                        11 => hud::Colour([0.5, 0.0, 0.0, 1.0]),
                        12 => hud::Colour([0.0, 0.5, 0.0, 1.0]),
                        _ => hud::Colour([0.0, 0.0, 0.5, 1.0]),
                    };
                    c.rect(i as f32 * 100.0, 0.0, 100.0, 100.0, 0.0, colour);
                }
                hud.put(host, Slot::Fps, &c, (100, 100));
            }
            return;
        }
        if !open {
            let Some(now) = fps_now() else { return };
            let at = ((14.0 * k) as i32, (14.0 * k) as i32);
            if self.fancy_fps == Some(now) && hud.keep(Slot::Fps, at) {
                return;
            }
            self.fancy_fps = Some(now);
            let Some(fonts) = hud.fonts.as_mut() else { return };
            let picture = fps_picture(fonts, k, now);
            hud.put(host, Slot::Fps, &picture, at);
            return;
        }
        // The hints at the foot of our side panel (the game puts none there), their right end at its edge.
        let _ = width;
        let hints_at = ((PANEL_W - 1224.0) * k) as i32;
        let hints_at = (hints_at, (height as f32 - 80.0 * k) as i32);
        if !std::mem::take(&mut self.changed) && hud.keep(Slot::Menu, (0, 0)) && hud.keep(Slot::Hints, hints_at) {
            return;
        }
        let Some(fonts) = hud.fonts.as_mut() else { return };
        let picture = self.picture(fonts, k, height);
        let hints = hud::hints(fonts, k, &[("Choisir", &["↑", "↓"]), ("Changer", &["←", "→"]), ("Valider", &["Entrée"]), ("Fermer", &["F1"])]);
        hud.put(host, Slot::Menu, &picture, (0, 0));
        hud.put(host, Slot::Hints, &hints, hints_at);
    }

    /// The side panel of the settings.
    fn picture(&self, fonts: &mut Fonts, k: f32, height: u32) -> Canvas {
        let mut c = Canvas::new((PANEL_W * k) as u32, height);
        let h = height as f32;
        let mut y = hud::side_panel(&mut c, fonts, k, "\u{E713}", "RÉGLAGES", "Point rose : appliqué tout de suite · jaune : au prochain lancement");
        let row = 40.0 * k;
        let bottom = h - 160.0 * k;
        let total = ITEMS.len() + ACTIONS.len();
        let fit = (((bottom - y) / row) as usize).max(4);
        let first = self.at.saturating_sub(fit / 2).min(total.saturating_sub(fit));
        let top = y;
        let label = font(Face::Ui, 19.0 * k, 400);
        let label_picked = font(Face::Ui, 19.0 * k, 600);
        let value = font(Face::Ui, 18.0 * k, 600);
        let right = c.w as f32 - 48.0 * k;
        for i in first..(first + fit).min(total) {
            let picked = i == self.at;
            if i == ITEMS.len() {
                c.rect(40.0 * k, y + 2.0 * k, c.w as f32 - 80.0 * k, k, 0.0, theme::DIM.alpha(0.35));
            }
            if picked {
                hud::picked_bar(&mut c, k, y + 3.0 * k, row - 6.0 * k);
            }
            let ink = if picked { theme::ON_BAR } else { theme::TEXT };
            let mid = y + row / 2.0;
            let (what, f) = match ITEMS.get(i) {
                Some(item) => (label_fr(item), if picked { label_picked } else { label }),
                None => (ACTIONS_FR[i - ITEMS.len()], if picked { label_picked } else { label }),
            };
            let (_, th) = fonts.measure(what, f);
            c.text(fonts, 44.0 * k, mid - th / 2.0, what, f, ink, Align::Left);
            if let Some(item) = ITEMS.get(i) {
                let v = &self.values[i];
                let words = index_of(item, v).map_or_else(|| v.clone(), |n| value_fr(item.values[n].1));
                let words = if words.is_empty() { "Par défaut".to_owned() } else { words };
                let shown = format!("‹  {words}  ›");
                let (_, vh) = fonts.measure(&shown, value);
                let changed = *v != self.started[i];
                let x = if changed {
                    let dot = if live(item) { theme::ACCENT } else { theme::WARN };
                    c.rect(right - 10.0 * k, mid - 5.0 * k, 10.0 * k, 10.0 * k, 5.0 * k, dot);
                    right - 20.0 * k
                } else {
                    right
                };
                c.text(fonts, x, mid - vh / 2.0, &shown, value, if picked { theme::ON_BAR } else { theme::TEXT }, Align::Right);
            }
            y += row;
        }
        hud::scroll_bar(&mut c, k, top, bottom, first, fit, total);
        let note = if self.note.is_empty() { "Enregistré dans victory-settings.txt." } else { note_fr(&self.note) };
        c.text(fonts, 40.0 * k, h - 140.0 * k, note, font(Face::Ui, 18.0 * k, 600), theme::ACCENT, Align::Left);
        c
    }

    /// Records the copy of the box onto `back` (in the copy-destination state).
    pub(super) fn draw(&mut self, host: &Host, list: &HostList, back: &ID3D12Resource, (width, height): (u32, u32), format: DXGI_FORMAT) {
        if self.failed {
            return;
        }
        // Closed: the frame-rate line in the top left corner, if it is wanted and there is a rate.
        let open = Self::open();
        let line = if open { None } else { fps_line() };
        if !open && line.is_none() {
            return;
        }
        // Our own copies are not part of a recorded frame (the recorder is in diagnostics builds).
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        let scale = (height / 540).max(1);
        if self.buffers.as_ref().is_none_or(|b| (b.format, b.scale) != (format, scale)) {
            std::mem::forget(self.buffers.take());
            self.buffers = Buffers::new(host, format, scale);
            self.failed = self.buffers.is_none();
            self.changed = true;
        }
        if self.painted != line {
            self.painted = line.clone();
            self.changed = true;
        }
        let lines = if self.changed { Some(line.as_ref().map_or_else(|| self.lines(), |l| vec![l.clone()])) } else { None };
        let Some(buffers) = &mut self.buffers else { return };
        if let Some(lines) = lines {
            self.changed = false;
            buffers.write(&lines);
        }
        // The whole box in the middle, or of it the first line's part in the corner.
        let (w, h) = match &line {
            Some(l) => ((l.len() as u32 * CELL.0 + 2 * RIM) * scale, (CELL.1 + 2 * RIM) * scale),
            None => size(scale),
        };
        let (w, h) = (w.min(width), h.min(height));
        let (x, y) = if line.is_some() { (0, 0) } else { ((width - w) / 2, (height - h) / 2) };
        let list = &list.list;
        // SAFETY: an open list and live resources; the box lies within both.
        unsafe {
            if std::mem::take(&mut buffers.fresh) {
                if std::mem::replace(&mut buffers.used, true) {
                    list.ResourceBarrier(&[transition(&buffers.card, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST)]);
                }
                list.CopyResource(&buffers.card, &buffers.uploads[buffers.turn].0);
                list.ResourceBarrier(&[transition(&buffers.card, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            }
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&buffers.card),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: size(scale).0, Height: size(scale).1, Depth: 1, RowPitch: buffers.pitch },
                    },
                },
            };
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let part = D3D12_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
            list.CopyTextureRegion(&to, x, y, 0, &from, Some(&part));
        }
    }
}

/// The settings menu with line `at` picked, and the frame-rate line, for the pictures of `keys_menu`'s
/// preview test.
#[cfg(test)]
pub(super) fn preview(fonts: &mut Fonts, k: f32, height: u32, at: usize) -> (Canvas, Canvas) {
    let mut menu = Menu::new();
    menu.at = at;
    menu.values[1] = "2".to_owned();
    (menu.picture(fonts, k, height), fps_picture(fonts, k, (23.4, 2)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_fits_and_every_character_has_a_picture() {
        let mut menu = Menu { values: ITEMS.iter().map(|_| String::new()).collect(), started: Vec::new(), at: 0, note: String::new(), changed: false, painted: None, buffers: None, failed: false, fancy_fps: None, fancy_open: false };
        menu.started = menu.values.clone();
        for at in 0..ITEMS.len() + ACTIONS.len() {
            menu.at = at;
            for line in menu.lines() {
                assert!(line.len() <= COLUMNS as usize, "{line}");
                for c in line.bytes() {
                    assert_ne!(glyph(c.to_ascii_uppercase()), glyph(b'#'), "{line}: {}", c as char);
                }
            }
        }
    }

    #[test]
    fn values_cycle_both_ways() {
        let mut menu = Menu { values: ITEMS.iter().map(|i| i.values[0].0.to_owned()).collect(), started: Vec::new(), at: 0, note: String::new(), changed: false, painted: None, buffers: None, failed: false, fancy_fps: None, fancy_open: false };
        menu.started = menu.values.clone();
        let n = ITEMS[0].values.len();
        for _ in 0..n {
            menu.change(0, 1);
        }
        assert_eq!(menu.values[0], ITEMS[0].values[0].0);
        menu.change(0, -1);
        assert_eq!(menu.values[0], ITEMS[0].values[n - 1].0);
    }
}
