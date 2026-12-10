//! What our menus and lines look like on the picture, in the look of the game's own pause menu (Esc):
//! a slate panel on the left, near-white text, the line picked on a white bar that fades to lavender
//! with slate text on it, the pink of its logo for what stands out, and key hints in narrow capitals
//! at the bottom right (colours taken from a screenshot of that menu).
//!
//! Each element (the frame-rate line, the stats panel, the F1 settings menu, the F2 keys menu, the key
//! hints) is drawn on the processor into a [`Canvas`] only when what it shows changes: premultiplied
//! colour, text in Windows' own fonts through GDI (smoothed in grey). Each frame the card lays the
//! canvases shown over the swap chain's buffer with their transparency ([`Hud::draw`]): a texture per
//! element, filled from an upload buffer when it changed, and one draw of it blending ONE /
//! INV_SRC_ALPHA. If any of that cannot be made, the old white-on-black boxes are drawn instead.

use std::collections::HashMap;

use windows::Win32::Foundation::{COLORREF, SIZE};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_SHADER_MACRO, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{PCSTR, PCWSTR, s};

use super::{Host, HostList, transition};

/// A colour: sRGB components and opacity, not premultiplied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Colour(pub [f32; 4]);

pub(super) const fn rgb(hex: u32, alpha: f32) -> Colour {
    Colour([
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
        alpha,
    ])
}

impl Colour {
    pub(super) fn alpha(self, a: f32) -> Colour {
        Colour([self.0[0], self.0[1], self.0[2], self.0[3] * a])
    }
}

/// The pause menu's colours, as the game stores them in the picture: on its way to the screen (on this PC,
/// the HDR Windows or the driver adds to a game in SDR) the picture is made about 3.8 times brighter in
/// linear light, clipped at white, the game's and ours alike. So they are the colours a screenshot of the
/// pause menu shows (in the comments) brought back by that much (`VICTORY_HUD_RAMP=1` shows greys to
/// measure it again); with them our panels look like its own wherever the picture goes.
pub(super) mod theme {
    use super::{Colour, rgb};
    /// Its side panel, a little see-through (seen #444659).
    pub const PANEL: Colour = rgb(0x21_222D, 0.95);
    /// (Seen #6A6C86.)
    pub const PANEL_EDGE: Colour = rgb(0x37_3847, 0.55);
    /// (Seen #E7E7ED.)
    pub const TEXT: Colour = rgb(0x7E_7E82, 1.0);
    /// (Seen #A9ABC0.)
    pub const DIM: Colour = rgb(0x5B_5C68, 1.0);
    /// The bar of the line picked, from left to right (seen white to #DBE0EE), and the text on it (seen #525266).
    pub const BAR: Colour = rgb(0x8C_8C8C, 1.0);
    pub const BAR_END: Colour = rgb(0x78_7A82, 1.0);
    pub const ON_BAR: Colour = rgb(0x29_2934, 1.0);
    /// The logo's pink (seen #F4B4DC).
    pub const ACCENT: Colour = rgb(0x86_6178, 1.0);
    /// (Seen #FFD27A.)
    pub const WARN: Colour = rgb(0x8C_7240, 1.0);
    pub const SHADOW: Colour = rgb(0x00_0000, 0.55);
    /// A key's box under its name in the hints (seen #2A2B3A).
    pub const KEYCAP: Colour = rgb(0x12_131B, 0.55);
}

/// What the way to the screen makes of a stored colour (sRGB), as measured: 3.8 times the light, clipped.
#[cfg(test)]
pub(super) fn seen(stored: f32) -> f32 {
    let light = if stored <= 0.04045 { stored / 12.92 } else { ((stored + 0.055) / 1.055).powf(2.4) };
    let l = (light * 3.8).min(1.0);
    if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
}

/// The other way: the stored colour a screenshot's colour came from.
pub(super) fn stored(seen: f32) -> f32 {
    let light = if seen <= 0.04045 { seen / 12.92 } else { ((seen + 0.055) / 1.055).powf(2.4) };
    let l = light / 3.8;
    if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
}

/// A colour given as it should be seen (`0xRRGGBB`, as a server or a web page names it), as stored.
pub(super) fn seen_rgb(hex: u32, alpha: f32) -> Colour {
    let c = rgb(hex, alpha);
    Colour([stored(c.0[0]), stored(c.0[1]), stored(c.0[2]), alpha])
}

