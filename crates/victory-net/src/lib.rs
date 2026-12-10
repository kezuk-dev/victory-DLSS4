//! The multiplayer protocol of VIctory-Fusion: what `victory-server` and the layer's client (the F8
//! console, `victory-gpu`'s `net`) say to each other over one TCP connection.
//!
//! Lines of UTF-8 text ended by `\n`, fields apart by a tab: easy to read in a capture and to try by hand
//! (`telnet <server> 7777`). No line is longer than [`MAX_LINE`] bytes. Text fields (names, chat) never hold
//! a tab, a line end or another control character ([`clean_text`], [`clean_name`]).
//!
//! The order:
//!
//! 1. the server: `SERVER <protocol> <nonce> <build> <motd>` ([`ToClient::Server`]); `build` is the BLAKE3
//!    of the server's `game_scarlett_master.exe` (the dump in its `engine-dir`), `-` if it does not ask
//!    for the same game;
//! 2. the client: `HELLO <protocol> <build> <name> <proof>`; `proof` is [`proof`] of the nonce and the
//!    password (`-` without one): the password never goes over the line;
//! 3. the server: `WELCOME <id> <tick_hz> <online> <max>`, or `DENY <reason>` and it closes;
//! 4. then, both ways at any time: the client's `POS`, `CHAT`, `CMD`, `PING`, `BYE`; the server's `JOIN`,
//!    `LEAVE`, `POS` (another player's), `CHAT`, `INFO`, `PONG`, `KICK`, and what its extensions ask:
//!    `MARK` / `UNMARK` (points and zones on the map), `NOTIFY` (a message across the screen), `HUD` (a
//!    line kept on the screen), `TP` (a teleport), `TIME` and `WEATHER`.
//!
//! A line a peer does not know is skipped: a server with more messages still talks to an older client.
//!
//! Accounts and the list of servers (the launcher, `launcher\EnLigne.cs`): instead of `HELLO`, after the
//! server's first line, one question, one answer, and the server closes:
//!
//! - `STATUS` → `STATUS <online> <max> <flags> <motd>`; the flags are letters: `p` a password, `c` an
//!   account is needed to play, `h` the accounts are kept here, `r` new accounts are taken here;
//! - `REGISTER <name> <secret>` or `LOGIN <name> <secret>` → `ACCOUNT 1 <name> <token>` or
//!   `ACCOUNT 0 <reason>`; the secret stands for the password (the launcher's SHA-256 of
//!   `victory-compte`, the name in lower case and the password): the password itself never goes;
//! - `LIST` → `ENTRY <address> <online> <max> <flags> <motd>`… then `END`; an empty address is the
//!   server asked itself;
//! - from another server: `ANNOUNCE <port> <online> <max> <flags> <motd>` (to be listed; → `INFO ok`)
//!   and `VERIFY <name> <nonce> <proof>` (→ `VERIFIED 1|0`), when this one keeps its accounts.
//!
//! A player signed in from the launcher sends `AUTH <proof>` right after `HELLO`: [`proof`] of the nonce
//! and its session token. A server that asks for an account (`online-mode`) checks it, itself or through
//! the server that keeps its accounts (`hub`).
//!
//! Positions are the game's world coordinates in metres (x east, y north, z up) and the heading in
//! degrees, 0 north and counter-clockwise, as `victory`'s pose reader gives them.

use std::fmt::Write as _;

/// The protocol's version: a server and a client of different versions do not talk.
pub const PROTOCOL: u32 = 1;
/// The port a server listens on when none is given.
pub const DEFAULT_PORT: u16 = 7777;
/// The longest line, its `\n` included.
pub const MAX_LINE: usize = 1024;
/// The longest name, in characters.
pub const MAX_NAME: usize = 24;
/// The longest chat message, in characters.
pub const MAX_CHAT: usize = 200;
/// The farthest coordinate taken, in metres: past it a position is refused as garbage.
pub const MAX_COORD: f32 = 100_000.0;

