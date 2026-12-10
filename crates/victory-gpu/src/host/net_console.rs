//! The multiplayer console (F8): a line to type `/connect <ip:port>`, `/help`, or a chat message
//! ([`crate::net`] runs them), above it what was said. F8 shows and hides it while our window has the
//! focus; Enter runs the line, Esc or F8 closes, Up/Down bring back what was typed, PageUp/PageDown scroll,
//! Tab completes a command, Ctrl+V pastes. Characters come from the player's keyboard layout ([`layout`]:
//! AZERTY included, with Shift, AltGr, Caps Lock and accents typed with a dead key).
//! While it is shown the title gets no keyboard nor mouse buttons (`crate::CONSOLE_OPEN`), and after it
//! closes none until the keys that closed it are let go (an Esc that closed it does not pause the game).
//! While it is closed and a server is joined, a small box on the left says who is there, how far and
//! which way (a clock's hours: 12 ahead, 3 on the right), and the last messages for a few seconds.
//! On a server, on the right: a radar turned with the player (ahead up; the others as arrows that point
//! where they look, the server's places and zones in their colours; the far ones on its edge), under it
//! the lines the server's extensions keep on the screen, and their announcements across the top.
//! Drawn by [`super::hud`], only when what it shows changes (the game is short of processor time).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, HKL, MAPVK_VK_TO_VSC, MapVirtualKeyExW, ToUnicodeEx, VK_BACK, VK_CAPITAL,
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F8, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_MENU, VK_NEXT,
    VK_NUMLOCK, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_SHIFT, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::Host;
use super::hud::{self, Align, Canvas, Colour, Face, Fonts, Hud, Slot, font, theme};
use crate::net::{self, Mark, Pose, Remote, Status, Tone};

/// The console's size, in pixels of a 1080-line picture.
const CONSOLE_W: f32 = 1100.0;
const CONSOLE_H: f32 = 520.0;
/// The most characters on the typed line.
const MOST_TYPED: usize = 240;
/// How long a message stays in the box shown with the console closed.
const RECENT: Duration = Duration::from_secs(12);
/// The commands Tab completes.
const COMMANDS: [&str; 10] = ["/connect ", "/disconnect", "/name ", "/players", "/say ", "/pos", "/ping", "/clear", "/radar", "/help"];

/// The radar's size, in pixels of a 1080-line picture, and how far it sees on foot and in a vehicle.
const RADAR_D: f32 = 230.0;
const RANGE_FOOT: f32 = 200.0;
const RANGE_CAR: f32 = 450.0;
/// How often the server's pictures are worked out again (the player moves; each costs processor time
/// only when one of its pixels moved).
const SERVER_EVERY: Duration = Duration::from_millis(100);
/// The other players on the radar (as seen: a light blue).
const PLAYER_SEEN: u32 = 0x5A_B4FF;

/// Lighter than the theme's text, for what other players say.
const CHAT: Colour = hud::rgb(0xC8_C8CC, 1.0);
const GOOD: Colour = hud::rgb(0x6F_A37A, 1.0);

/// The console is shown: the key thread turns keys into characters.
static TYPING: AtomicBool = AtomicBool::new(false);

enum Ev {
    Key(u16),
    Text(String),
    Paste,
}

fn ours_in_front() -> bool {
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

fn held(vk: u16) -> bool {
    // SAFETY: a plain query.
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}

/// Keys that repeat while held (as in a text field).
fn repeats(vk: u16) -> bool {
    !matches!(vk, VK_F8 | VK_RETURN | VK_ESCAPE | VK_UP | VK_DOWN | VK_TAB | VK_PRIOR | VK_NEXT | VK_CAPITAL | VK_NUMLOCK)
}

/// A dead key's accent on the next letter (`^` then `e` gives `ê`); otherwise both.
fn compose(dead: char, typed: &str) -> String {
    let mut chars = typed.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return format!("{dead}{typed}") };
    if c == ' ' {
        return dead.to_string();
    }
    const TABLE: [(char, &str, &str); 6] = [
        ('^', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        ('¨', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
        ('`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        ('´', "aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ"),
        ('\'', "aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ"),
        ('~', "aonAON", "ãõñÃÕÑ"),
    ];
    for (d, from, to) in TABLE {
        if d == dead
            && let Some(i) = from.chars().position(|x| x == c)
            && let Some(out) = to.chars().nth(i)
        {
            return out.to_string();
        }
    }
    format!("{dead}{c}")
}

/// The keyboard layout text is typed with. `VICTORY_IME_ENGLISH` gives the game's window the en-US layout
/// (an AZERTY keyboard's Z, Q, S, D then move as W, A, S, D): the text then follows the player's own
/// layout, Windows' default input language, so that what is typed is what the keys say (digits, '.' and
/// ':' of an address included). Otherwise the game window's.
fn layout() -> HKL {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETDEFAULTINPUTLANG, SystemParametersInfoW};
    let english = std::env::var("VICTORY_IME_ENGLISH").is_ok_and(|v| matches!(v.trim(), "1" | "true" | "on" | "yes"));
    // SAFETY: plain queries; room for the answer.
    unsafe {
        if english {
            let mut own: HKL = std::ptr::null_mut();
            if SystemParametersInfoW(SPI_GETDEFAULTINPUTLANG, 0, (&raw mut own).cast(), 0) != 0 && !own.is_null() {
                return own;
            }
        }
        GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut()))
    }
}

