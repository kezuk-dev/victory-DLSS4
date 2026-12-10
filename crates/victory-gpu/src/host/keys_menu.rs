//! The keys menu (F2): the keys of the keyboard's stand-in pad with GTA PC keys ([`crate::binds`]),
//! changed while the game runs. F2 shows and hides it while our window has the focus; Up/Down pick an
//! action, Left/Right one of its three keys, Enter waits for the new key (any key or mouse button; Esc
//! gives up), Delete takes the key off; a change counts at once and is written to `victory-binds.txt`.
//! While it is shown the title gets no keyboard nor mouse buttons (`crate::KEYS_MENU_OPEN`), and after it
//! closes none until the keys that closed it are let go (an Esc that closed it does not pause the game).
//! Drawn in the pause menu's look by [`super::hud`]; there is no old-style box of it.

use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F1, VK_F2, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::Host;
use super::hud::{self, Align, Canvas, Face, Fonts, Hud, Slot, font, theme};
use crate::binds::{self, ACTIONS, SLOTS};

/// The mouse's lines, after the actions.
const MOUSE_ROWS: [&str; 3] = ["Souris = joystick de caméra", "Sensibilité de la caméra (souris)", "Inverser haut et bas (souris)"];
/// Lines after those.
const AFTER: [&str; 2] = ["Tout remettre par défaut", "Fermer"];
const TOTAL: usize = ACTIONS.len() + MOUSE_ROWS.len() + AFTER.len();
/// The width of the side panel, in pixels of a 1080-line picture.
const PANEL_W: f32 = 900.0;

/// Which mouse line line `i` is.
fn mouse_row(i: usize) -> Option<usize> {
    i.checked_sub(ACTIONS.len()).filter(|&m| m < MOUSE_ROWS.len())
}

/// A mouse line's value in words.
fn mouse_value(row: usize, m: &binds::Mouse) -> String {
    let yes = |b: bool| if b { "Oui" } else { "Non" }.to_owned();
    match row {
        0 => yes(m.stick),
        1 => super::menu::fr(f64::from(m.sensitivity), 2).trim_end_matches('0').trim_end_matches(',').to_owned(),
        _ => yes(m.invert),
    }
}

fn ours_in_front() -> bool {
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// Keys and mouse buttons newly pressed, gathered every 10 ms on a thread of their own (a frame lasts 40
/// ms and more): all of them, for the key to bind.
fn pressed() -> &'static Mutex<Vec<u16>> {
    static KEYS: OnceLock<Mutex<Vec<u16>>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let _ = std::thread::Builder::new().name("keys menu keys".into()).spawn(|| {
            let mut was = [false; 256];
            loop {
                std::thread::sleep(Duration::from_millis(10));
                let ours = ours_in_front();
                for vk in 1..=0xFE_u16 {
                    // The generic Shift, Ctrl and Alt: their left and right keys are reported.
                    if (0x10..=0x12).contains(&vk) {
                        continue;
                    }
                    // SAFETY: a plain query.
                    let down = ours && unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
                    if down && !was[vk as usize] {
                        pressed().lock().unwrap_or_else(|e| e.into_inner()).push(vk);
                    }
                    was[vk as usize] = down;
                }
            }
        });
        Mutex::new(Vec::new())
    })
}

fn held(vk: u16) -> bool {
    // SAFETY: a plain query.
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}

pub(super) struct KeysMenu {
    shown: bool,
    /// Closed, but the title gets no input until the keys that closed it are up.
    letting_go: bool,
    /// The line picked: an action, or a line after them; and the key of it.
    at: usize,
    slot: usize,
    waiting: bool,
    note: String,
    warn: bool,
    changed: bool,
}

impl KeysMenu {
    pub(super) fn new() -> KeysMenu {
        let _ = pressed();
        let shown = std::env::var_os("VICTORY_KEYS_OPEN").is_some_and(|v| v == "1");
        crate::KEYS_MENU_OPEN.store(shown, Ordering::Relaxed);
        KeysMenu { shown, letting_go: false, at: 0, slot: 0, waiting: false, note: String::new(), warn: false, changed: true }
    }