/// Where a player is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Degrees, 0 north (+y), 90 west (-x): counter-clockwise.
    pub heading: f32,
    /// In a vehicle (the position is the vehicle's).
    pub vehicle: bool,
}

impl Pose {
    /// Metres between two players, on the ground (x, y).
    pub fn distance(&self, other: &Pose) -> f32 {
        ((other.x - self.x).powi(2) + (other.y - self.y).powi(2)).sqrt()
    }

    /// Where `other` is seen from here, in degrees from this pose's heading: 0 ahead, 90 to the left,
    /// -90 to the right, ±180 behind.
    pub fn bearing_to(&self, other: &Pose) -> f32 {
        let (dx, dy) = (other.x - self.x, other.y - self.y);
        if dx == 0.0 && dy == 0.0 {
            return 0.0;
        }
        let absolute = (-dx).atan2(dy).to_degrees();
        let mut rel = absolute - self.heading;
        while rel > 180.0 {
            rel -= 360.0;
        }
        while rel <= -180.0 {
            rel += 360.0;
        }
        rel
    }

    fn valid(&self) -> bool {
        [self.x, self.y, self.z].iter().all(|c| c.is_finite() && c.abs() <= MAX_COORD) && self.heading.is_finite()
    }
}

/// What a client says.
#[derive(Clone, Debug, PartialEq)]
pub enum ToServer {
    Hello { protocol: u32, build: String, name: String, proof: String },
    Pose(Pose),
    Chat(String),
    /// A command the client does not know itself, for the server's extensions: the text after the `/`.
    Command(String),
    Ping(u64),
    Bye,
    /// Right after `HELLO`, from a player signed in from the launcher: [`proof`] of the nonce and its
    /// session token.
    Auth(String),
    /// The launcher, instead of `HELLO`: the server's state.
    Status,
    /// The launcher: a new account; `secret` stands for the password.
    Register { name: String, secret: String },
    /// The launcher: a session token for an account.
    Login { name: String, secret: String },
    /// The launcher: the servers this one lists (itself and those announced to it).
    List,
    /// Another server, to be listed here: its game port and what it shows.
    Announce { port: u16, online: u32, max: u32, flags: String, motd: String },
    /// Another server, whose accounts are kept here: whether `name` gave `proof` of `nonce` and one of
    /// its session tokens.
    Verify { name: String, nonce: String, proof: String },
}

/// The longest flags field.
const MAX_FLAGS: usize = 8;
/// The longest secret or session token.
const MAX_SECRET: usize = 128;

/// Flags as they may go on a line: lower-case letters only.
pub fn clean_flags(flags: &str) -> String {
    flags.chars().filter(char::is_ascii_lowercase).take(MAX_FLAGS).collect()
}

/// A secret, token or proof as it may go on a line: hex digits only.
fn clean_hex(text: &str) -> String {
    text.chars().filter(char::is_ascii_hexdigit).take(MAX_SECRET).collect()
}

/// A point or a zone on the map, as the server shows it to its players.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// A zone's radius in metres; 0 for a point.
    pub radius: f32,
    /// `0xRRGGBB`.
    pub color: u32,
    pub label: String,
}

/// What a server says.
#[derive(Clone, Debug, PartialEq)]
pub enum ToClient {
    Server { protocol: u32, nonce: String, build: String, motd: String },
    Welcome { id: u32, tick_hz: u32, online: u32, max: u32 },
    Deny(String),
    Join { id: u32, name: String },
    Leave { id: u32, name: String, reason: String },
    Pose { id: u32, pose: Pose },
    /// `id` 0: the server itself.
    Chat { id: u32, name: String, text: String },
    Info(String),
    Pong(u64),
    Kick(String),
    /// A point or zone to show (a new one, or one with this id changed).
    Mark(Mark),
    Unmark(u32),
    /// A message across the screen for `seconds`.
    Notify { seconds: u32, text: String },
    /// A line kept on the screen under `key` (a name); an empty text takes it away.
    Hud { key: String, text: String },
    /// The server moves the player there.
    Teleport(Pose),
    /// The game's clock.
    Time { hour: u32, minute: u32 },
    /// The weather, by the game's name for it (`CLEAR`, `RAIN`…).
    Weather(String),
    /// The answer to `STATUS`.
    Status { online: u32, max: u32, flags: String, motd: String },
    /// The answer to `REGISTER` or `LOGIN`: the account's name as kept and a session token, or why not.
    Account(Result<(String, String), String>),
    /// A server of the list (`LIST`); an empty address: the one asked.
    Entry { address: String, online: u32, max: u32, flags: String, motd: String },
    /// The end of the list.
    End,
    /// The answer to `VERIFY`.
    Verified(bool),
}