/// What key `vk` types with [`layout`] and the modifiers held, if anything.
fn typed(vk: u16, shift: bool, altgr: bool, dead: &mut Option<char>) -> Option<String> {
    let mut state = [0u8; 256];
    if shift {
        state[usize::from(VK_SHIFT)] = 0x80;
        state[usize::from(VK_LSHIFT)] = 0x80;
    }
    if altgr {
        for k in [VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU] {
            state[usize::from(k)] = 0x80;
        }
    }
    // SAFETY: plain queries; the state's 256 bytes and the buffer's 8 characters are ours.
    unsafe {
        for toggle in [VK_CAPITAL, VK_NUMLOCK] {
            if GetKeyState(i32::from(toggle)) & 1 != 0 {
                state[usize::from(toggle)] = 0x01;
            }
        }
        state[usize::from(vk)] = 0x80;
        let layout = layout();
        let scan = MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, layout);
        let mut buf = [0u16; 8];
        // Flag 4: the system's keyboard state (a dead key pending for the game's window) is left alone.
        let n = ToUnicodeEx(u32::from(vk), scan, state.as_ptr(), buf.as_mut_ptr(), buf.len() as i32, 4, layout);
        if n < 0 {
            *dead = char::from_u32(u32::from(buf[0]));
            return None;
        }
        if n == 0 {
            return None;
        }
        let text: String = String::from_utf16_lossy(&buf[..n as usize]).chars().filter(|c| !c.is_control()).collect();
        if text.is_empty() {
            return None;
        }
        Some(match dead.take() {
            Some(d) => compose(d, &text),
            None => text,
        })
    }
}

/// Keys newly pressed (and held ones repeating while the console is shown), and what they type, gathered
/// every 8 ms on a thread of their own: a frame lasts 40 ms and more.
fn events() -> &'static Mutex<Vec<Ev>> {
    static EVENTS: OnceLock<Mutex<Vec<Ev>>> = OnceLock::new();
    EVENTS.get_or_init(|| {
        let _ = std::thread::Builder::new().name("console keys".into()).spawn(|| {
            let mut was = [false; 256];
            let mut pressed_at = [Instant::now(); 256];
            let mut repeated_at = [Instant::now(); 256];
            let mut dead: Option<char> = None;
            let mut was_typing = false;
            let mut stale = [false; 256];
            loop {
                std::thread::sleep(Duration::from_millis(8));
                let ours = ours_in_front();
                let typing = TYPING.load(Ordering::Relaxed);
                if !typing {
                    // Closed: only F8 is watched (the game is short of processor time).
                    dead = None;
                    let down = ours && held(VK_F8);
                    let i = usize::from(VK_F8);
                    if down && !was[i] {
                        events().lock().unwrap_or_else(|e| e.into_inner()).push(Ev::Key(VK_F8));
                    }
                    was[i] = down;
                    was_typing = false;
                    continue;
                }
                if !was_typing {
                    // Just opened: keys already held (Z to walk, F8 itself) type nothing, nor repeat, until
                    // they are let go.
                    was_typing = true;
                    for vk in 0x08..=0xFE_u16 {
                        let i = usize::from(vk);
                        stale[i] = ours && held(vk);
                        was[i] = stale[i];
                    }
                    continue;
                }
                let ctrl = held(VK_LCONTROL) || held(VK_RCONTROL);
                let altgr = held(VK_RMENU);
                let shift = held(VK_LSHIFT) || held(VK_RSHIFT);
                let alt = held(VK_LMENU);
                let now = Instant::now();
                for vk in 0x08..=0xFE_u16 {
                    // The generic Shift, Ctrl and Alt: their left and right keys are reported.
                    if (0x10..=0x12).contains(&vk) {
                        continue;
                    }
                    let i = usize::from(vk);
                    let down = ours && held(vk);
                    if stale[i] {
                        stale[i] = down;
                        was[i] = down;
                        continue;
                    }
                    let fresh = down && !was[i];
                    if fresh {
                        (pressed_at[i], repeated_at[i]) = (now, now);
                    }
                    let repeat = !fresh
                        && down
                        && typing
                        && repeats(vk)
                        && now - pressed_at[i] > Duration::from_millis(450)
                        && now - repeated_at[i] >= Duration::from_millis(35);
                    if repeat {
                        repeated_at[i] = now;
                    }
                    was[i] = down;
                    if !fresh && !repeat {
                        continue;
                    }
                    let mut out = events().lock().unwrap_or_else(|e| e.into_inner());
                    // AltGr is reported as left Ctrl and right Alt: it types, Ctrl alone does not.
                    let shortcut = (ctrl && !altgr) || alt;
                    if shortcut {
                        if fresh && ctrl && vk == u16::from(b'V') {
                            out.push(Ev::Paste);
                        } else {
                            out.push(Ev::Key(vk));
                        }
                        continue;
                    }
                    out.push(Ev::Key(vk));
                    if let Some(text) = typed(vk, shift, altgr, &mut dead) {
                        out.push(Ev::Text(text));
                    }
                }
            }
        });
        Mutex::new(Vec::new())
    })
}

/// The clipboard's text, its first line.
fn clipboard() -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: the clipboard opened and closed here; its text read while locked, up to its terminating 0.
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 || OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut text = None;
        let data = GetClipboardData(CF_UNICODETEXT);
        if !data.is_null() {
            let p = GlobalLock(data).cast::<u16>();
            if !p.is_null() {
                let mut n = 0;
                while n < 4096 && *p.add(n) != 0 {
                    n += 1;
                }
                text = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                let _ = GlobalUnlock(data);
            }
        }
        let _ = CloseClipboard();
        text.map(|t| t.lines().next().unwrap_or("").chars().filter(|c| !c.is_control()).collect())
    }
}

/// What the box shown with the console closed says: its lines and their colours.
type Rows = Vec<(String, Colour)>;