/// Pixels of a 1080-line picture to ours.
pub(super) fn scale(height: u32) -> f32 {
    (height as f32 / 1080.0).max(0.5)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Face {
    /// Segoe UI: the lines.
    Ui,
    /// Bahnschrift condensed: titles and key hints, as the game's narrow capitals.
    Narrow,
    /// Segoe Fluent Icons (Windows 11) or Segoe MDL2 Assets.
    Icons,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Font {
    face: Face,
    px: u32,
    weight: u32,
}

/// A font `px` pixels high (in the picture's own pixels) and of that weight (400 regular, 600 semibold).
pub(super) fn font(face: Face, px: f32, weight: u32) -> Font {
    Font { face, px: px.round().max(6.0) as u32, weight }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Align {
    Left,
    Centre,
    Right,
}

/// Text as coverage, from GDI.
struct Mask {
    w: u32,
    h: u32,
    cover: Vec<u8>,
}

/// Windows' fonts, drawn through a memory DC.
pub(super) struct Fonts {
    dc: HDC,
    made: HashMap<Font, HFONT>,
    masks: HashMap<(String, Font), Mask>,
}

// SAFETY: the DC and fonts are used under the presenter's lock only, one thread at a time.
unsafe impl Send for Fonts {}

impl Fonts {
    pub(super) fn new() -> Option<Fonts> {
        // SAFETY: a DC of the screen's kind, ours until dropped.
        let dc = unsafe { CreateCompatibleDC(None) };
        (!dc.is_invalid()).then(|| Fonts { dc, made: HashMap::new(), masks: HashMap::new() })
    }

    fn hfont(&mut self, f: Font) -> HFONT {
        *self.made.entry(f).or_insert_with(|| {
            let (face, weight) = match f.face {
                Face::Ui => ("Segoe UI", f.weight),
                Face::Narrow => ("Bahnschrift SemiBold Condensed", 400),
                Face::Icons => (if icons_fluent() { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" }, 400),
            };
            let name: Vec<u16> = face.encode_utf16().chain([0]).collect();
            // SAFETY: a plain font creation with a terminated name.
            unsafe {
                CreateFontW(
                    -(f.px as i32),
                    0,
                    0,
                    0,
                    weight as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_TT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    ANTIALIASED_QUALITY,
                    u32::from(DEFAULT_PITCH.0 | FF_DONTCARE.0),
                    PCWSTR(name.as_ptr()),
                )
            }
        })
    }

    fn mask(&mut self, text: &str, f: Font) -> &Mask {
        if self.masks.len() > 600 {
            self.masks.clear();
        }
        let key = (text.to_owned(), f);
        if !self.masks.contains_key(&key) {
            let mask = self.draw(text, f);
            self.masks.insert(key.clone(), mask);
        }
        &self.masks[&key]
    }

    fn draw(&mut self, text: &str, f: Font) -> Mask {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let empty = Mask { w: 0, h: f.px, cover: Vec::new() };
        if wide.is_empty() {
            return empty;
        }
        let hfont = self.hfont(f);
        // SAFETY: our DC, a font and a bitmap we made, selected back out before they are let go; the
        // bitmap's bits are read while it lives.
        unsafe {
            let old_font = SelectObject(self.dc, hfont.into());
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(self.dc, &wide, &mut size);
            // A pixel each side for what overhangs (italics, accents).
            let (w, h) = (size.cx.max(1) as u32 + 2, size.cy.max(1) as u32);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                SelectObject(self.dc, old_font);
                return empty;
            };
            let old_bitmap = SelectObject(self.dc, bitmap.into());
            SetBkMode(self.dc, OPAQUE);
            SetBkColor(self.dc, COLORREF(0));
            SetTextColor(self.dc, COLORREF(0x00FF_FFFF));
            let _ = TextOutW(self.dc, 1, 0, &wide);
            let _ = GdiFlush();
            let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), (w * h * 4) as usize);
            let cover = pixels.chunks_exact(4).map(|p| p[0].max(p[1]).max(p[2])).collect();
            SelectObject(self.dc, old_bitmap);
            SelectObject(self.dc, old_font);
            let _ = DeleteObject(bitmap.into());
            Mask { w, h, cover }
        }
    }

    /// A text's width and height in pixels.
    pub(super) fn measure(&mut self, text: &str, f: Font) -> (f32, f32) {
        let m = self.mask(text, f);
        (m.w.saturating_sub(2) as f32, m.h as f32)
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY: ours, selected out.
        unsafe {
            for f in self.made.values() {
                let _ = DeleteObject((*f).into());
            }
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Whether Segoe Fluent Icons is there (Windows 11).
fn icons_fluent() -> bool {
    static THERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *THERE.get_or_init(|| {
        let windir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
        windir.join("Fonts").join("SegoeIcons.ttf").exists()
    })
}

/// A picture made on the processor: premultiplied sRGB colour, rows from the top.
pub(super) struct Canvas {
    pub(super) w: u32,
    pub(super) h: u32,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    pub(super) fn new(w: u32, h: u32) -> Canvas {
        Canvas { w: w.max(1), h: h.max(1), px: vec![[0.0; 4]; (w.max(1) * h.max(1)) as usize] }
    }

    fn blend(&mut self, x: u32, y: u32, c: Colour, cover: f32) {
        let a = c.0[3] * cover;
        if a <= 0.0 {
            return;
        }
        let p = &mut self.px[(y * self.w + x) as usize];
        let keep = 1.0 - a;
        for i in 0..3 {
            p[i] = c.0[i] * a + p[i] * keep;
        }
        p[3] = a + p[3] * keep;
    }

    /// How much of the pixel at (`px`, `py`) a rounded rectangle covers, and how far in it is (0 to 1
    /// across, for gradients).
    fn cover(px: u32, py: u32, (x, y, w, h, r): (f32, f32, f32, f32, f32)) -> f32 {
        let (cx, cy) = (px as f32 + 0.5, py as f32 + 0.5);
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let dx = (cx - (x + w / 2.0)).abs() - (w / 2.0 - r);
        let dy = (cy - (y + h / 2.0)).abs() - (h / 2.0 - r);
        let outside = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
        (0.5 - outside).clamp(0.0, 1.0)
    }

    fn area(&self, x: f32, y: f32, w: f32, h: f32) -> (u32, u32, u32, u32) {
        let x0 = x.floor().max(0.0) as u32;
        let y0 = y.floor().max(0.0) as u32;
        let x1 = ((x + w).ceil().max(0.0) as u32).min(self.w);
        let y1 = ((y + h).ceil().max(0.0) as u32).min(self.h);
        (x0, y0, x1, y1)
    }

    /// A filled rectangle with corners of radius `r`.
    pub(super) fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Colour) {
        self.gradient(x, y, w, h, r, c, c);
    }

    /// A filled rectangle going from `left` to `right` across.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn gradient(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, left: Colour, right: Colour) {
        let (x0, y0, x1, y1) = self.area(x, y, w, h);
        for py in y0..y1 {
            for px in x0..x1 {
                let cover = Self::cover(px, py, (x, y, w, h, r));
                if cover > 0.0 {
                    let t = ((px as f32 + 0.5 - x) / w).clamp(0.0, 1.0);
                    let mut c = [0.0; 4];
                    for (i, c) in c.iter_mut().enumerate() {
                        *c = left.0[i] + (right.0[i] - left.0[i]) * t;
                    }
                    self.blend(px, py, Colour(c), cover);
                }
            }
        }
    }

    /// The rim of a rounded rectangle, `t` thick, inside its edge.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn outline(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, t: f32, c: Colour) {
        let (x0, y0, x1, y1) = self.area(x, y, w, h);
        for py in y0..y1 {
            for px in x0..x1 {
                let outer = Self::cover(px, py, (x, y, w, h, r));
                let inner = Self::cover(px, py, (x + t, y + t, w - 2.0 * t, h - 2.0 * t, (r - t).max(0.0)));
                let cover = (outer - inner).max(0.0);
                if cover > 0.0 {
                    self.blend(px, py, c, cover);
                }
            }
        }
    }

    /// Text with its top at `y`, placed by `align` from `x`; its width.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn text(&mut self, fonts: &mut Fonts, x: f32, y: f32, text: &str, f: Font, c: Colour, align: Align) -> f32 {
        let (cw, ch) = (self.w, self.h);
        let m = fonts.mask(text, f);
        let width = m.w.saturating_sub(2) as f32;
        let left = match align {
            Align::Left => x,
            Align::Centre => x - width / 2.0,
            Align::Right => x - width,
        }
        .round() as i32
            - 1;
        let top = y.round() as i32;
        // (Copied out: the mask is borrowed from `fonts`, the pixels from us.)
        let (mw, mh) = (m.w, m.h);
        let cover: Vec<u8> = m.cover.clone();
        for my in 0..mh {
            let py = top + my as i32;
            if py < 0 || py >= ch as i32 {
                continue;
            }
            for mx in 0..mw {
                let px = left + mx as i32;
                let k = cover[(my * mw + mx) as usize];
                if k == 0 || px < 0 || px >= cw as i32 {
                    continue;
                }
                self.blend(px as u32, py as u32, c, f32::from(k) / 255.0);
            }
        }
        width
    }

    /// A filled triangle (4 × 4 samples a pixel: its edges smooth).
    pub(super) fn triangle(&mut self, p: [(f32, f32); 3], c: Colour) {
        let edge = |(ax, ay): (f32, f32), (bx, by): (f32, f32), (x, y): (f32, f32)| (bx - ax) * (y - ay) - (by - ay) * (x - ax);
        let turn = edge(p[0], p[1], p[2]);
        if turn == 0.0 {
            return;
        }
        let sign = turn.signum();
        let (lx, hx) = (p.iter().map(|q| q.0).fold(f32::MAX, f32::min), p.iter().map(|q| q.0).fold(f32::MIN, f32::max));
        let (ly, hy) = (p.iter().map(|q| q.1).fold(f32::MAX, f32::min), p.iter().map(|q| q.1).fold(f32::MIN, f32::max));
        let (x0, y0, x1, y1) = self.area(lx, ly, hx - lx, hy - ly);
        for py in y0..y1 {
            for px in x0..x1 {
                let mut inside = 0;
                for s in 0..16 {
                    let at = (px as f32 + (s % 4) as f32 / 4.0 + 0.125, py as f32 + (s / 4) as f32 / 4.0 + 0.125);
                    if (0..3).all(|i| edge(p[i], p[(i + 1) % 3], at) * sign >= 0.0) {
                        inside += 1;
                    }
                }
                if inside > 0 {
                    self.blend(px, py, c, inside as f32 / 16.0);
                }
            }
        }
    }

    /// Everything outside the circle of centre (`cx`, `cy`) and radius `r` made clear (soft edge).
    pub(super) fn clip_circle(&mut self, cx: f32, cy: f32, r: f32) {
        for y in 0..self.h {
            for x in 0..self.w {
                let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
                let keep = (r - d + 0.5).clamp(0.0, 1.0);
                if keep < 1.0 {
                    let p = &mut self.px[(y * self.w + x) as usize];
                    for v in p.iter_mut() {
                        *v *= keep;
                    }
                }
            }
        }
    }

    /// Text with a soft shadow under it (for text over the game's picture).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn text_shadowed(&mut self, fonts: &mut Fonts, x: f32, y: f32, text: &str, f: Font, c: Colour, align: Align) -> f32 {
        let d = (f.px as f32 / 16.0).max(1.0);
        self.text(fonts, x + d, y + d, text, f, theme::SHADOW, align);
        self.text(fonts, x, y, text, f, c, align)
    }

    /// Rows of premultiplied RGBA bytes, `pitch` apart.
    fn rgba8(&self, pitch: usize) -> Vec<u8> {
        let mut out = vec![0; pitch * self.h as usize];
        for y in 0..self.h as usize {
            let row = &self.px[y * self.w as usize..][..self.w as usize];
            let dst = &mut out[y * pitch..][..self.w as usize * 4];
            for (p, d) in row.iter().zip(dst.chunks_exact_mut(4)) {
                for i in 0..4 {
                    d[i] = (p[i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                }
            }
        }
        out
    }

    /// The colour of a pixel over `under` (for tests and previews).
    #[cfg(test)]
    pub(super) fn over(&self, x: u32, y: u32, under: [f32; 3]) -> [f32; 3] {
        let p = self.px[(y * self.w + x) as usize];
        [p[0] + under[0] * (1.0 - p[3]), p[1] + under[1] * (1.0 - p[3]), p[2] + under[2] * (1.0 - p[3])]
    }
}

/// Key hints in the game's way, right-aligned on a canvas as wide as the picture's lower right part:
/// `(what, [keys])` each, a key in a rounded box.
pub(super) fn hints(fonts: &mut Fonts, k: f32, items: &[(&str, &[&str])]) -> Canvas {
    let (w, h) = ((1200.0 * k) as u32, (64.0 * k) as u32);
    let mut c = Canvas::new(w, h);
    let label = font(Face::Narrow, 25.0 * k, 400);
    let cap = font(Face::Narrow, 19.0 * k, 400);
    let mut x = w as f32 - 6.0 * k;
    let mid = h as f32 / 2.0;
    for (what, keys) in items.iter().rev() {
        for key in keys.iter().rev() {
            let (tw, th) = fonts.measure(key, cap);
            let bw = (tw + 16.0 * k).max(32.0 * k);
            let bh = 32.0 * k;
            x -= bw;
            c.rect(x + k, mid - bh / 2.0 + k, bw, bh, 7.0 * k, theme::SHADOW.alpha(0.5));
            c.rect(x, mid - bh / 2.0, bw, bh, 7.0 * k, theme::KEYCAP);
            c.outline(x, mid - bh / 2.0, bw, bh, 7.0 * k, 2.0 * k, theme::TEXT);
            c.text(fonts, x + bw / 2.0, mid - th / 2.0, key, cap, theme::TEXT, Align::Centre);
            x -= 6.0 * k;
        }
        let (tw, th) = fonts.measure(what, label);
        x -= 6.0 * k;
        c.text_shadowed(fonts, x, mid - th / 2.0, what, label, theme::TEXT, Align::Right);
        x -= tw + 30.0 * k;
    }
    c
}

/// The side panel of a menu, `w` wide and the picture's height: its slate, a lighter rim on the right,
/// an icon and a title in narrow capitals with a pink bar under, and a line under that. Returns where
/// the lines can begin.
pub(super) fn side_panel(c: &mut Canvas, fonts: &mut Fonts, k: f32, icon: &str, title: &str, under: &str) -> f32 {
    let (w, h) = (c.w as f32, c.h as f32);
    c.rect(0.0, 0.0, w, h, 0.0, theme::PANEL);
    c.rect(w - 2.0 * k, 0.0, 2.0 * k, h, 0.0, theme::PANEL_EDGE);
    let x = 40.0 * k;
    let icon_font = font(Face::Icons, 34.0 * k, 400);
    c.text(fonts, x, 50.0 * k, icon, icon_font, theme::ACCENT, Align::Left);
    let title_font = font(Face::Narrow, 50.0 * k, 400);
    c.text(fonts, x + 52.0 * k, 38.0 * k, title, title_font, theme::TEXT, Align::Left);
    c.rect(x, 104.0 * k, 64.0 * k, 4.0 * k, 2.0 * k, theme::ACCENT);
    let small = font(Face::Ui, 19.0 * k, 400);
    c.text(fonts, x, 120.0 * k, under, small, theme::DIM, Align::Left);
    168.0 * k
}

/// The bar of the line picked, from `y`, `h` high.
pub(super) fn picked_bar(c: &mut Canvas, k: f32, y: f32, h: f32) {
    let w = c.w as f32;
    c.gradient(20.0 * k, y, w - 40.0 * k, h, 4.0 * k, theme::BAR, theme::BAR_END);
}

/// A thin scroll bar at the right when only `shown` of `total` lines fit, `first` the first shown.
pub(super) fn scroll_bar(c: &mut Canvas, k: f32, top: f32, bottom: f32, first: usize, shown: usize, total: usize) {
    if total <= shown {
        return;
    }
    let x = c.w as f32 - 12.0 * k;
    let span = bottom - top;
    c.rect(x, top, 4.0 * k, span, 2.0 * k, theme::DIM.alpha(0.25));
    let size = span * shown as f32 / total as f32;
    let at = top + span * first as f32 / total as f32;
    c.rect(x, at, 4.0 * k, size, 2.0 * k, theme::ACCENT);
}

/// The elements, each a texture of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Fps = 0,
    Panel = 1,
    Menu = 2,
    Keys = 3,
    Hints = 4,
    /// The multiplayer console (F8, `net_console.rs`).
    Console = 5,
    /// With the console closed: who else is on the server, and the last messages.
    NetOverlay = 6,
    /// The radar: the other players and the server's places around the player.
    Radar = 7,
    /// A message of the server's across the screen.
    Notice = 8,
    /// The lines the server's extensions keep on the screen (money, job, score…).
    ServerHud = 9,
}
const SLOTS: usize = 10;
const UPLOADS: usize = 4;
const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

const SHADER: &str = r#"
#define RS "DescriptorTable(SRV(t0), visibility=SHADER_VISIBILITY_PIXEL), RootConstants(num32BitConstants=1, b0, visibility=SHADER_VISIBILITY_PIXEL), StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_POINT, addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP, visibility=SHADER_VISIBILITY_PIXEL)"
Texture2D<float4> layer : register(t0);
SamplerState pick : register(s0);
cbuffer Grade : register(b0) { float inverse_gamma; };
struct V { float4 at : SV_Position; float2 uv : TEXCOORD0; };
[RootSignature(RS)]
V vs(uint id : SV_VertexID) {
    V v;
    v.uv = float2((id << 1) & 2, id & 2);
    v.at = float4(v.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return v;
}
[RootSignature(RS)]
float4 ps(V v) : SV_Target {
    float4 o = layer.SampleLevel(pick, v.uv, 0);
#ifdef LINEAR
    float3 c = o.a > 0 ? o.rgb / o.a : 0;
    o.rgb = pow(saturate(c), 2.2) * o.a;
#endif
    return o;
}
// The picture's gamma (`VICTORY_GAMMA`): its copy read back, each channel to the power 1/gamma.
[RootSignature(RS)]
float4 grade(V v) : SV_Target {
    float3 c = saturate(layer.SampleLevel(pick, v.uv, 0).rgb);
#ifdef LINEAR
    c = pow(c, 1.0 / 2.2);
#endif
    c = pow(c, inverse_gamma);
#ifdef LINEAR
    c = pow(c, 2.2);
#endif
    return float4(c, 1);
}
"#;

/// The gamma asked for the game's picture (`VICTORY_GAMMA`, 0.5 to 2.5; above 1 lighter, below darker;
/// unset or 1: the game's own). Read at each frame: the launcher sets it, a later run may change it.
pub(crate) fn gamma() -> f32 {
    std::env::var("VICTORY_GAMMA")
        .ok()
        .and_then(|v| v.trim().replace(',', ".").parse::<f32>().ok())
        .filter(|g| g.is_finite())
        .map_or(1.0, |g| g.clamp(0.5, 2.5))
}

fn compile(entry: PCSTR, target: PCSTR, linear: bool) -> windows::core::Result<ID3DBlob> {
    let macros = [
        D3D_SHADER_MACRO { Name: s!("LINEAR"), Definition: s!("1") },
        D3D_SHADER_MACRO { Name: PCSTR::null(), Definition: PCSTR::null() },
    ];
    let mut code: Option<ID3DBlob> = None;
    // SAFETY: the source, names and macros live through the call; the out pointer is ours.
    unsafe {
        D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            s!("hud"),
            linear.then_some(macros.as_ptr()),
            None,
            entry,
            target,
            0,
            0,
            &mut code,
            None,
        )?;
    }
    code.ok_or_else(windows::core::Error::empty)
}

/// The blending draw, and the gamma's, for each format of the swap chain met.
struct Blender {
    root: ID3D12RootSignature,
    made: Vec<(DXGI_FORMAT, ID3D12PipelineState)>,
    graders: Vec<(DXGI_FORMAT, ID3D12PipelineState)>,
}

impl Blender {
    fn new(host: &Host) -> windows::core::Result<Blender> {
        let vs = compile(s!("vs"), s!("vs_5_1"), false)?;
        // SAFETY: the blob's own bytes.
        let root = unsafe {
            host.device.CreateRootSignature(0, std::slice::from_raw_parts(vs.GetBufferPointer().cast::<u8>(), vs.GetBufferSize()))?
        };
        Ok(Blender { root, made: Vec::new(), graders: Vec::new() })
    }

    fn pipeline(&mut self, host: &Host, format: DXGI_FORMAT) -> Option<ID3D12PipelineState> {
        self.made_for(host, format, false)
    }

    fn grader(&mut self, host: &Host, format: DXGI_FORMAT) -> Option<ID3D12PipelineState> {
        self.made_for(host, format, true)
    }

    fn made_for(&mut self, host: &Host, format: DXGI_FORMAT, grade: bool) -> Option<ID3D12PipelineState> {
        let list = if grade { &self.graders } else { &self.made };
        if let Some((_, p)) = list.iter().find(|(f, _)| *f == format) {
            return Some(p.clone());
        }
        // Float buffers hold light, not sRGB: the shader turns the colour back.
        let linear = format == DXGI_FORMAT_R16G16B16A16_FLOAT;
        let vs = compile(s!("vs"), s!("vs_5_1"), false).ok()?;
        let ps = if grade { compile(s!("grade"), s!("ps_5_1"), linear).ok()? } else { compile(s!("ps"), s!("ps_5_1"), linear).ok()? };
        // SAFETY: the blobs live through the call; a description of plain values.
        let pso = unsafe {
            let code = |b: &ID3DBlob| D3D12_SHADER_BYTECODE { pShaderBytecode: b.GetBufferPointer(), BytecodeLength: b.GetBufferSize() };
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&self.root),
                VS: code(&vs),
                PS: code(&ps),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            desc.RTVFormats[0] = format;
            desc.BlendState.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
                // The gamma's draw writes the picture over; the elements are laid over it.
                BlendEnable: (!grade).into(),
                LogicOpEnable: false.into(),
                SrcBlend: D3D12_BLEND_ONE,
                DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D12_BLEND_OP_ADD,
                SrcBlendAlpha: D3D12_BLEND_ONE,
                DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D12_BLEND_OP_ADD,
                LogicOp: D3D12_LOGIC_OP_NOOP,
                RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            host.device.CreateGraphicsPipelineState::<ID3D12PipelineState>(&desc).ok()?
        };
        if grade { &mut self.graders } else { &mut self.made }.push((format, pso.clone()));
        Some(pso)
    }
}