/// A text field as it may go on a line: control characters (tabs, line ends) become spaces, spaces at
/// the ends go, at most `most` characters are kept.
pub fn clean_text(text: &str, most: usize) -> String {
    let t: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(most).collect();
    t.trim().to_owned()
}

/// A player's name as it may be used: letters, digits, `_`, `-` and `.`, 1 to [`MAX_NAME`] of them;
/// `None` if nothing is left.
pub fn clean_name(name: &str) -> Option<String> {
    let n: String = name.trim().chars().filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.')).take(MAX_NAME).collect();
    (!n.is_empty()).then_some(n)
}

/// The proof a client gives that it knows the password, from the server's nonce: the first 32 hex
/// digits of BLAKE3(nonce, 0, password). `-` without a password.
pub fn proof(nonce: &str, password: &str) -> String {
    if password.is_empty() {
        return "-".to_owned();
    }
    let mut h = blake3::Hasher::new();
    h.update(nonce.as_bytes());
    h.update(&[0]);
    h.update(password.as_bytes());
    h.finalize().to_hex()[..32].to_owned()
}

fn f(v: f32, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s == "-0" || s.starts_with("-0.") && s[3..].bytes().all(|b| b == b'0') { s[1..].to_owned() } else { s }
}

fn pose_fields(out: &mut String, p: &Pose) {
    let _ = write!(out, "\t{}\t{}\t{}\t{}\t{}", f(p.x, 2), f(p.y, 2), f(p.z, 2), f(p.heading, 1), u8::from(p.vehicle));
}

fn parse_pose(fields: &[&str]) -> Option<Pose> {
    let [x, y, z, heading, vehicle] = fields else { return None };
    let pose = Pose {
        x: x.parse().ok()?,
        y: y.parse().ok()?,
        z: z.parse().ok()?,
        heading: heading.parse().ok()?,
        vehicle: match *vehicle {
            "0" => false,
            "1" => true,
            _ => return None,
        },
    };
    pose.valid().then_some(pose)
}

impl ToServer {
    /// The line, its `\n` included.
    pub fn line(&self) -> String {
        let mut s = match self {
            ToServer::Hello { protocol, build, name, proof } => {
                format!("HELLO\t{protocol}\t{}\t{}\t{}", clean_text(build, 64), clean_name(name).unwrap_or_default(), clean_text(proof, 64))
            }
            ToServer::Pose(p) => {
                let mut s = "POS".to_owned();
                pose_fields(&mut s, p);
                s
            }
            ToServer::Chat(text) => format!("CHAT\t{}", clean_text(text, MAX_CHAT)),
            ToServer::Command(text) => format!("CMD\t{}", clean_text(text, MAX_CHAT)),
            ToServer::Ping(token) => format!("PING\t{token}"),
            ToServer::Bye => "BYE".to_owned(),
            ToServer::Auth(proof) => format!("AUTH\t{}", clean_hex(proof)),
            ToServer::Status => "STATUS".to_owned(),
            ToServer::Register { name, secret } => format!("REGISTER\t{}\t{}", clean_name(name).unwrap_or_default(), clean_hex(secret)),
            ToServer::Login { name, secret } => format!("LOGIN\t{}\t{}", clean_name(name).unwrap_or_default(), clean_hex(secret)),
            ToServer::List => "LIST".to_owned(),
            ToServer::Announce { port, online, max, flags, motd } => {
                format!("ANNOUNCE\t{port}\t{online}\t{max}\t{}\t{}", clean_flags(flags), clean_text(motd, MAX_CHAT))
            }
            ToServer::Verify { name, nonce, proof } => {
                format!("VERIFY\t{}\t{}\t{}", clean_name(name).unwrap_or_default(), clean_text(nonce, 64), clean_hex(proof))
            }
        };
        s.push('\n');
        s
    }