pub(super) struct NetConsole {
    shown: bool,
    /// Closed, but the title gets no input until the keys that closed it are up.
    letting_go: bool,
    typed: Vec<char>,
    cursor: usize,
    history: Vec<String>,
    /// While Up/Down go through the history: where.
    browsing: Option<usize>,
    /// Lines scrolled up from the newest.
    scroll: usize,
    changed: bool,
    /// [`net::version`] when last drawn.
    seen: u64,
    /// The box shown with the console closed: what it says, and when that was last worked out.
    rows: Rows,
    rows_at: Instant,
    /// Whether our pictures are drawn at all (the hud could be made): without them F8 opens nothing.
    painted: bool,
    /// The first frame, and whether `VICTORY_NET_AUTORUN`'s lines are behind us.
    began: Instant,
    autorun_done: bool,
    /// The server's pictures as drawn: the radar, the announcement, the extensions' lines (and that
    /// box's width), and when they were last worked out.
    radar: Option<Plan>,
    notice: Option<String>,
    notice_w: u32,
    server_rows: Rows,
    server_rows_w: u32,
    server_at: Instant,
}

/// Something on the radar, in its pixels.
#[derive(Clone, Debug, PartialEq)]
enum Blip {
    Zone { x: i32, y: i32, r: i32, color: u32 },
    Point { x: i32, y: i32, color: u32, label: Option<String> },
    /// `turn`: where they look from where the player looks, in steps of 5° (counter-clockwise).
    Player { x: i32, y: i32, turn: i32, label: Option<String>, car: bool },
}

/// The radar's picture: north's direction (steps of 3°), its reach in metres, what is on it. Rounded so
/// that it is made again only when something on it moved by a pixel.
#[derive(Clone, Debug, PartialEq)]
struct Plan {
    north: i32,
    range: u32,
    blips: Vec<Blip>,
}

/// What the radar of diameter `d` shows around `me`, ahead up.
fn plan(marks: &[Mark], players: &[Remote], me: Pose, d: f32, k: f32) -> Plan {
    let r = d / 2.0;
    let range = if me.vehicle { RANGE_CAR } else { RANGE_FOOT };
    let per_m = (r - 10.0 * k) / range;
    let edge = r - 9.0 * k;
    // Heading: counter-clockwise from north (+y). Ahead is (-sin, cos), the left (-cos, -sin).
    let (sin, cos) = me.heading.to_radians().sin_cos();
    let place = |x: f32, y: f32| {
        let (dx, dy) = (x - me.x, y - me.y);
        let ahead = -dx * sin + dy * cos;
        let left = -dx * cos - dy * sin;
        (r - left * per_m, r - ahead * per_m)
    };
    let past_edge = |(x, y): (f32, f32)| {
        let (ox, oy) = (x - r, y - r);
        let far = ox.hypot(oy);
        (far > edge).then(|| (r + ox / far * edge, r + oy / far * edge))
    };
    let px = |v: f32| v.round() as i32;
    let mut blips = Vec::new();
    for m in marks {
        let (x, y) = place(m.x, m.y);
        let reach = m.radius * per_m;
        if reach >= 3.0 * k && (x - r).hypot(y - r) - reach < r {
            blips.push(Blip::Zone { x: px(x), y: px(y), r: px(reach), color: m.color });
            continue;
        }
        // (A zone wholly off the radar has its centre past the edge.)
        match past_edge((x, y)) {
            None => blips.push(Blip::Point { x: px(x), y: px(y), color: m.color, label: (!m.label.is_empty()).then(|| m.label.clone()) }),
            // An extension's mark (a checkpoint, a goal) stays on the edge, the way to it.
            Some((ex, ey)) if m.id < victory_net::MAP_MARKS => blips.push(Blip::Point { x: px(ex), y: px(ey), color: m.color, label: None }),
            Some(_) => {}
        }
    }
    for p in players {
        let Some(q) = p.pose else { continue };
        let at = place(q.x, q.y);
        let turn = ((q.heading - me.heading) / 5.0).round() as i32;
        let ((x, y), label) = match past_edge(at) {
            None => (at, Some(p.name.clone())),
            Some(e) => (e, None),
        };
        blips.push(Blip::Player { x: px(x), y: px(y), turn: turn.rem_euclid(72), label, car: q.vehicle });
    }
    Plan { north: ((me.heading / 3.0).round() as i32).rem_euclid(120), range: range as u32, blips }
}

/// An arrow of half-length `size` at `at`, pointing `turn` degrees counter-clockwise from up.
fn arrow(c: &mut Canvas, (x, y): (f32, f32), turn: f32, size: f32, colour: Colour) {
    let (s, co) = turn.to_radians().sin_cos();
    let (dx, dy) = (-s, -co);
    let (sx, sy) = (-dy, dx);
    let tip = (x + dx * size, y + dy * size);
    let back = (x - dx * size * 0.6, y - dy * size * 0.6);
    c.triangle([tip, (back.0 + sx * size * 0.75, back.1 + sy * size * 0.75), (back.0 - sx * size * 0.75, back.1 - sy * size * 0.75)], colour);
}