/// An element's texture and the upload buffers it is filled from.
struct Layer {
    w: u32,
    h: u32,
    pitch: u32,
    texture: ID3D12Resource,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    turn: usize,
    /// Written, not yet copied into the texture.
    fresh: bool,
    /// The texture is in the state shaders read (else, as made, the copy's).
    readable: bool,
    /// Where it goes this frame, if shown.
    at: Option<(i32, i32)>,
}

impl Layer {
    fn new(host: &Host, w: u32, h: u32) -> Option<Layer> {
        let pitch = (w * 4).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
        let bytes = u64::from(pitch) * u64::from(h);
        let uploads = (0..UPLOADS).map(|_| host.upload_buffer(bytes)).collect::<Option<Vec<_>>>()?;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(w),
            Height: h,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        let mut texture: Option<ID3D12Resource> = None;
        // SAFETY: a plain texture.
        unsafe {
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut texture)
                .ok()?;
        }
        Some(Layer { w, h, pitch, texture: texture?, uploads, turn: 0, fresh: false, readable: false, at: None })
    }
}

// SAFETY: free-threaded resources, and mapped memory written under the presenter's lock only.
unsafe impl Send for Layer {}

/// The elements of a presenter.
pub(super) struct Hud {
    pub(super) fonts: Option<Fonts>,
    blender: Option<Blender>,
    heap: Option<ID3D12DescriptorHeap>,
    step: u32,
    layers: [Option<Layer>; SLOTS],
    /// For the gamma: a copy of the picture it is drawn from (its view in the heap after the elements'), its
    /// size and format, and whether it is in the state shaders read.
    source: Option<(ID3D12Resource, (u32, u32), DXGI_FORMAT, bool)>,
    failed: bool,
}