    /// A line read (without its `\n`), or `None` if it is not one of ours.
    pub fn parse(line: &str) -> Option<ToServer> {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["HELLO", protocol, build, name, proof] => Some(ToServer::Hello {
                protocol: protocol.parse().ok()?,
                build: (*build).to_owned(),
                name: clean_name(name)?,
                proof: (*proof).to_owned(),
            }),
            ["POS", rest @ ..] => parse_pose(rest).map(ToServer::Pose),
            ["CHAT", text] => {
                let t = clean_text(text, MAX_CHAT);
                (!t.is_empty()).then_some(ToServer::Chat(t))
            }
            ["CMD", text] => {
                let t = clean_text(text.trim_start_matches('/'), MAX_CHAT);
                (!t.is_empty()).then_some(ToServer::Command(t))
            }
            ["PING", token] => Some(ToServer::Ping(token.parse().ok()?)),
            ["BYE"] => Some(ToServer::Bye),
            ["AUTH", proof] => Some(ToServer::Auth(clean_hex(proof))),
            ["STATUS"] => Some(ToServer::Status),
            ["REGISTER", name, secret] => Some(ToServer::Register { name: clean_name(name)?, secret: clean_hex(secret) }),
            ["LOGIN", name, secret] => Some(ToServer::Login { name: clean_name(name)?, secret: clean_hex(secret) }),
            ["LIST"] => Some(ToServer::List),
            ["ANNOUNCE", port, online, max, flags, motd] => Some(ToServer::Announce {
                port: port.parse().ok().filter(|&p| p != 0)?,
                online: online.parse().ok()?,
                max: max.parse().ok()?,
                flags: clean_flags(flags),
                motd: clean_text(motd, MAX_CHAT),
            }),
            ["VERIFY", name, nonce, proof] => {
                Some(ToServer::Verify { name: clean_name(name)?, nonce: clean_text(nonce, 64), proof: clean_hex(proof) })
            }
            _ => None,
        }
    }
}