fn radar_picture(fonts: &mut Fonts, k: f32, d: f32, plan: &Plan) -> Canvas {
    let side = d.ceil() as u32;
    let mut c = Canvas::new(side, side);
    let r = d / 2.0;
    c.rect(0.0, 0.0, d, d, r, theme::PANEL.alpha(0.78));
    for part in [1.0 / 3.0, 2.0 / 3.0] {
        let rr = (r - 10.0 * k) * part;
        c.outline(r - rr, r - rr, 2.0 * rr, 2.0 * rr, rr, k, theme::PANEL_EDGE);
    }
    for b in &plan.blips {
        if let Blip::Zone { x, y, r: zr, color } = b {
            let (x, y, zr) = (*x as f32, *y as f32, *zr as f32);
            c.rect(x - zr, y - zr, 2.0 * zr, 2.0 * zr, zr, hud::seen_rgb(*color, 0.22));
            c.outline(x - zr, y - zr, 2.0 * zr, 2.0 * zr, zr, 1.5 * k, hud::seen_rgb(*color, 0.85));
        }
    }
    let label_font = font(Face::Ui, 13.0 * k, 600);
    for b in &plan.blips {
        if let Blip::Point { x, y, color, label } = b {
            let (x, y, s) = (*x as f32, *y as f32, 4.5 * k);
            c.rect(x - s - k, y - s - k, 2.0 * (s + k), 2.0 * (s + k), s + k, theme::SHADOW);
            c.rect(x - s, y - s, 2.0 * s, 2.0 * s, s, hud::seen_rgb(*color, 1.0));
            if let Some(l) = label {
                c.text_shadowed(fonts, x + s + 4.0 * k, y - 9.0 * k, l, label_font, theme::TEXT, Align::Left);
            }
        }
    }
    let blue = hud::seen_rgb(PLAYER_SEEN, 1.0);
    for b in &plan.blips {
        if let Blip::Player { x, y, turn, label, car } = b {
            let (x, y, turn) = (*x as f32, *y as f32, *turn as f32 * 5.0);
            if *car {
                c.outline(x - 10.0 * k, y - 10.0 * k, 20.0 * k, 20.0 * k, 4.0 * k, 1.5 * k, blue.alpha(0.8));
            }
            arrow(&mut c, (x, y), turn, 9.0 * k, theme::SHADOW);
            arrow(&mut c, (x, y), turn, 7.0 * k, blue);
            if let Some(l) = label {
                c.text_shadowed(fonts, x + 11.0 * k, y - 9.0 * k, l, label_font, CHAT, Align::Left);
            }
        }
    }
    // The player, ahead up; north on the rim; the reach.
    arrow(&mut c, (r, r), 0.0, 10.0 * k, theme::SHADOW);
    arrow(&mut c, (r, r), 0.0, 8.0 * k, theme::TEXT);
    let (s, co) = (plan.north as f32 * 3.0).to_radians().sin_cos();
    let rim = r - 15.0 * k;
    c.text_shadowed(fonts, r + s * rim, r - co * rim - 11.0 * k, "N", font(Face::Narrow, 20.0 * k, 400), theme::ACCENT, Align::Centre);
    c.text(fonts, r, d - 34.0 * k, &format!("{} m", plan.range), font(Face::Ui, 12.0 * k, 600), theme::DIM, Align::Centre);
    c.clip_circle(r, r, r);
    c.outline(0.0, 0.0, d, d, r, 1.5 * k, theme::PANEL_EDGE);
    c
}