impl Hud {
    pub(super) fn new() -> Hud {
        Hud { fonts: None, blender: None, heap: None, step: 0, layers: Default::default(), source: None, failed: false }
    }

    /// Whether it can draw on a swap chain of that format (made at the first call; `VICTORY_HUD=0`:
    /// never, the old boxes).
    pub(super) fn ready(&mut self, host: &Host, format: DXGI_FORMAT) -> bool {
        if self.failed {
            return false;
        }
        if self.blender.is_none() {
            let off = std::env::var_os("VICTORY_HUD").is_some_and(|v| v == "0");
            let made = (!off).then(|| (Fonts::new(), Blender::new(host).ok(), Self::heap(host))).and_then(|(f, b, h)| Some((f?, b?, h?)));
            let Some((fonts, blender, (heap, step))) = made else {
                if !off {
                    tracing::warn!("hud: not made; the old boxes are drawn");
                }
                self.failed = true;
                return false;
            };
            (self.fonts, self.blender, self.heap, self.step) = (Some(fonts), Some(blender), Some(heap), step);
        }
        let ok = self.blender.as_mut().is_some_and(|b| b.pipeline(host, format).is_some());
        if !ok {
            tracing::warn!(format = format.0, "hud: no blending draw for this format; the old boxes are drawn");
            self.failed = true;
        }
        ok
    }

