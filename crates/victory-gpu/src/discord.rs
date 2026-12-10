//! Discord's Rich Presence: "Playing Vyron", and whether the player is alone ("En solo") or on a server
//! ("En multijoueur", the server's name and how many are there, [`crate::net::presence`]).
//!
//! It talks to the Discord app of this PC through its local pipe (`\\.\pipe\discord-ipc-0` to `-9`: frames
//! of an opcode, a length and JSON), on a thread of its own: nothing goes anywhere else, and nothing waits
//! for it. Without Discord it looks again every 20 s; when the game ends, Discord takes the activity away
//! by itself (it goes with this process).
//!
//! The name shown is the Discord application's ([`APP`], named "Vyron" on discord.com/developers, with its
//! logo as the art asset [`IMAGE`]). `VICTORY_DISCORD=0` turns it off; `VICTORY_DISCORD_APP=<id>` takes
//! another application. A server shows by its name (its message of the day), never by its address.

use std::io::{Read, Write};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::net::Presence;

/// The Discord application "Vyron": its id (public: every Rich Presence sends it).
const APP: &str = "1580600631067156512";
/// The name of the logo among the application's Rich Presence art assets.
const IMAGE: &str = "vyron";

/// How often the activity is sent again unchanged (it comes back after Discord restarts), and the least
/// time between two sends for a change of the number of players (Discord takes 5 every 20 s at most).
const AGAIN: Duration = Duration::from_secs(60);
const LEAST: Duration = Duration::from_secs(15);

/// Starts the thread, once, at the game's start.
pub fn start() {
    if std::env::var("VICTORY_DISCORD").is_ok_and(|v| v.trim() == "0") {
        tracing::info!("discord: off (VICTORY_DISCORD=0)");
        return;
    }
    let app = std::env::var("VICTORY_DISCORD_APP")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| APP.to_owned());
    if app.is_empty() || !app.bytes().all(|b| b.is_ascii_digit()) {
        tracing::info!("discord: no application id; no Rich Presence");
        return;
    }
    let began = unix_now();
    let _ = std::thread::Builder::new().name("victory discord".into()).spawn(move || run(&app, began));
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What the activity says.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    details: String,
    state: Option<String>,
    /// The players there and the most there can be.
    party: Option<(u32, u32)>,
    /// Since when, Unix seconds.
    start: u64,
}

/// The activity for `p`; `began`: the game's start.
fn shown(p: &Presence, began: u64) -> Shown {
    if !p.online {
        return Shown { details: "En solo".into(), state: None, party: None, start: began };
    }
    // Discord wants 2 characters at least, 128 at most.
    let name = p.server.trim();
    let state = if name.chars().count() >= 2 { format!("Sur « {name} »") } else { "Sur un serveur".to_owned() };
    Shown {
        details: "En multijoueur".into(),
        state: Some(state.chars().take(128).collect()),
        party: (p.max > 0).then(|| (p.players.clamp(1, p.max), p.max)),
        start: p.since.unwrap_or(began),
    }
}

/// `text` as a JSON string.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The SET_ACTIVITY command for `s`, of process `pid`.
fn set_activity(s: &Shown, pid: u32, nonce: u64) -> String {
    let mut a = format!(
        "{{\"details\":{},\"timestamps\":{{\"start\":{}}},\"assets\":{{\"large_image\":{},\"large_text\":\"Vyron\"}}",
        quoted(&s.details),
        s.start,
        quoted(IMAGE)
    );
    if let Some(state) = &s.state {
        a.push_str(&format!(",\"state\":{}", quoted(state)));
    }
    if let Some((n, most)) = s.party {
        a.push_str(&format!(",\"party\":{{\"id\":\"vyron-multi\",\"size\":[{n},{most}]}}"));
    }
    a.push('}');
    format!("{{\"cmd\":\"SET_ACTIVITY\",\"args\":{{\"pid\":{pid},\"activity\":{a}}},\"nonce\":\"{nonce}\"}}")
}

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

/// A frame: opcode, length (little-endian), the JSON.
fn frame(op: u32, json: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + json.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(json.as_bytes());
    out
}

/// The text of a JSON field (`"name":"…"`), escapes left as they are: enough for Discord's answers.
fn field<'a>(json: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("\"{name}\":\"");
    let at = json.find(&key)? + key.len();
    let rest = &json[at..];
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return Some(&rest[..i]),
            _ => escaped = false,
        }
    }
    None
}

/// Why a connection ended.
#[derive(Debug)]
enum Ended {
    /// No Discord app open.
    Absent,
    /// Discord said no to this application (a wrong id): no use asking again.
    Refused(String),
    /// The pipe broke (Discord closed).
    Lost(std::io::Error),
}

impl From<std::io::Error> for Ended {
    fn from(e: std::io::Error) -> Ended {
        Ended::Lost(e)
    }
}