/// `text` cut with "…" to fit `most` pixels.
fn fit(fonts: &mut Fonts, text: &str, f: hud::Font, most: f32) -> String {
    if fonts.measure(text, f).0 <= most {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    // The longest start that fits, found by halves.
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>() + "…";
        if fonts.measure(&t, f).0 <= most { lo = mid } else { hi = mid - 1 }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// The server's announcement, across the top of the screen.
fn notice_picture(fonts: &mut Fonts, k: f32, text: &str, most_w: f32) -> Canvas {
    let f = font(Face::Narrow, 34.0 * k, 400);
    let text = fit(fonts, text, f, most_w - 60.0 * k);
    let (tw, th) = fonts.measure(&text, f);
    let (w, h) = (tw + 60.0 * k, th + 28.0 * k);
    let mut c = Canvas::new(w as u32, h as u32);
    c.rect(0.0, 0.0, w, h, 10.0 * k, theme::PANEL.alpha(0.85));
    c.outline(0.0, 0.0, w, h, 10.0 * k, 1.5 * k, theme::PANEL_EDGE);
    c.rect(w / 2.0 - 24.0 * k, 0.0, 48.0 * k, 3.0 * k, 1.5 * k, theme::ACCENT);
    c.text_shadowed(fonts, w / 2.0, 14.0 * k, &text, f, theme::TEXT, Align::Centre);
    c
}

impl NetConsole {
    pub(super) fn new() -> NetConsole {
        let _ = events();
        crate::CONSOLE_OPEN.store(false, Ordering::Relaxed);
        NetConsole {
            shown: false,
            letting_go: false,
            typed: Vec::new(),
            cursor: 0,
            history: Vec::new(),
            browsing: None,
            scroll: 0,
            changed: true,
            seen: 0,
            rows: Vec::new(),
            rows_at: Instant::now(),
            painted: false,
            began: Instant::now(),
            autorun_done: false,
            radar: None,
            notice: None,
            notice_w: 0,
            server_rows: Rows::new(),
            server_rows_w: 0,
            server_at: Instant::now(),
        }
    }

    fn open(&mut self) {
        self.shown = true;
        self.letting_go = false;
        self.changed = true;
        self.scroll = 0;
        TYPING.store(true, Ordering::Relaxed);
        crate::CONSOLE_OPEN.store(true, Ordering::Relaxed);
        if self.history.is_empty() && net::view().lines.is_empty() {
            net::say("Console multijoueur. Tape /connect <ip:port> pour rejoindre un serveur, /help pour l'aide.", Tone::Plain);
        }
    }

    fn close(&mut self) {
        self.shown = false;
        self.letting_go = true;
        self.browsing = None;
        TYPING.store(false, Ordering::Relaxed);
    }

    fn insert(&mut self, text: &str) {
        for c in text.chars() {
            if self.typed.len() >= MOST_TYPED {
                break;
            }
            self.typed.insert(self.cursor, c);
            self.cursor += 1;
        }
    }

    fn set_typed(&mut self, text: &str) {
        self.typed = text.chars().take(MOST_TYPED).collect();
        self.cursor = self.typed.len();
    }

    fn complete(&mut self) {
        let now: String = self.typed.iter().collect();
        if !now.starts_with('/') || now.contains(' ') {
            return;
        }
        let low = now.to_lowercase();
        let found: Vec<&str> = COMMANDS.iter().copied().filter(|c| c.starts_with(&low)).collect();
        match found.as_slice() {
            [one] => self.set_typed(one),
            [] => {}
            many => net::say(format!("Possibles : {}", many.iter().map(|c| c.trim()).collect::<Vec<_>>().join("  ")), Tone::Plain),
        }
    }

    /// A frame was presented: the keys pressed since the last one.
    pub(super) fn frame(&mut self) {
        if !self.autorun_done {
            self.autorun_done = net::autorun(self.began.elapsed());
        }
        let events = std::mem::take(&mut *events().lock().unwrap_or_else(|e| e.into_inner()));
        if self.letting_go && ![VK_ESCAPE, VK_RETURN, VK_F8].into_iter().any(held) {
            self.letting_go = false;
            if !self.shown {
                crate::CONSOLE_OPEN.store(false, Ordering::Relaxed);
            }
        }
        let other_menu = crate::SETTINGS_MENU_OPEN.load(Ordering::Relaxed) || crate::KEYS_MENU_OPEN.load(Ordering::Relaxed);
        // The F1 or F2 menu opened: this one goes.
        if self.shown && other_menu {
            self.close();
            self.letting_go = false;
            crate::CONSOLE_OPEN.store(false, Ordering::Relaxed);
        }
        for ev in events {
            if !self.shown {
                if matches!(ev, Ev::Key(VK_F8)) && !other_menu {
                    if self.painted {
                        self.open();
                    } else {
                        tracing::warn!("console (F8): our pictures cannot be drawn on this swap chain; not opened");
                    }
                }
                continue;
            }
            self.changed = true;
            match ev {
                Ev::Key(VK_F8 | VK_ESCAPE) => self.close(),
                Ev::Key(VK_RETURN) => {
                    let line: String = std::mem::take(&mut self.typed).into_iter().collect();
                    self.cursor = 0;
                    self.browsing = None;
                    self.scroll = 0;
                    let line = line.trim().to_owned();
                    if !line.is_empty() {
                        if self.history.last() != Some(&line) {
                            self.history.push(line.clone());
                            if self.history.len() > 50 {
                                self.history.remove(0);
                            }
                        }
                        net::command(&line);
                    }
                }
                Ev::Key(VK_BACK) if self.cursor > 0 => {
                    self.cursor -= 1;
                    self.typed.remove(self.cursor);
                }
                Ev::Key(VK_DELETE) if self.cursor < self.typed.len() => {
                    self.typed.remove(self.cursor);
                }
                Ev::Key(VK_LEFT) => self.cursor = self.cursor.saturating_sub(1),
                Ev::Key(VK_RIGHT) => self.cursor = (self.cursor + 1).min(self.typed.len()),
                Ev::Key(VK_HOME) => self.cursor = 0,
                Ev::Key(VK_END) => self.cursor = self.typed.len(),
                Ev::Key(VK_UP) if !self.history.is_empty() => {
                    let at = self.browsing.map_or(self.history.len() - 1, |i| i.saturating_sub(1));
                    self.browsing = Some(at);
                    let line = self.history[at].clone();
                    self.set_typed(&line);
                }
                Ev::Key(VK_DOWN) => match self.browsing {
                    Some(i) if i + 1 < self.history.len() => {
                        self.browsing = Some(i + 1);
                        let line = self.history[i + 1].clone();
                        self.set_typed(&line);
                    }
                    Some(_) => {
                        self.browsing = None;
                        self.set_typed("");
                    }
                    None => {}
                },
                Ev::Key(VK_PRIOR) => self.scroll += 5,
                Ev::Key(VK_NEXT) => self.scroll = self.scroll.saturating_sub(5),
                Ev::Key(VK_TAB) => self.complete(),
                Ev::Key(_) => {}
                Ev::Text(text) => self.insert(&text),
                Ev::Paste => {
                    if let Some(text) = clipboard() {
                        self.insert(&text);
                    }
                }
            }
        }
        if !self.shown && !self.letting_go {
            crate::CONSOLE_OPEN.store(false, Ordering::Relaxed);
        }
    }

    /// Puts the console, or with it closed the players' box, on the picture this frame.
    pub(super) fn paint(&mut self, hud: &mut Hud, host: &Host, (width, height): (u32, u32)) {
        self.painted = true;
        let k = hud::scale(height);
        self.paint_server(hud, host, (width, height), k);
        let version = net::version();
        if self.shown {
            let at = ((14.0 * k) as i32, (70.0 * k) as i32);
            let moved = version != self.seen;
            if !std::mem::take(&mut self.changed) && !moved && hud.keep(Slot::Console, at) {
                return;
            }
            self.seen = version;
            let Some(fonts) = hud.fonts.as_mut() else { return };
            let w = (CONSOLE_W * k).min(width as f32 - 28.0 * k);
            let picture = self.picture(fonts, k, w);
            hud.put(host, Slot::Console, &picture, at);
            return;
        }
        // Closed: the box, worked out again when something changed or four times a second (distances).
        let at = ((14.0 * k) as i32, (height as f32 * 0.30) as i32);
        if version != self.seen || self.rows_at.elapsed() > Duration::from_millis(250) || self.changed {
            self.seen = version;
            self.rows_at = Instant::now();
            let rows = Self::rows();
            if rows != self.rows || self.changed {
                self.changed = false;
                self.rows = rows;
                if self.rows.is_empty() {
                    return;
                }
                let Some(fonts) = hud.fonts.as_mut() else { return };
                let picture = Self::players_picture(fonts, k, &self.rows);
                hud.put(host, Slot::NetOverlay, &picture, at);
                return;
            }
        }
        if !self.rows.is_empty() {
            hud.keep(Slot::NetOverlay, at);
        }
    }

    /// The server's pictures: the radar on the right, under it its extensions' lines, its announcement
    /// at the top (not over the console). Worked out ten times a second, made again only when changed.
    fn paint_server(&mut self, hud: &mut Hud, host: &Host, (width, height): (u32, u32), k: f32) {
        let d = (RADAR_D * k).round();
        let radar_at = ((width as f32 - 14.0 * k - d) as i32, (height as f32 * 0.30) as i32);
        if self.server_at.elapsed() >= SERVER_EVERY {
            self.server_at = Instant::now();
            let v = net::view();
            let online = v.status == Status::Online;
            let plan = match v.me {
                Some(me) if online && net::radar_on() => Some(plan(&v.marks, &v.players, me, d, k)),
                _ => None,
            };
            if plan != self.radar {
                if let (Some(p), Some(fonts)) = (&plan, hud.fonts.as_mut()) {
                    let picture = radar_picture(fonts, k, d, p);
                    hud.put(host, Slot::Radar, &picture, radar_at);
                }
                self.radar = plan;
            }
            let notice = v.notice.filter(|_| online && !self.shown);
            if notice != self.notice {
                if let (Some(text), Some(fonts)) = (&notice, hud.fonts.as_mut()) {
                    let picture = notice_picture(fonts, k, text, width as f32 * 0.8);
                    self.notice_w = picture.w;
                    hud.put(host, Slot::Notice, &picture, (0, 0));
                }
                self.notice = notice;
            }
            let rows: Rows = if online { v.hud.into_iter().map(|(_, text)| (text, theme::TEXT)).collect() } else { Rows::new() };
            if rows != self.server_rows {
                if let (false, Some(fonts)) = (rows.is_empty(), hud.fonts.as_mut()) {
                    let picture = Self::players_picture(fonts, k, &rows);
                    self.server_rows_w = picture.w;
                    hud.put(host, Slot::ServerHud, &picture, (0, 0));
                }
                self.server_rows = rows;
            }
        }
        // Each frame: where they go (the lines under the radar, or in its place).
        if self.radar.is_some() {
            hud.keep(Slot::Radar, radar_at);
        }
        if self.notice.is_some() {
            hud.keep(Slot::Notice, (((width - self.notice_w.min(width)) / 2) as i32, (height as f32 * 0.14) as i32));
        }
        if !self.server_rows.is_empty() {
            let y = if self.radar.is_some() { radar_at.1 + d as i32 + (10.0 * k) as i32 } else { radar_at.1 };
            hud.keep(Slot::ServerHud, (width as i32 - (14.0 * k) as i32 - self.server_rows_w as i32, y));
        }
    }

    /// The lines of the box shown with the console closed: nothing while not joined and no recent message.
    fn rows() -> Rows {
        let v = net::view();
        let mut rows = Rows::new();
        if v.status == Status::Online {
            rows.push((format!("{} · {} joueur(s) avec toi", v.server, v.players.len()), theme::ACCENT));
            for p in &v.players {
                let place = match (v.me, p.pose) {
                    (Some(me), Some(them)) => {
                        let d = me.distance(&them);
                        let d = if d < 1000.0 { format!("{d:.0} m") } else { format!("{:.1} km", d / 1000.0).replace('.', ",") };
                        format!("{d} · à {} h", net::clock(me.bearing_to(&them)))
                    }
                    _ => "…".to_owned(),
                };
                let car = if p.pose.is_some_and(|q| q.vehicle) { " · en véhicule" } else { "" };
                rows.push((format!("{}   {place}{car}", p.name), CHAT));
            }
        }
        let recent: Vec<_> = v.lines.iter().filter(|l| l.tone != Tone::Typed && l.at.elapsed() < RECENT).collect();
        for l in recent.iter().skip(recent.len().saturating_sub(5)) {
            rows.push((l.text.clone(), colour(l.tone)));
        }
        rows
    }

    fn players_picture(fonts: &mut Fonts, k: f32, rows: &Rows) -> Canvas {
        let row = 28.0 * k;
        let f = font(Face::Ui, 18.0 * k, 600);
        let widest = rows.iter().map(|(t, _)| fonts.measure(t, f).0).fold(0.0, f32::max);
        let w = (widest + 32.0 * k).clamp(200.0 * k, 900.0 * k);
        let h = rows.len() as f32 * row + 16.0 * k;
        let mut c = Canvas::new(w as u32, h as u32);
        c.rect(0.0, 0.0, w, h, 8.0 * k, theme::PANEL.alpha(0.8));
        let mut y = 8.0 * k;
        for (text, colour) in rows {
            let (_, th) = fonts.measure(text, f);
            c.text_shadowed(fonts, 16.0 * k, y + (row - th) / 2.0, text, f, *colour, Align::Left);
            y += row;
        }
        c
    }

    fn picture(&self, fonts: &mut Fonts, k: f32, w: f32) -> Canvas {
        let h = CONSOLE_H * k;
        let mut c = Canvas::new(w as u32, h as u32);
        c.rect(0.0, 0.0, w, h, 10.0 * k, theme::PANEL);
        c.outline(0.0, 0.0, w, h, 10.0 * k, 1.5 * k, theme::PANEL_EDGE);
        let v = net::view();
        // The title, the connection on the right, a line of keys under.
        c.text(fonts, 24.0 * k, 12.0 * k, "CONSOLE MULTIJOUEUR", font(Face::Narrow, 32.0 * k, 400), theme::TEXT, Align::Left);
        c.rect(24.0 * k, 52.0 * k, 48.0 * k, 3.0 * k, 1.5 * k, theme::ACCENT);
        let (status, status_colour) = match v.status {
            Status::Off => (format!("Hors ligne · {}", v.name), theme::DIM),
            Status::Connecting => (format!("Connexion à {}…", v.server), theme::WARN),
            Status::Online => {
                let ping = v.ping_ms.map(|ms| format!(" · {ms} ms")).unwrap_or_default();
                (format!("En ligne : {} · {} joueur(s) avec toi · {}{ping}", v.server, v.players.len(), v.name), GOOD)
            }
        };
        c.text(fonts, w - 24.0 * k, 22.0 * k, &status, font(Face::Ui, 18.0 * k, 600), status_colour, Align::Right);
        let keys = "Entrée : valider · ↑ ↓ : déjà tapé · Tab : compléter · Pg↑ Pg↓ : défiler · Ctrl+V : coller · Échap ou F8 : fermer";
        c.text(fonts, 24.0 * k, 62.0 * k, keys, font(Face::Ui, 15.0 * k, 400), theme::DIM, Align::Left);
        // What was said, the newest at the bottom.
        let row = 25.0 * k;
        let top = 92.0 * k;
        let bottom = h - 66.0 * k;
        let fit = (((bottom - top) / row) as usize).max(1);
        let total = v.lines.len();
        let scroll = self.scroll.min(total.saturating_sub(fit));
        let end = total - scroll;
        let first = end.saturating_sub(fit);
        let line_font = font(Face::Ui, 18.0 * k, 400);
        let mut y = bottom - (end - first) as f32 * row;
        for l in &v.lines[first..end] {
            c.text(fonts, 24.0 * k, y, &l.text, line_font, colour(l.tone), Align::Left);
            y += row;
        }
        hud::scroll_bar(&mut c, k, top, bottom, first, fit, total);
        // The line typed, the caret where it is; a long line shows the part around the caret.
        let (bx, by, bw, bh) = (16.0 * k, h - 54.0 * k, w - 32.0 * k, 40.0 * k);
        c.rect(bx, by, bw, bh, 6.0 * k, theme::KEYCAP);
        c.outline(bx, by, bw, bh, 6.0 * k, 1.5 * k, theme::ACCENT.alpha(0.8));
        let typed_font = font(Face::Ui, 20.0 * k, 400);
        let tx = bx + 14.0 * k;
        let ty = by + 7.0 * k;
        if self.typed.is_empty() {
            c.text(fonts, tx, ty, "Tape /connect <ip:port>, /help, ou un message pour les autres joueurs…", typed_font, theme::DIM, Align::Left);
            c.rect(tx, by + 8.0 * k, 2.0 * k, bh - 16.0 * k, 0.0, CHAT);
            return c;
        }
        let room = (bw - 40.0 * k) / (0.55 * 20.0 * k);
        let start = self.cursor.saturating_sub(room as usize);
        let shown: String = self.typed[start..].iter().take(room as usize + 8).collect();
        let before: String = self.typed[start..self.cursor].iter().collect();
        c.text(fonts, tx, ty, &shown, typed_font, CHAT, Align::Left);
        let caret = if before.is_empty() { 0.0 } else { fonts.measure(&before, typed_font).0 };
        c.rect(tx + caret + k, by + 8.0 * k, 2.0 * k, bh - 16.0 * k, 0.0, theme::ACCENT);
        c
    }
}

fn colour(tone: Tone) -> Colour {
    match tone {
        Tone::Typed => theme::DIM,
        Tone::Plain => theme::TEXT,
        Tone::Chat => CHAT,
        Tone::Good => GOOD,
        Tone::Bad => theme::WARN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dead_keys_put_their_accent_on_the_next_letter() {
        assert_eq!(compose('^', "e"), "ê");
        assert_eq!(compose('¨', "i"), "ï");
        assert_eq!(compose('^', "E"), "Ê");
        assert_eq!(compose('^', " "), "^");
        assert_eq!(compose('^', "z"), "^z");
        assert_eq!(compose('`', "a"), "à");
    }

    /// The console and the players' box over a screenshot of the game, as BMP files (as the keys menu's
    /// previews): `VICTORY_HUD_PREVIEW=<folder>`, `VICTORY_HUD_BACKGROUND=<a 1920x1080 BMP, 24 or 32 bits>`;
    /// `cargo test -p victory-gpu --lib net_console -- --ignored`.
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
        let save = |name: &str, c: &Canvas, (ox, oy): (i32, i32)| {
            let mut px = background.clone();
            for y in 0..c.h {
                for x in 0..c.w {
                    let (sx, sy) = (ox + x as i32, oy + y as i32);
                    if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                        let i = sy as usize * w + sx as usize;
                        px[i] = c.over(x, y, px[i].map(hud::stored)).map(hud::seen);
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
                    file.extend([2, 1, 0].map(|i| (px[y * w + x][i].clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
                }
                file.resize(file.len() + row - w * 3, 0);
            }
            std::fs::write(out.join(format!("{name}.bmp")), file).unwrap();
        };
        net::preview_state();
        let mut fonts = Fonts::new().unwrap();
        let k = hud::scale(h as u32);
        let mut con = NetConsole::new();
        con.set_typed("/connect 192.168.1.15:7777");
        con.cursor = 9;
        let picture = con.picture(&mut fonts, k, (CONSOLE_W * k).min(w as f32 - 28.0 * k));
        save("hud-f8-console", &picture, ((14.0 * k) as i32, (70.0 * k) as i32));
        let rows = NetConsole::rows();
        assert!(rows.len() >= 3, "{rows:?}");
        let boxed = NetConsole::players_picture(&mut fonts, k, &rows);
        save("hud-f8-joueurs", &boxed, ((14.0 * k) as i32, (h as f32 * 0.30) as i32));
        // The radar, the extensions' lines under it, the announcement.
        let v = net::view();
        let d = (RADAR_D * k).round();
        let radar = radar_picture(&mut fonts, k, d, &plan(&v.marks, &v.players, v.me.unwrap(), d, k));
        let radar_at = ((w as f32 - 14.0 * k - d) as i32, (h as f32 * 0.30) as i32);
        save("hud-radar", &radar, radar_at);
        let lines: Rows = v.hud.iter().map(|(_, t)| (t.clone(), theme::TEXT)).collect();
        let boxed = NetConsole::players_picture(&mut fonts, k, &lines);
        save("hud-lignes-serveur", &boxed, (w as i32 - (14.0 * k) as i32 - boxed.w as i32, radar_at.1 + d as i32 + (10.0 * k) as i32));
        let notice = notice_picture(&mut fonts, k, v.notice.as_deref().unwrap(), w as f32 * 0.8);
        save("hud-annonce", &notice, (((w as u32 - notice.w) / 2) as i32, (h as f32 * 0.14) as i32));
    }

    /// What one radar picture costs on the CPU (it is made again at most 10 times a second, while
    /// the player turns or moves): `cargo test --release -p victory-gpu --lib radar_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn radar_cost() {
        let mut fonts = Fonts::new().unwrap();
        for h in [1080u32, 1440, 2160] {
            let k = hud::scale(h);
            let d = (RADAR_D * k).round();
            let mark = |id, x, y, radius, label: &str| Mark { id, x, y, z: 0.0, radius, color: 0x4cd08a, label: label.into() };
            let marks = [mark(1, 40.0, 40.0, 0.0, "Point d'essai"), mark(2, -60.0, 10.0, 25.0, "Zone d'essai"), mark(3, 900.0, 700.0, 12.0, "Arrivée")];
            let me = |heading| Pose { x: 0.0, y: 0.0, z: 0.0, heading, vehicle: false };
            let players = [Remote { id: 1, name: "Ami_Bot".into(), pose: Some(Pose { x: 15.0, y: 20.0, z: 0.0, heading: 90.0, vehicle: true }), heard: Instant::now() }];
            let n = 40u32;
            let began = Instant::now();
            let mut px = 0u64;
            for i in 0..n {
                let picture = radar_picture(&mut fonts, k, d, &plan(&marks, &players, me(i as f32 * 3.0), d, k));
                px += u64::from(picture.w * picture.h);
            }
            let each = began.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
            println!("{h}p : radar de {d} px, {each:.2} ms par image ({} px)", px / u64::from(n));
        }
    }

    #[test]
    fn the_radar_turns_with_the_player() {
        let k = 1.0;
        let d = RADAR_D;
        let r = d / 2.0;
        let pose = |x, y, heading| Pose { x, y, z: 0.0, heading, vehicle: false };
        let someone = |id, x, y, heading| Remote { id, name: format!("p{id}"), pose: Some(pose(x, y, heading)), heard: Instant::now() };
        let at = |b: &Blip| match b {
            Blip::Zone { x, y, .. } | Blip::Point { x, y, .. } | Blip::Player { x, y, .. } => (*x as f32, *y as f32),
        };
        // Facing north: one 50 m north is above, one 50 m east on the right.
        let players = [someone(1, 0.0, 50.0, 0.0), someone(2, 50.0, 0.0, 90.0)];
        let p = plan(&[], &players, pose(0.0, 0.0, 0.0), d, k);
        let (n, e) = (at(&p.blips[0]), at(&p.blips[1]));
        assert!((n.0 - r).abs() <= 1.0 && n.1 < r - 20.0, "{n:?}");
        assert!(e.0 > r + 20.0 && (e.1 - r).abs() <= 1.0, "{e:?}");
        // The second looks west (90° counter-clockwise of the player): its arrow turned 18 steps of 5°.
        assert!(matches!(p.blips[1], Blip::Player { turn: 18, label: Some(_), .. }));
        // Facing west (90): north is on the right, east behind (below).
        let p = plan(&[], &players, pose(0.0, 0.0, 90.0), d, k);
        let (n, e) = (at(&p.blips[0]), at(&p.blips[1]));
        assert!(n.0 > r + 20.0 && (n.1 - r).abs() <= 1.0, "{n:?}");
        assert!((e.0 - r).abs() <= 1.0 && e.1 > r + 20.0, "{e:?}");
        assert_eq!(p.north, 30);
        // Far: a player on the edge without a name; a place of the map left out, an extension's on the edge.
        let far = [someone(3, 0.0, 5000.0, 0.0)];
        let marks = [
            Mark { id: 7, x: 5000.0, y: 0.0, z: 0.0, radius: 12.0, color: 0xff0000, label: "CP".into() },
            Mark { id: victory_net::MAP_MARKS + 1, x: -5000.0, y: 0.0, z: 0.0, radius: 0.0, color: 0xffcc00, label: "Garage".into() },
            Mark { id: victory_net::MAP_MARKS + 2, x: 0.0, y: -30.0, z: 0.0, radius: 40.0, color: 0x00ff00, label: "Zone".into() },
        ];
        let p = plan(&marks, &far, pose(0.0, 0.0, 0.0), d, k);
        assert_eq!(p.blips.len(), 3, "{:?}", p.blips);
        assert!(matches!(p.blips[0], Blip::Point { label: None, .. }), "{:?}", p.blips[0]);
        let (x, y) = at(&p.blips[0]);
        assert!(x > r + 90.0 && (y - r).abs() <= 1.0, "{x} {y}");
        assert!(matches!(p.blips[1], Blip::Zone { r: 21, .. }), "{:?}", p.blips[1]);
        assert!(matches!(p.blips[2], Blip::Player { label: None, .. }));
        // In a vehicle it sees farther.
        let mut car = pose(0.0, 0.0, 0.0);
        car.vehicle = true;
        assert_eq!(plan(&[], &[], car, d, k).range, RANGE_CAR as u32);
    }

    #[test]
    fn typing_edits_at_the_caret_and_tab_completes() {
        let mut con = NetConsole::new();
        con.insert("/con");
        con.complete();
        assert_eq!(con.typed.iter().collect::<String>(), "/connect ");
        con.insert("1.2.3.4");
        con.cursor = 0;
        con.insert("x");
        assert_eq!(con.typed.iter().collect::<String>(), "x/connect 1.2.3.4");
        con.set_typed(&"a".repeat(MOST_TYPED + 10));
        assert_eq!(con.typed.len(), MOST_TYPED);
        con.insert("b");
        assert_eq!(con.typed.len(), MOST_TYPED);
    }
}