impl ToClient {
    /// The line, its `\n` included.
    pub fn line(&self) -> String {
        let mut s = match self {
            ToClient::Server { protocol, nonce, build, motd } => {
                format!("SERVER\t{protocol}\t{}\t{}\t{}", clean_text(nonce, 64), clean_text(build, 64), clean_text(motd, MAX_CHAT))
            }
            ToClient::Welcome { id, tick_hz, online, max } => format!("WELCOME\t{id}\t{tick_hz}\t{online}\t{max}"),
            ToClient::Deny(reason) => format!("DENY\t{}", clean_text(reason, MAX_CHAT)),
            ToClient::Join { id, name } => format!("JOIN\t{id}\t{}", clean_name(name).unwrap_or_default()),
            ToClient::Leave { id, name, reason } => {
                format!("LEAVE\t{id}\t{}\t{}", clean_name(name).unwrap_or_default(), clean_text(reason, MAX_CHAT))
            }
            ToClient::Pose { id, pose } => {
                let mut s = format!("POS\t{id}");
                pose_fields(&mut s, pose);
                s
            }
            ToClient::Chat { id, name, text } => {
                format!("CHAT\t{id}\t{}\t{}", clean_name(name).unwrap_or_else(|| "serveur".to_owned()), clean_text(text, MAX_CHAT))
            }
            ToClient::Info(text) => format!("INFO\t{}", clean_text(text, MAX_CHAT)),
            ToClient::Pong(token) => format!("PONG\t{token}"),
            ToClient::Kick(reason) => format!("KICK\t{}", clean_text(reason, MAX_CHAT)),
            ToClient::Mark(m) => format!(
                "MARK\t{}\t{}\t{}\t{}\t{}\t{:06x}\t{}",
                m.id,
                f(m.x, 2),
                f(m.y, 2),
                f(m.z, 2),
                f(m.radius.max(0.0), 1),
                m.color & 0xFF_FFFF,
                clean_text(&m.label, MAX_LABEL)
            ),
            ToClient::Unmark(id) => format!("UNMARK\t{id}"),
            ToClient::Notify { seconds, text } => format!("NOTIFY\t{}\t{}", (*seconds).min(60), clean_text(text, MAX_CHAT)),
            ToClient::Hud { key, text } => format!("HUD\t{}\t{}", clean_name(key).unwrap_or_else(|| "x".to_owned()), clean_text(text, MAX_CHAT)),
            ToClient::Teleport(p) => {
                let mut s = "TP".to_owned();
                pose_fields(&mut s, p);
                s
            }
            ToClient::Time { hour, minute } => format!("TIME\t{}\t{}", hour % 24, minute % 60),
            ToClient::Weather(name) => format!("WEATHER\t{}", clean_name(name).unwrap_or_default()),
            ToClient::Status { online, max, flags, motd } => {
                format!("STATUS\t{online}\t{max}\t{}\t{}", clean_flags(flags), clean_text(motd, MAX_CHAT))
            }
            ToClient::Account(Ok((name, token))) => format!("ACCOUNT\t1\t{}\t{}", clean_name(name).unwrap_or_default(), clean_hex(token)),
            ToClient::Account(Err(reason)) => format!("ACCOUNT\t0\t{}", clean_text(reason, MAX_CHAT)),
            ToClient::Entry { address, online, max, flags, motd } => format!(
                "ENTRY\t{}\t{online}\t{max}\t{}\t{}",
                clean_text(address, 64).replace(' ', ""),
                clean_flags(flags),
                clean_text(motd, MAX_CHAT)
            ),
            ToClient::End => "END".to_owned(),
            ToClient::Verified(yes) => format!("VERIFIED\t{}", u8::from(*yes)),
        };
        s.push('\n');
        s
    }