fn run(app: &str, began: u64) {
    let mut said = false;
    loop {
        match session(app, began) {
            Ok(()) | Err(Ended::Absent) => {}
            Err(Ended::Refused(why)) => {
                tracing::warn!(why = why.as_str(), "discord: the application was refused; no Rich Presence");
                return;
            }
            Err(Ended::Lost(e)) => {
                if !said {
                    tracing::info!(error = %e, "discord: the connection to the Discord app ended; looking again every 20 s");
                    said = true;
                }
            }
        }
        std::thread::sleep(Duration::from_secs(20));
    }
}

#[cfg(windows)]
fn open() -> Option<std::fs::File> {
    (0..10).find_map(|i| {
        std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")).ok()
    })
}

#[cfg(not(windows))]
fn open() -> Option<std::fs::File> {
    None
}

struct Pipe<T> {
    io: T,
}

impl<T: Read + Write> Pipe<T> {
    fn send(&mut self, op: u32, json: &str) -> std::io::Result<()> {
        self.io.write_all(&frame(op, json))?;
        self.io.flush()
    }

    /// The next frame; a PING is answered on the way.
    fn receive(&mut self) -> Result<(u32, String), Ended> {
        loop {
            let mut head = [0u8; 8];
            self.io.read_exact(&mut head)?;
            let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
            let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
            if len > 1 << 20 {
                return Err(Ended::Lost(std::io::Error::new(std::io::ErrorKind::InvalidData, "frame too long")));
            }
            let mut body = vec![0; len];
            self.io.read_exact(&mut body)?;
            let body = String::from_utf8_lossy(&body).into_owned();
            match op {
                PING => self.send(PONG, &body)?,
                // 4000: an application id Discord does not know.
                CLOSE if body.contains("\"code\":4000") => {
                    return Err(Ended::Refused(field(&body, "message").unwrap_or(&body).to_owned()));
                }
                CLOSE => return Err(Ended::Lost(std::io::Error::new(std::io::ErrorKind::ConnectionAborted, body))),
                _ => return Ok((op, body)),
            }
        }
    }

    /// The handshake, then the READY event.
    fn hello(&mut self, app: &str) -> Result<(), Ended> {
        self.send(HANDSHAKE, &format!("{{\"v\":1,\"client_id\":{}}}", quoted(app)))?;
        let (_, body) = self.receive()?;
        match field(&body, "evt") {
            Some("READY") => Ok(()),
            _ => Err(Ended::Refused(field(&body, "message").unwrap_or(&body).to_owned())),
        }
    }

    /// Sends the activity and reads Discord's answer to it.
    fn show(&mut self, s: &Shown, nonce: u64) -> Result<String, Ended> {
        self.send(FRAME, &set_activity(s, std::process::id(), nonce))?;
        let nonce = nonce.to_string();
        loop {
            let (_, body) = self.receive()?;
            if field(&body, "nonce") != Some(nonce.as_str()) {
                continue;
            }
            if field(&body, "evt") == Some("ERROR") {
                tracing::warn!(answer = body.as_str(), "discord: the activity was refused");
            }
            return Ok(body);
        }
    }
}