    fn heap(host: &Host) -> Option<(ID3D12DescriptorHeap, u32)> {
        // SAFETY: plain creations.
        unsafe {
            let heap = host
                .device
                .CreateDescriptorHeap::<ID3D12DescriptorHeap>(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: SLOTS as u32 + 1,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .ok()?;
            Some((heap, host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)))
        }
    }

    /// Shows `canvas` this frame at `at` as the element `slot` (its picture changed).
    pub(super) fn put(&mut self, host: &Host, slot: Slot, canvas: &Canvas, at: (i32, i32)) {
        let i = slot as usize;
        if self.layers[i].as_ref().is_none_or(|l| (l.w, l.h) != (canvas.w, canvas.h)) {
            // (What the card may still read stays: a size changes with the picture's, once or twice a run.)
            std::mem::forget(self.layers[i].take());
            self.layers[i] = Layer::new(host, canvas.w, canvas.h);
            if let (Some(layer), Some(heap)) = (&self.layers[i], &self.heap) {
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: FORMAT,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                // SAFETY: a slot of our heap no frame reads yet (the layer is new), a live texture.
                unsafe {
                    let mut at = heap.GetCPUDescriptorHandleForHeapStart();
                    at.ptr += i * self.step as usize;
                    host.device.CreateShaderResourceView(&layer.texture, Some(&desc), at);
                }
            }
        }
        let Some(layer) = &mut self.layers[i] else { return };
        let bytes = canvas.rgba8(layer.pitch as usize);
        layer.turn = (layer.turn + 1) % UPLOADS;
        // SAFETY: a mapped upload buffer of the picture's size, which the card read frames ago.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), layer.uploads[layer.turn].1, bytes.len()) };
        layer.fresh = true;
        layer.at = Some(at);
    }