    /// A line read (without its `\n`), or `None` if it is not one of ours.
    pub fn parse(line: &str) -> Option<ToClient> {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["SERVER", protocol, nonce, build, motd] => Some(ToClient::Server {
                protocol: protocol.parse().ok()?,
                nonce: (*nonce).to_owned(),
                build: (*build).to_owned(),
                motd: clean_text(motd, MAX_CHAT),
            }),
            ["WELCOME", id, tick, online, max] => Some(ToClient::Welcome {
                id: id.parse().ok()?,
                tick_hz: tick.parse().ok()?,
                online: online.parse().ok()?,
                max: max.parse().ok()?,
            }),
            ["DENY", reason] => Some(ToClient::Deny(clean_text(reason, MAX_CHAT))),
            ["JOIN", id, name] => Some(ToClient::Join { id: id.parse().ok()?, name: clean_name(name)? }),
            ["LEAVE", id, name, reason] => {
                Some(ToClient::Leave { id: id.parse().ok()?, name: clean_name(name)?, reason: clean_text(reason, MAX_CHAT) })
            }
            ["POS", id, rest @ ..] => Some(ToClient::Pose { id: id.parse().ok()?, pose: parse_pose(rest)? }),
            ["CHAT", id, name, text] => {
                Some(ToClient::Chat { id: id.parse().ok()?, name: clean_name(name)?, text: clean_text(text, MAX_CHAT) })
            }
            ["INFO", text] => Some(ToClient::Info(clean_text(text, MAX_CHAT))),
            ["PONG", token] => Some(ToClient::Pong(token.parse().ok()?)),
            ["KICK", reason] => Some(ToClient::Kick(clean_text(reason, MAX_CHAT))),
            ["MARK", id, x, y, z, radius, color, label] => {
                let m = Mark {
                    id: id.parse().ok()?,
                    x: x.parse().ok()?,
                    y: y.parse().ok()?,
                    z: z.parse().ok()?,
                    radius: radius.parse().ok()?,
                    color: u32::from_str_radix(color, 16).ok()? & 0xFF_FFFF,
                    label: clean_text(label, MAX_LABEL),
                };
                let fine = [m.x, m.y, m.z, m.radius].iter().all(|c| c.is_finite() && c.abs() <= MAX_COORD) && m.radius >= 0.0;
                fine.then_some(ToClient::Mark(m))
            }
            ["UNMARK", id] => Some(ToClient::Unmark(id.parse().ok()?)),
            ["NOTIFY", seconds, text] => Some(ToClient::Notify { seconds: seconds.parse::<u32>().ok()?.min(60), text: clean_text(text, MAX_CHAT) }),
            ["HUD", key, text] => Some(ToClient::Hud { key: clean_name(key)?, text: clean_text(text, MAX_CHAT) }),
            ["TP", rest @ ..] => parse_pose(rest).map(ToClient::Teleport),
            ["TIME", hour, minute] => {
                let (hour, minute) = (hour.parse::<u32>().ok()?, minute.parse::<u32>().ok()?);
                (hour < 24 && minute < 60).then_some(ToClient::Time { hour, minute })
            }
            ["WEATHER", name] => clean_name(name).map(ToClient::Weather),
            ["STATUS", online, max, flags, motd] => Some(ToClient::Status {
                online: online.parse().ok()?,
                max: max.parse().ok()?,
                flags: clean_flags(flags),
                motd: clean_text(motd, MAX_CHAT),
            }),
            ["ACCOUNT", "1", name, token] => Some(ToClient::Account(Ok((clean_name(name)?, clean_hex(token))))),
            ["ACCOUNT", "0", reason] => Some(ToClient::Account(Err(clean_text(reason, MAX_CHAT)))),
            ["ENTRY", address, online, max, flags, motd] => Some(ToClient::Entry {
                address: clean_text(address, 64).replace(' ', ""),
                online: online.parse().ok()?,
                max: max.parse().ok()?,
                flags: clean_flags(flags),
                motd: clean_text(motd, MAX_CHAT),
            }),
            ["END"] => Some(ToClient::End),
            ["VERIFIED", yes] => Some(ToClient::Verified(*yes == "1")),
            _ => None,
        }
    }
}

/// The longest label of a point on the map, in characters.
pub const MAX_LABEL: usize = 48;
/// The marks a server shows from its map (`carte.json`) have ids from here up; lower ids are its
/// extensions' (a race's next checkpoint, a mission's goal): a radar keeps those at its edge when far.
pub const MAP_MARKS: u32 = 1_000_000;

/// `host`, `host:port` or `[v6]:port` as typed after `/connect`: the address to connect to, with
/// [`DEFAULT_PORT`] if none is given.
pub fn with_port(address: &str) -> Option<String> {
    let a = address.trim();
    if a.is_empty() || a.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some(rest) = a.strip_prefix('[') {
        // [v6] or [v6]:port
        let (host, after) = rest.split_once(']')?;
        return match after.strip_prefix(':') {
            Some(p) => p.parse::<u16>().ok().filter(|&p| p != 0).map(|p| format!("[{host}]:{p}")),
            None if after.is_empty() => Some(format!("[{host}]:{DEFAULT_PORT}")),
            None => None,
        };
    }
    match a.rsplit_once(':') {
        // A bare IPv6 address has several ':'.
        Some((host, _)) if host.contains(':') => Some(format!("[{a}]:{DEFAULT_PORT}")),
        Some((host, p)) => p.parse::<u16>().ok().filter(|&p| p != 0 && !host.is_empty()).map(|p| format!("{host}:{p}")),
        None => Some(format!("{a}:{DEFAULT_PORT}")),
    }
}

/// Reads lines off a byte stream as they come, at most [`MAX_LINE`] bytes each: a longer one is an
/// error, the peer is not one of ours.
#[derive(Default)]
pub struct Lines {
    buf: Vec<u8>,
}