/// One connection to the Discord app, until it ends.
fn session(app: &str, began: u64) -> Result<(), Ended> {
    let mut pipe = Pipe { io: open().ok_or(Ended::Absent)? };
    pipe.hello(app)?;
    tracing::info!("discord: connected; the activity shows Vyron");
    let mut last: Option<(Shown, Instant)> = None;
    let mut nonce = 0u64;
    loop {
        let now = shown(&crate::net::presence(), began);
        let due = match &last {
            None => true,
            Some((was, at)) => {
                // Solo to multi and back at once; the number of players at most every LEAST.
                was.details != now.details
                    || was.state != now.state
                    || (was != &now && at.elapsed() >= LEAST)
                    || at.elapsed() >= AGAIN
            }
        };
        if due {
            nonce += 1;
            pipe.show(&now, nonce)?;
            last = Some((now, Instant::now()));
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_and_multi_say_where_the_player_is() {
        let solo = shown(&Presence::default(), 100);
        assert_eq!(solo, Shown { details: "En solo".into(), state: None, party: None, start: 100 });
        let on = Presence { online: true, server: "Serveur RP".into(), players: 3, max: 8, since: Some(200) };
        let multi = shown(&on, 100);
        assert_eq!(multi.details, "En multijoueur");
        assert_eq!(multi.state.as_deref(), Some("Sur « Serveur RP »"));
        assert_eq!((multi.party, multi.start), (Some((3, 8)), 200));
        // A server with no name, or one too long: still what Discord takes (2 to 128 characters).
        let nameless = shown(&Presence { server: " ".into(), ..on.clone() }, 100);
        assert_eq!(nameless.state.as_deref(), Some("Sur un serveur"));
        let long = shown(&Presence { server: "x".repeat(300), ..on }, 100);
        assert_eq!(long.state.map(|s| s.chars().count()), Some(128));
    }

    #[test]
    fn the_activity_is_json_discord_reads() {
        let s = Shown {
            details: "En multijoueur".into(),
            state: Some("Sur « Le \"Club\" \\ RP »".into()),
            party: Some((2, 8)),
            start: 1_765_000_000,
        };
        let json = set_activity(&s, 4242, 7);
        assert_eq!(
            json,
            "{\"cmd\":\"SET_ACTIVITY\",\"args\":{\"pid\":4242,\"activity\":{\"details\":\"En multijoueur\",\
             \"timestamps\":{\"start\":1765000000},\"assets\":{\"large_image\":\"vyron\",\"large_text\":\"Vyron\"},\
             \"state\":\"Sur « Le \\\"Club\\\" \\\\ RP »\",\"party\":{\"id\":\"vyron-multi\",\"size\":[2,8]}}},\"nonce\":\"7\"}"
        );
        assert_eq!(quoted("a\nb"), "\"a\\u000ab\"");
        assert_eq!(&frame(1, "{}")[..], &[1, 0, 0, 0, 2, 0, 0, 0, b'{', b'}']);
        assert_eq!(field("{\"evt\":\"ERROR\",\"data\":{\"message\":\"Invalid \\\"id\\\"\"}}", "message"), Some("Invalid \\\"id\\\""));
    }

    /// Plays Discord's side: the handshake's READY, a PING answered, a refused id.
    #[test]
    fn the_pipe_talks_as_discord_does() {
        struct Fake {
            input: std::io::Cursor<Vec<u8>>,
            output: Vec<u8>,
        }
        impl Read for Fake {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                self.input.read(buf)
            }
        }
        impl Write for Fake {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.output.write(buf)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let answers = [frame(PING, "{\"x\":1}"), frame(FRAME, "{\"cmd\":\"DISPATCH\",\"evt\":\"READY\"}")].concat();
        let mut pipe = Pipe { io: Fake { input: std::io::Cursor::new(answers), output: Vec::new() } };
        pipe.hello("123").unwrap();
        let out = &pipe.io.output;
        assert_eq!(&out[..8], &[0, 0, 0, 0, 25, 0, 0, 0]);
        assert_eq!(&out[8..33], b"{\"v\":1,\"client_id\":\"123\"}");
        assert_eq!(&out[33..], &frame(PONG, "{\"x\":1}")[..]);

        let refused = frame(CLOSE, "{\"code\":4000,\"message\":\"Invalid Client ID\"}");
        let mut pipe = Pipe { io: Fake { input: std::io::Cursor::new(refused), output: Vec::new() } };
        assert!(matches!(pipe.hello("1"), Err(Ended::Refused(why)) if why == "Invalid Client ID"));
    }

    /// With the Discord app of this PC open: an id Discord does not know is refused, as it should be
    /// (`cargo test -p victory-gpu --lib discord -- --ignored`).
    #[test]
    #[ignore]
    fn the_discord_app_of_this_pc_answers() {
        let Some(io) = open() else {
            eprintln!("no Discord app open");
            return;
        };
        let mut pipe = Pipe { io };
        match pipe.hello("1") {
            Err(Ended::Refused(why)) => eprintln!("refused, as it should be: {why}"),
            other => panic!("{other:?}"),
        }
    }

    /// With the Discord app of this PC open: Vyron's application is taken, and the activity alone then on a
    /// server is shown (`VICTORY_DISCORD_HOLD=<s>` keeps each that long, to look at it in Discord).
    #[test]
    #[ignore]
    fn the_discord_app_of_this_pc_shows_vyron() {
        let Some(io) = open() else {
            eprintln!("no Discord app open");
            return;
        };
        let mut pipe = Pipe { io };
        pipe.hello(APP).unwrap();
        let hold = std::env::var("VICTORY_DISCORD_HOLD").ok().and_then(|v| v.parse().ok()).unwrap_or(0u64);
        let now = unix_now();
        let on = Presence { online: true, server: "Serveur VIctory".into(), players: 2, max: 8, since: Some(now) };
        for (n, s) in [shown(&Presence::default(), now), shown(&on, now)].iter().enumerate() {
            let answer = pipe.show(s, n as u64 + 1).unwrap();
            assert_ne!(field(&answer, "evt"), Some("ERROR"), "{answer}");
            eprintln!(
                "shown {:?} / {:?}: as {:?}, application {:?}",
                s.details,
                s.state,
                field(&answer, "name"),
                field(&answer, "application_id")
            );
            std::thread::sleep(Duration::from_secs(hold));
        }
    }
}