    fn close(&mut self) {
        self.shown = false;
        self.waiting = false;
        self.letting_go = true;
    }

    /// A frame was presented: the keys pressed since the last one.
    pub(super) fn frame(&mut self) {
        let keys = std::mem::take(&mut *pressed().lock().unwrap_or_else(|e| e.into_inner()));
        if self.letting_go && ![VK_ESCAPE, VK_RETURN, VK_F2].into_iter().any(held) {
            self.letting_go = false;
            if !self.shown {
                crate::KEYS_MENU_OPEN.store(false, Ordering::Relaxed);
            }
        }
        // The F1 menu opened: this one goes.
        if self.shown && crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed) {
            self.close();
            self.letting_go = false;
            crate::KEYS_MENU_OPEN.store(false, Ordering::Relaxed);
        }
        let total = TOTAL;
        for vk in keys {
            if !self.shown {
                if vk == VK_F2 && !crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed) {
                    self.shown = true;
                    self.letting_go = false;
                    self.note.clear();
                    crate::KEYS_MENU_OPEN.store(true, Ordering::Relaxed);
                    self.changed = true;
                }
                continue;
            }
            self.changed = true;
            if self.waiting {
                self.waiting = false;
                if vk == VK_ESCAPE || vk == VK_F2 || vk == VK_F1 {
                    self.say("Rien n'a changé.", false);
                } else {
                    self.bind(vk);
                }
                continue;
            }
            match vk {
                VK_F2 | VK_ESCAPE => self.close(),
                VK_UP => self.at = (self.at + total - 1) % total,
                VK_DOWN => self.at = (self.at + 1) % total,
                VK_LEFT if self.at < ACTIONS.len() => self.slot = (self.slot + SLOTS - 1) % SLOTS,
                VK_RIGHT if self.at < ACTIONS.len() => self.slot = (self.slot + 1) % SLOTS,
                VK_DELETE if self.at < ACTIONS.len() => {
                    let r = binds::set(self.at, self.slot, 0);
                    self.done(r, format!("{} : touche {} retirée.", ACTIONS[self.at].name, self.slot + 1));
                }
                VK_RETURN if self.at < ACTIONS.len() => {
                    self.waiting = true;
                    self.say(&format!("Appuie sur la nouvelle touche de « {} » (Échap : rien ne change).", ACTIONS[self.at].name), false);
                }
                VK_LEFT | VK_RIGHT | VK_RETURN if mouse_row(self.at).is_some() => {
                    self.change_mouse(mouse_row(self.at).unwrap_or(0), if vk == VK_LEFT { -1 } else { 1 });
                }
                VK_RETURN if self.at == ACTIONS.len() + MOUSE_ROWS.len() => {
                    let r = binds::reset();
                    self.done(r, "Toutes les touches et la souris sont revenues à leurs réglages d'origine.".to_owned());
                }
                VK_RETURN => self.close(),
                _ => {}
            }
        }
        if !self.shown && !self.letting_go {
            crate::KEYS_MENU_OPEN.store(false, Ordering::Relaxed);
        }
    }

    /// Changes a mouse line by `step`: on and off, or the next sensitivity.
    fn change_mouse(&mut self, row: usize, step: isize) {
        let mut m = binds::mouse();
        match row {
            0 => m.stick = !m.stick,
            1 => {
                let s = &binds::SENSITIVITIES;
                let now = s.iter().position(|&v| (v - m.sensitivity).abs() < 1e-3).unwrap_or(3) as isize;
                m.sensitivity = s[(now + step).clamp(0, s.len() as isize - 1) as usize];
            }
            _ => m.invert = !m.invert,
        }
        let r = binds::set_mouse(m);
        let text = match row {
            0 if m.stick => "La souris tourne la caméra comme le joystick droit.".to_owned(),
            0 => "La souris n'est plus le joystick : le jeu la lit lui-même, comme avant.".to_owned(),
            1 => format!("Sensibilité de la caméra : {}.", mouse_value(1, &m)),
            _ => format!("Haut et bas {}.", if m.invert { "inversés" } else { "dans le bon sens" }),
        };
        self.done(r, text);
    }

    fn bind(&mut self, vk: u16) {
        let r = binds::set(self.at, self.slot, vk);
        let name = binds::key_name(vk);
        let others: Vec<&str> = binds::users_of(vk, self.at).into_iter().map(|i| ACTIONS[i].name).collect();
        let text = if others.is_empty() {
            format!("{} : {name}. C'est pris en compte tout de suite.", ACTIONS[self.at].name)
        } else {
            format!("{} : {name}, qui sert aussi à : {}.", ACTIONS[self.at].name, others.join(", "))
        };
        let warn = !others.is_empty();
        self.done(r, text);
        self.warn |= warn;
    }

    fn done(&mut self, r: Result<(), String>, text: String) {
        match r {
            Ok(()) => self.say(&text, false),
            Err(e) => self.say(&format!("{text} Non enregistré : {e}."), true),
        }
    }

    fn say(&mut self, text: &str, warn: bool) {
        self.note = text.to_owned();
        self.warn = warn;
    }

    /// Puts the menu on the picture this frame (it is shown).
    pub(super) fn paint(&mut self, hud: &mut Hud, host: &Host, (width, height): (u32, u32)) {
        if !self.shown {
            return;
        }
        let k = hud::scale(height);
        // The hints at the foot of our side panel (the game puts none there), their right end at its edge.
        let _ = width;
        let hints_at = (((PANEL_W - 1224.0) * k) as i32, (height as f32 - 80.0 * k) as i32);
        if !std::mem::take(&mut self.changed) && hud.keep(Slot::Keys, (0, 0)) && hud.keep(Slot::Hints, hints_at) {
            return;
        }
        let Some(fonts) = hud.fonts.as_mut() else { return };
        let picture = self.picture(fonts, k, height);
        let hints: &[(&str, &[&str])] = if self.waiting {
            &[("Annuler", &["Échap"])]
        } else {
            &[("Choisir", &["↑", "↓", "←", "→"]), ("Changer", &["Entrée"]), ("Effacer", &["Suppr"]), ("Fermer", &["F2"])]
        };
        let hint_picture = hud::hints(fonts, k, hints);
        hud.put(host, Slot::Keys, &picture, (0, 0));
        hud.put(host, Slot::Hints, &hint_picture, hints_at);
    }

    fn picture(&self, fonts: &mut Fonts, k: f32, height: u32) -> Canvas {
        let mut c = Canvas::new((PANEL_W * k) as u32, height);
        let h = height as f32;
        let mut y = hud::side_panel(&mut c, fonts, k, "\u{E765}", "TOUCHES", "Clavier et souris · un changement compte tout de suite");
        let gta = std::env::var("VICTORY_KBM_GTA").is_ok_and(|v| matches!(v.trim(), "1" | "true" | "on" | "yes"));
        if !gta {
            c.text(fonts, 40.0 * k, y - 18.0 * k, "Touches GTA PC coupées (menu F1) : ces touches ne servent pas.", font(Face::Ui, 18.0 * k, 600), theme::WARN, Align::Left);
            y += 14.0 * k;
        }
        let columns = [420.0 * k, 580.0 * k, 740.0 * k];
        let cell_w = 148.0 * k;
        let head = font(Face::Narrow, 19.0 * k, 400);
        c.text(fonts, 40.0 * k, y, "ACTION", head, theme::DIM, Align::Left);
        for (i, x) in columns.iter().enumerate() {
            c.text(fonts, x + cell_w / 2.0, y, &format!("TOUCHE {}", i + 1), head, theme::DIM, Align::Centre);
        }
        y += 34.0 * k;
        let row = 34.0 * k;
        let bottom = h - 160.0 * k;
        let total = TOTAL;
        let mouse = binds::mouse();
        let fit = (((bottom - y) / row) as usize).max(4);
        let first = self.at.saturating_sub(fit / 2).min(total.saturating_sub(fit));
        let top = y;
        let keys = binds::current();
        let label = font(Face::Ui, 19.0 * k, 400);
        let label_picked = font(Face::Ui, 19.0 * k, 600);
        let cap = font(Face::Ui, 17.0 * k, 600);
        for i in first..(first + fit).min(total) {
            let picked = i == self.at;
            if i == ACTIONS.len() || i == ACTIONS.len() + MOUSE_ROWS.len() {
                c.rect(40.0 * k, y + 2.0 * k, c.w as f32 - 80.0 * k, k, 0.0, theme::DIM.alpha(0.35));
            }
            if picked {
                hud::picked_bar(&mut c, k, y + 2.0 * k, row - 4.0 * k);
            }
            let text_colour = if picked { theme::ON_BAR } else { theme::TEXT };
            let mid = y + row / 2.0;
            if let Some(action) = ACTIONS.get(i) {
                let (_, th) = fonts.measure(action.name, label);
                c.text(fonts, 44.0 * k, mid - th / 2.0, action.name, if picked { label_picked } else { label }, text_colour, Align::Left);
                for (s, x) in columns.iter().enumerate() {
                    let vk = keys[i][s];
                    let name = binds::key_name(vk);
                    let this = picked && s == self.slot;
                    let (cy, ch) = (mid - 13.0 * k, 26.0 * k);
                    let clash = vk != 0 && !binds::users_of(vk, i).is_empty();
                    let (fill, rim, ink) = if this && self.waiting {
                        (Some(theme::ACCENT), theme::ACCENT, theme::ON_BAR)
                    } else if this {
                        (Some(theme::ON_BAR), theme::ON_BAR, theme::BAR)
                    } else if picked {
                        (None, theme::ON_BAR.alpha(0.6), theme::ON_BAR)
                    } else {
                        (None, theme::DIM.alpha(0.45), if vk == 0 { theme::DIM } else if clash { theme::WARN } else { theme::TEXT })
                    };
                    if let Some(fill) = fill {
                        c.rect(*x, cy, cell_w, ch, 6.0 * k, fill);
                    } else {
                        c.outline(*x, cy, cell_w, ch, 6.0 * k, 1.5 * k, rim);
                    }
                    let shown = if this && self.waiting { "…".to_owned() } else { name };
                    let (_, nh) = fonts.measure(&shown, cap);
                    c.text(fonts, x + cell_w / 2.0, mid - nh / 2.0, &shown, cap, ink, Align::Centre);
                }
            } else if let Some(m) = mouse_row(i) {
                let what = MOUSE_ROWS[m];
                let (_, th) = fonts.measure(what, label);
                c.text(fonts, 44.0 * k, mid - th / 2.0, what, if picked { label_picked } else { label }, text_colour, Align::Left);
                // Its value across the three keys' columns.
                let value = format!("‹  {}  ›", mouse_value(m, &mouse));
                let (_, vh) = fonts.measure(&value, cap);
                let centre = (columns[0] + columns[2] + cell_w) / 2.0;
                c.text(fonts, centre, mid - vh / 2.0, &value, cap, text_colour, Align::Centre);
            } else {
                let what = AFTER[i - ACTIONS.len() - MOUSE_ROWS.len()];
                let (_, th) = fonts.measure(what, label);
                c.text(fonts, 44.0 * k, mid - th / 2.0, what, if picked { label_picked } else { label }, text_colour, Align::Left);
            }
            y += row;
        }
        hud::scroll_bar(&mut c, k, top, bottom, first, fit, total);
        let note = if self.note.is_empty() {
            "Enregistré dans victory-binds.txt. Les touches en jaune servent à plusieurs actions."
        } else {
            &self.note
        };
        let note_font = font(Face::Ui, 18.0 * k, 600);
        c.text(fonts, 40.0 * k, h - 140.0 * k, note, note_font, if self.warn { theme::WARN } else { theme::ACCENT }, Align::Left);
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Our pictures over a screenshot of the game, as BMP files, to look at them without the game:
    /// `VICTORY_HUD_PREVIEW=<folder>` and `VICTORY_HUD_BACKGROUND=<a 1920x1080 BMP, 24 or 32 bits>`;
    /// `cargo test -p victory-gpu --lib keys_menu -- --ignored`.
    #[test]
    #[ignore]
    fn previews() {
        let (Some(out), Some(back)) = (std::env::var_os("VICTORY_HUD_PREVIEW"), std::env::var_os("VICTORY_HUD_BACKGROUND")) else {
            return;
        };
        let out = std::path::PathBuf::from(out);
        let bmp = std::fs::read(back).unwrap();
        let at = |o: usize| u32::from_le_bytes(bmp[o..o + 4].try_into().unwrap()) as usize;
        let (data, w, h, bpp) = (at(10), at(18), at(22), usize::from(bmp[28]) / 8);
        let stride = (w * bpp).next_multiple_of(4);
        let background: Vec<[f32; 3]> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let p = &bmp[data + (h - 1 - y) * stride + x * bpp..];
                [f32::from(p[2]) / 255.0, f32::from(p[1]) / 255.0, f32::from(p[0]) / 255.0]
            })
            .collect();
        let mut fonts = Fonts::new().unwrap();
        let k = hud::scale(h as u32);
        let save = |name: &str, layers: &[(&Canvas, (i32, i32))]| {
            let mut px = background.clone();
            for (c, (ox, oy)) in layers {
                for y in 0..c.h {
                    for x in 0..c.w {
                        let (sx, sy) = (ox + x as i32, oy + y as i32);
                        if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                            let (sx, sy) = (sx as usize, sy as usize);
                            // As on this screen: the screenshot back to stored colours, ours over it, and the
                            // way to the screen on the whole.
                            let under = px[sy * w + sx].map(hud::stored);
                            px[sy * w + sx] = c.over(x, y, under).map(hud::seen);
                        }
                    }
                }
            }
            let row = (w * 3).next_multiple_of(4);
            let mut file = Vec::with_capacity(54 + row * h);
            file.extend_from_slice(b"BM");
            for v in [(54 + row * h) as u32, 0, 54, 40, w as u32, h as u32] {
                file.extend_from_slice(&v.to_le_bytes());
            }
            file.extend_from_slice(&1u16.to_le_bytes());
            file.extend_from_slice(&24u16.to_le_bytes());
            file.extend_from_slice(&[0; 24]);
            for y in (0..h).rev() {
                for x in 0..w {
                    let p = px[y * w + x];
                    file.extend([2, 1, 0].map(|i| (p[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
                }
                file.resize(file.len() + row - w * 3, 0);
            }
            std::fs::write(out.join(format!("{name}.bmp")), file).unwrap();
        };
        // As `paint` puts them: the hints' canvas ends at the side panel's edge.
        let hints_at = |panel: f32| (((panel - 1224.0) * k) as i32, (h as f32 - 80.0 * k) as i32);
        let place = (14.0 * k) as i32;

        let (settings, fps) = super::super::menu::preview(&mut fonts, k, h as u32, 1);
        let hints = hud::hints(&mut fonts, k, &[("Choisir", &["↑", "↓"]), ("Changer", &["←", "→"]), ("Valider", &["Entrée"]), ("Fermer", &["F1"])]);
        save("hud-f1", &[(&settings, (0, 0)), (&hints, hints_at(super::super::menu::PANEL_W))]);
        save("hud-fps", &[(&fps, (place, place))]);
        let card = super::super::panel::preview(&mut fonts, k);
        save("hud-f3", &[(&card, (place, place))]);

        let mut keys = KeysMenu::new();
        (keys.at, keys.slot) = (4, 1);
        let picture = keys.picture(&mut fonts, k, h as u32);
        let hints = hud::hints(&mut fonts, k, &[("Choisir", &["↑", "↓", "←", "→"]), ("Changer", &["Entrée"]), ("Effacer", &["Suppr"]), ("Fermer", &["F2"])]);
        save("hud-f2", &[(&picture, (0, 0)), (&hints, hints_at(PANEL_W))]);
        keys.waiting = true;
        keys.note = "Appuie sur la nouvelle touche de « Sprinter » (Échap : rien ne change).".to_owned();
        let picture = keys.picture(&mut fonts, k, h as u32);
        let hints = hud::hints(&mut fonts, k, &[("Annuler", &["Échap"])]);
        save("hud-f2-attente", &[(&picture, (0, 0)), (&hints, hints_at(PANEL_W))]);
    }
}