impl Lines {
    /// Bytes read; the whole lines they end, in order.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<String>, &'static str> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(end) = self.buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=end).collect();
            out.push(String::from_utf8_lossy(&line[..line.len() - 1]).into_owned());
        }
        if self.buf.len() > MAX_LINE {
            return Err("a line longer than the protocol allows");
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_message_reads_back_as_written() {
        let pose = Pose { x: -1234.5, y: 987.25, z: 31.0, heading: 271.5, vehicle: true };
        for m in [
            ToServer::Hello { protocol: PROTOCOL, build: "b99f876b".into(), name: "Nova_77".into(), proof: proof("abc", "pw") },
            ToServer::Pose(pose),
            ToServer::Chat("salut à tous !".into()),
            ToServer::Command("job taxi".into()),
            ToServer::Ping(42),
            ToServer::Bye,
            ToServer::Auth(proof("abc", "0123abcd")),
            ToServer::Status,
            ToServer::Register { name: "Nova".into(), secret: "a".repeat(64) },
            ToServer::Login { name: "Nova".into(), secret: "b1".repeat(32) },
            ToServer::List,
            ToServer::Announce { port: 7777, online: 2, max: 8, flags: "pc".into(), motd: "Serveur RP".into() },
            ToServer::Verify { name: "Nova".into(), nonce: "00ff".into(), proof: proof("00ff", "tok") },
        ] {
            let line = m.line();
            assert!(line.ends_with('\n') && line.len() <= MAX_LINE);
            assert_eq!(ToServer::parse(line.trim_end_matches('\n')), Some(m));
        }
        for m in [
            ToClient::Server { protocol: 1, nonce: "00ff".into(), build: "-".into(), motd: "Serveur des potes".into() },
            ToClient::Welcome { id: 3, tick_hz: 10, online: 2, max: 8 },
            ToClient::Deny("complet".into()),
            ToClient::Join { id: 3, name: "Ami".into() },
            ToClient::Leave { id: 3, name: "Ami".into(), reason: "parti".into() },
            ToClient::Pose { id: 3, pose },
            ToClient::Chat { id: 0, name: "serveur".into(), text: "bienvenue".into() },
            ToClient::Info("2 joueurs".into()),
            ToClient::Pong(7),
            ToClient::Kick("au revoir".into()),
            ToClient::Mark(Mark { id: 4, x: -50.5, y: 1200.0, z: 12.0, radius: 0.0, color: 0xff8800, label: "Garage".into() }),
            ToClient::Mark(Mark { id: 5, x: 0.0, y: 0.0, z: 0.0, radius: 35.5, color: 0x00ff00, label: String::new() }),
            ToClient::Unmark(4),
            ToClient::Notify { seconds: 5, text: "La course commence !".into() },
            ToClient::Hud { key: "argent".into(), text: "Argent : 1 500 $".into() },
            ToClient::Hud { key: "argent".into(), text: String::new() },
            ToClient::Teleport(pose),
            ToClient::Time { hour: 21, minute: 30 },
            ToClient::Weather("RAIN".into()),
            ToClient::Status { online: 1, max: 8, flags: "hr".into(), motd: "Chez Nova".into() },
            ToClient::Account(Ok(("Nova".into(), "c0ffee".repeat(8)))),
            ToClient::Account(Err("mot de passe faux".into())),
            ToClient::Entry { address: String::new(), online: 0, max: 8, flags: String::new(), motd: "Ici".into() },
            ToClient::Entry { address: "203.0.113.9:7777".into(), online: 3, max: 16, flags: "pc".into(), motd: "Ailleurs".into() },
            ToClient::End,
            ToClient::Verified(true),
            ToClient::Verified(false),
        ] {
            assert_eq!(ToClient::parse(m.line().trim_end_matches('\n')), Some(m));
        }
        // A slash typed before a command is not kept; unknown lines are skipped.
        assert_eq!(ToServer::parse("CMD\t/me salue"), Some(ToServer::Command("me salue".into())));
        assert_eq!(ToClient::parse("SOMETHING_NEWER\t1"), None);
        assert_eq!(ToClient::parse("TIME\t25\t0"), None);
        assert_eq!(ToClient::parse("MARK\t1\t0\t0\t0\t-3\tffffff\tx"), None);
    }

    #[test]
    fn text_and_names_cannot_break_a_line() {
        let line = ToServer::Chat("a\tb\nc\rd".into()).line();
        assert_eq!(line, "CHAT\ta b c d\n");
        assert_eq!(clean_name("  Jean Pierre\t!"), Some("JeanPierre".into()));
        assert_eq!(clean_name(" \t"), None);
        assert_eq!(clean_name(&"x".repeat(40)).unwrap().chars().count(), MAX_NAME);
        assert_eq!(clean_text(&"é".repeat(400), MAX_CHAT).chars().count(), MAX_CHAT);
        // Garbage positions are refused.
        assert_eq!(ToServer::parse("POS\tNaN\t0\t0\t0\t0"), None);
        assert_eq!(ToServer::parse("POS\t1e9\t0\t0\t0\t0"), None);
        assert_eq!(ToServer::parse("POS\t1\t2\t3\t4\t2"), None);
        assert_eq!(ToServer::parse("NOPE"), None);
    }

    #[test]
    fn the_proof_depends_on_nonce_and_password_and_hides_the_password() {
        assert_eq!(proof("n", ""), "-");
        let p = proof("n1", "secret");
        assert_eq!(p.len(), 32);
        assert!(!p.contains("secret"));
        assert_ne!(p, proof("n2", "secret"));
        assert_ne!(p, proof("n1", "secreT"));
        assert_eq!(p, proof("n1", "secret"));
    }

    #[test]
    fn addresses_get_the_default_port() {
        assert_eq!(with_port("192.168.1.20").as_deref(), Some("192.168.1.20:7777"));
        assert_eq!(with_port("192.168.1.20:25565").as_deref(), Some("192.168.1.20:25565"));
        assert_eq!(with_port("mon.serveur.fr").as_deref(), Some("mon.serveur.fr:7777"));
        assert_eq!(with_port("[::1]:9000").as_deref(), Some("[::1]:9000"));
        assert_eq!(with_port("[::1]").as_deref(), Some("[::1]:7777"));
        assert_eq!(with_port("::1").as_deref(), Some("[::1]:7777"));
        assert_eq!(with_port("host:0"), None);
        assert_eq!(with_port("host:abc"), None);
        assert_eq!(with_port(""), None);
        assert_eq!(with_port("a b"), None);
    }

    #[test]
    fn bearings_follow_the_heading() {
        let me = Pose { x: 0.0, y: 0.0, z: 0.0, heading: 0.0, vehicle: false };
        let at = |x, y| Pose { x, y, z: 0.0, heading: 0.0, vehicle: false };
        assert!((me.bearing_to(&at(0.0, 10.0))).abs() < 1e-3); // north, ahead
        assert!((me.bearing_to(&at(-10.0, 0.0)) - 90.0).abs() < 1e-3); // west, left
        assert!((me.bearing_to(&at(10.0, 0.0)) + 90.0).abs() < 1e-3); // east, right
        let west = Pose { heading: 90.0, ..me };
        assert!((west.bearing_to(&at(-10.0, 0.0))).abs() < 1e-3); // facing west: ahead
        assert!((me.distance(&at(3.0, 4.0)) - 5.0).abs() < 1e-5);
    }

    #[test]
    fn lines_are_cut_where_they_end_and_too_long_ones_refused() {
        let mut l = Lines::default();
        assert_eq!(l.feed(b"PING\t1\nPI").unwrap(), vec!["PING\t1"]);
        assert_eq!(l.feed(b"NG\t2\n").unwrap(), vec!["PING\t2"]);
        assert!(l.feed(&vec![b'a'; MAX_LINE + 1]).is_err());
    }

    #[test]
    fn numbers_stay_short_on_the_line() {
        let line = ToServer::Pose(Pose { x: 1.0, y: -0.001, z: 2.345, heading: 0.04, vehicle: false }).line();
        assert_eq!(line, "POS\t1.00\t0.00\t2.35\t0.0\t0\n");
    }
}