    /// Shows the element `slot` this frame at `at`, as last put; false if there is none.
    pub(super) fn keep(&mut self, slot: Slot, at: (i32, i32)) -> bool {
        match &mut self.layers[slot as usize] {
            Some(layer) => {
                layer.at = Some(at);
                true
            }
            None => false,
        }
    }

    /// Records the gamma's draw over `back`, the game's picture (in the state to be copied into, as left):
    /// a copy of it read back through the curve. Nothing at gamma 1. Before the elements: they keep their
    /// colours.
    pub(super) fn grade(&mut self, host: &Host, list: &HostList, back: &ID3D12Resource, (width, height): (u32, u32), format: DXGI_FORMAT) {
        let gamma = gamma();
        if (gamma - 1.0).abs() < 0.005 {
            return;
        }
        let (Some(blender), Some(heap)) = (&mut self.blender, &self.heap) else { return };
        let Some(pso) = blender.grader(host, format) else { return };
        if self.source.as_ref().is_none_or(|s| (s.1, s.2) != ((width, height), format)) {
            // (What the card may still read stays: the picture's size changes once or twice a run.)
            std::mem::forget(self.source.take());
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(width),
                Height: height,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: a plain texture, and its view in our heap's last slot (no frame reads it yet).
            unsafe {
                if host
                    .device
                    .CreateCommittedResource(
                        &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                        D3D12_HEAP_FLAG_NONE,
                        &desc,
                        D3D12_RESOURCE_STATE_COPY_DEST,
                        None,
                        &mut made,
                    )
                    .is_err()
                {
                    return;
                }
                let Some(made) = made else { return };
                let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                let mut at = heap.GetCPUDescriptorHandleForHeapStart();
                at.ptr += SLOTS * self.step as usize;
                host.device.CreateShaderResourceView(Some(&made), Some(&view), at);
                self.source = Some((made, (width, height), format, false));
            }
        }
        let Some((source, _, _, readable)) = &mut self.source else { return };
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        let list = &list.list;
        // SAFETY: an open list, live resources in the states said, a heap of ours.
        unsafe {
            let mut before = vec![transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)];
            if *readable {
                before.push(transition(source, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST));
            }
            list.ResourceBarrier(&before);
            list.CopyResource(&*source, back);
            list.ResourceBarrier(&[
                transition(source, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE),
                transition(back, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET),
            ]);
            *readable = true;
            let rtv = host.rtv(Some(back), None);
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.SetGraphicsRootSignature(&blender.root);
            list.SetPipelineState(&pso);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.RSSetViewports(&[D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: width as f32, Height: height as f32, MinDepth: 0.0, MaxDepth: 1.0 }]);
            list.RSSetScissorRects(&[windows::Win32::Foundation::RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 }]);
            let gpu = heap.GetGPUDescriptorHandleForHeapStart();
            list.SetGraphicsRootDescriptorTable(0, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu.ptr + (SLOTS * self.step as usize) as u64 });
            list.SetGraphicsRoot32BitConstant(1, (1.0 / gamma).to_bits(), 0);
            list.DrawInstanced(3, 1, 0, 0);
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
        }
    }

    /// Records the elements shown this frame over `back` (in the state to be copied into, as left).
    pub(super) fn draw(&mut self, host: &Host, list: &HostList, back: &ID3D12Resource, (width, height): (u32, u32), format: DXGI_FORMAT) {
        if self.layers.iter().flatten().all(|l| l.at.is_none()) {
            return;
        }
        let (Some(blender), Some(heap)) = (&mut self.blender, &self.heap) else { return };
        let Some(pso) = blender.pipeline(host, format) else { return };
        // Our own draws are not part of a recorded frame (the recorder is in diagnostics builds).
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        let list = &list.list;
        // SAFETY: an open list, live resources in the states said, a heap of ours.
        unsafe {
            let mut before = Vec::new();
            let mut after = Vec::new();
            for layer in self.layers.iter_mut().flatten().filter(|l| l.at.is_some() && l.fresh) {
                if layer.readable {
                    before.push(transition(&layer.texture, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST));
                }
                after.push(transition(&layer.texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE));
            }
            if !before.is_empty() {
                list.ResourceBarrier(&before);
            }
            for layer in self.layers.iter_mut().flatten().filter(|l| l.at.is_some() && l.fresh) {
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&layer.uploads[layer.turn].0),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: FORMAT, Width: layer.w, Height: layer.h, Depth: 1, RowPitch: layer.pitch },
                        },
                    },
                };
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&layer.texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                layer.fresh = false;
                layer.readable = true;
            }
            after.push(transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET));
            list.ResourceBarrier(&after);
            let rtv = host.rtv(Some(back), None);
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.SetGraphicsRootSignature(&blender.root);
            list.SetPipelineState(&pso);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            let gpu = heap.GetGPUDescriptorHandleForHeapStart();
            for (i, layer) in self.layers.iter_mut().enumerate() {
                let Some(layer) = layer else { continue };
                let Some((x, y)) = layer.at.take() else { continue };
                if !layer.readable {
                    continue;
                }
                list.RSSetViewports(&[D3D12_VIEWPORT {
                    TopLeftX: x as f32,
                    TopLeftY: y as f32,
                    Width: layer.w as f32,
                    Height: layer.h as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                }]);
                let clip = windows::Win32::Foundation::RECT {
                    left: x.max(0),
                    top: y.max(0),
                    right: (x + layer.w as i32).min(width as i32),
                    bottom: (y + layer.h as i32).min(height as i32),
                };
                if clip.right <= clip.left || clip.bottom <= clip.top {
                    continue;
                }
                list.RSSetScissorRects(&[clip]);
                list.SetGraphicsRootDescriptorTable(0, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu.ptr + (i * self.step as usize) as u64 });
                list.DrawInstanced(3, 1, 0, 0);
            }
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_cover_what_they_should_and_blend_over() {
        let mut c = Canvas::new(40, 20);
        c.rect(0.0, 0.0, 40.0, 20.0, 6.0, rgb(0xFF_0000, 0.5));
        // Inside: half red over black; the corner pixel is outside the rounding.
        let mid = c.over(20, 10, [0.0; 3]);
        assert!((mid[0] - 0.5).abs() < 1e-3 && mid[1] == 0.0);
        assert_eq!(c.over(0, 0, [0.0; 3]), [0.0; 3]);
        // A gradient goes from one colour to the other.
        let mut g = Canvas::new(100, 4);
        g.gradient(0.0, 0.0, 100.0, 4.0, 0.0, rgb(0x00_0000, 1.0), rgb(0xFF_FFFF, 1.0));
        assert!(g.over(0, 2, [0.0; 3])[0] < 0.02 && g.over(99, 2, [0.0; 3])[0] > 0.98);
        // An outline leaves the middle alone.
        let mut o = Canvas::new(30, 30);
        o.outline(0.0, 0.0, 30.0, 30.0, 4.0, 2.0, rgb(0xFF_FFFF, 1.0));
        assert_eq!(o.over(15, 15, [0.0; 3]), [0.0; 3]);
        assert!(o.over(15, 0, [0.0; 3])[0] > 0.9);
    }

    #[test]
    fn text_is_drawn_with_windows_fonts_accents_included() {
        let Some(mut fonts) = Fonts::new() else { return };
        let f = font(Face::Ui, 24.0, 400);
        let (w, h) = fonts.measure("Réglages é à ç", f);
        assert!(w > 50.0 && h >= 24.0, "{w} {h}");
        let mut c = Canvas::new(400, 40);
        let drawn = c.text(&mut fonts, 4.0, 4.0, "Réglages", f, theme::TEXT, Align::Left);
        assert!(drawn > 40.0);
        let lit = (0..c.w).flat_map(|x| (0..c.h).map(move |y| (x, y))).filter(|&(x, y)| c.over(x, y, [0.0; 3])[0] > 0.25).count();
        assert!(lit > 50, "{lit} pixels lit");
        // Narrow capitals and icons draw something too.
        assert!(fonts.measure("CHOISIR", font(Face::Narrow, 24.0, 400)).0 > 20.0);
        assert!(fonts.measure("\u{E713}", font(Face::Icons, 24.0, 400)).0 > 5.0);
        // Hints fit their canvas.
        let hints = hints(&mut fonts, 1.0, &[("Choisir", &["Entrée"]), ("Fermer", &["F2"])]);
        assert_eq!((hints.w, hints.h), (1200, 64));
    }

    /// On the card: a slate a little see-through over a known colour comes out as the arithmetic says.
    #[test]
    fn the_card_blends_a_layer_over_the_picture() {
        let Some(host) = crate::host::host() else {
            eprintln!("skipping: no D3D12 device");
            return;
        };
        let format = DXGI_FORMAT_R8G8B8A8_UNORM;
        let mut hud = Hud::new();
        assert!(hud.ready(host, format));
        let list = host.new_list().unwrap();
        let cmds = &list.list;
        let mut back: Option<ID3D12Resource> = None;
        // SAFETY: plain creations, an open list, a buffer mapped after the list ran.
        unsafe {
            host.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    D3D12_HEAP_FLAG_NONE,
                    &D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                        Width: 4,
                        Height: 1,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        Format: format,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                        ..Default::default()
                    },
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    None,
                    &mut back,
                )
                .unwrap();
            let back = back.unwrap();
            let under = [0x41 as f32 / 255.0, 0x41 as f32 / 255.0, 0x56 as f32 / 255.0, 1.0];
            cmds.ClearRenderTargetView(host.rtv(Some(&back), None), &under, None);
            cmds.ResourceBarrier(&[transition(&back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
            let mut canvas = Canvas::new(4, 1);
            canvas.rect(0.0, 0.0, 2.0, 1.0, 0.0, theme::PANEL);
            canvas.rect(2.0, 0.0, 1.0, 1.0, 0.0, theme::ON_BAR);
            hud.put(host, Slot::Fps, &canvas, (0, 0));
            hud.draw(host, &list, &back, (4, 1), format);
            cmds.ResourceBarrier(&[transition(&back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let mut read: Option<ID3D12Resource> = None;
            host.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
                    D3D12_HEAP_FLAG_NONE,
                    &D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                        Width: 256,
                        Height: 1,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                        ..Default::default()
                    },
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    None,
                    &mut read,
                )
                .unwrap();
            let read = read.unwrap();
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&read),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: 4, Height: 1, Depth: 1, RowPitch: 256 },
                    },
                },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            cmds.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.close();
            host.execute(&[&list]);
            host.device.GetDeviceRemovedReason().unwrap();
            let mut mapped = std::ptr::null_mut();
            read.Map(0, None, Some(&mut mapped)).unwrap();
            let px: [u8; 16] = std::slice::from_raw_parts(mapped.cast::<u8>(), 16).try_into().unwrap();
            read.Unmap(0, None);
            eprintln!("blended RGBA: {px:?}");
            let expect = |c: Colour, i: usize| {
                let a = c.0[3];
                ((c.0[i] * a + under[i] * (1.0 - a)) * 255.0).round() as i32
            };
            for i in 0..3 {
                assert!((i32::from(px[i]) - expect(theme::PANEL, i)).abs() <= 2, "slate {px:?}");
                assert!((i32::from(px[8 + i]) - expect(theme::ON_BAR, i)).abs() <= 2, "dark {px:?}");
                // Where the layer is clear, the picture stays.
                assert!((i32::from(px[12 + i]) - (under[i] * 255.0).round() as i32).abs() <= 1, "clear {px:?}");
            }
        }
    }

    /// On the card: the gamma's draw puts each channel of the picture to the power 1/gamma.
    #[test]
    fn the_gamma_draw_lightens_the_picture_by_its_curve() {
        let Some(host) = crate::host::host() else { return };
        let format = DXGI_FORMAT_R8G8B8A8_UNORM;
        let mut hud = Hud::new();
        assert!(hud.ready(host, format));
        // SAFETY: only this test reads the variable.
        unsafe { std::env::set_var("VICTORY_GAMMA", "2") };
        let list = host.new_list().unwrap();
        let cmds = &list.list;
        let mut back: Option<ID3D12Resource> = None;
        // SAFETY: plain creations, an open list, a buffer mapped after the list ran.
        unsafe {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: 2,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                ..Default::default()
            };
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_RENDER_TARGET, None, &mut back).unwrap();
            let back = back.unwrap();
            cmds.ClearRenderTargetView(host.rtv(Some(&back), None), &[0.25, 0.25, 0.25, 1.0], None);
            cmds.ResourceBarrier(&[transition(&back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
            hud.grade(host, &list, &back, (2, 1), format);
            std::env::remove_var("VICTORY_GAMMA");
            cmds.ResourceBarrier(&[transition(&back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let mut read: Option<ID3D12Resource> = None;
            let buffer = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: 256,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let readback = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
            host.device.CreateCommittedResource(&readback, D3D12_HEAP_FLAG_NONE, &buffer, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut read).unwrap();
            let read = read.unwrap();
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&read),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: format, Width: 2, Height: 1, Depth: 1, RowPitch: 256 },
                    },
                },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            cmds.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.close();
            host.execute(&[&list]);
            host.device.GetDeviceRemovedReason().unwrap();
            let mut mapped = std::ptr::null_mut();
            read.Map(0, None, Some(&mut mapped)).unwrap();
            let px: [u8; 8] = std::slice::from_raw_parts(mapped.cast::<u8>(), 8).try_into().unwrap();
            read.Unmap(0, None);
            eprintln!("0.25 at gamma 2: {px:?}");
            // 0.25 stored as 64; to the power 1/2: 0.5, 128.
            for i in [0, 1, 2, 4, 5, 6] {
                assert!((i32::from(px[i]) - 128).abs() <= 2, "{px:?}");
            }
        }
    }

    #[test]
    fn bytes_are_premultiplied_rows() {
        let mut c = Canvas::new(3, 2);
        c.rect(0.0, 0.0, 3.0, 2.0, 0.0, rgb(0xFF_FFFF, 0.5));
        let bytes = c.rgba8(256);
        assert_eq!(bytes.len(), 512);
        assert_eq!(&bytes[..4], &[128, 128, 128, 128]);
        assert_eq!(&bytes[256..260], &[128, 128, 128, 128]);
        assert_eq!(bytes[12], 0);
    }
}
