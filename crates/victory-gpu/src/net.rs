//! The multiplayer client: what the F8 console (`host/console.rs`) types goes through [`command`], which
//! connects to a `victory-server` (`/connect <ip:port>`), sends where the player is several times a second,
//! and keeps who else is there, where, and the chat ([`victory_net`]'s protocol).
//!
//! Where the player is comes from the title's memory: `victory` gives a reader at its start
//! ([`set_pose_source`], with the build's checks) and the build's name ([`set_build`]), which the server
//! compares with its own game.
//!
//! Everything here runs on threads of its own: the presenting thread only takes a copy of the state
//! ([`view`]) when it repaints the console, and [`version`] says whether anything changed.

use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub use victory_net::{Mark, Pose};
use victory_net::{Lines, PROTOCOL, ToClient, ToServer};

/// Reads where the local player is, `None` while loading or in menus.
pub type PoseSource = fn() -> Option<Pose>;

/// What the server may ask of the game, made by the game's own functions on its own thread (`victory`
/// gives them at its start when the build's code checks out). Each only asks: it returns at once.
#[derive(Clone, Copy, Default)]
pub struct Actions {
    pub teleport: Option<fn(Pose) -> Result<(), String>>,
    pub clock: Option<fn(u32, u32) -> Result<(), String>>,
    pub weather: Option<fn(&str) -> Result<(), String>>,
}

static POSE_SOURCE: OnceLock<PoseSource> = OnceLock::new();
static ACTIONS: OnceLock<Actions> = OnceLock::new();
static BUILD: OnceLock<String> = OnceLock::new();
static VERSION: AtomicU64 = AtomicU64::new(1);

/// The reader of the player's position (once, at the start).
pub fn set_pose_source(source: PoseSource) {
    let _ = POSE_SOURCE.set(source);
}

/// What the game can be asked to do (once, at the start).
pub fn set_actions(actions: Actions) {
    let _ = ACTIONS.set(actions);
}

/// The build of the title that runs, as the server compares it (once, at the start).
pub fn set_build(build: &str) {
    let _ = BUILD.set(build.to_owned());
}

/// Where the local player is now.
pub fn local_pose() -> Option<Pose> {
    POSE_SOURCE.get().and_then(|f| f())
}

/// Bumps when anything shown changes.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

fn changed() {
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// How a console line is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// What the player typed.
    Typed,
    /// An answer, a note.
    Plain,
    /// A chat message.
    Chat,
    /// Something that went well.
    Good,
    /// Something that went wrong.
    Bad,
}

#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    pub tone: Tone,
    pub at: Instant,
}

/// Another player.
#[derive(Clone, Debug)]
pub struct Remote {
    pub id: u32,
    pub name: String,
    pub pose: Option<Pose>,
    pub heard: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    Connecting,
    Online,
}

/// A copy of what the console shows.
#[derive(Clone, Debug)]
pub struct View {
    pub status: Status,
    pub server: String,
    pub name: String,
    pub lines: Vec<Line>,
    pub players: Vec<Remote>,
    pub ping_ms: Option<u32>,
    pub me: Option<Pose>,
    /// The server's points and zones on the map.
    pub marks: Vec<Mark>,
    /// The lines the server keeps on the screen, by key.
    pub hud: Vec<(String, String)>,
    /// The message across the screen, while it lasts.
    pub notice: Option<String>,
}

struct State {
    lines: VecDeque<Line>,
    players: BTreeMap<u32, Remote>,
    status: Status,
    server: String,
    /// The connection's number: threads of an older one stop.
    generation: u64,
    outbox: Option<SyncSender<String>>,
    stream: Option<TcpStream>,
    ping_sent: Option<(u64, Instant)>,
    ping_ms: Option<u32>,
    marks: BTreeMap<u32, Mark>,
    /// In the order the server first gave each key (an extension shows its lines in its order).
    hud: Vec<(String, String)>,
    notice: Option<(String, Instant)>,
    /// The server's name (its message of the day), its most players, and when the player came in (Unix
    /// seconds): for Discord ([`presence`]).
    title: String,
    max: u32,
    since: Option<u64>,
}

/// A server line: a known key keeps its place, a new one goes last, an empty text takes it away.
fn set_hud(hud: &mut Vec<(String, String)>, key: String, text: String) {
    let at = hud.iter().position(|(k, _)| *k == key);
    match (at, text.is_empty()) {
        (Some(i), true) => {
            hud.remove(i);
        }
        (Some(i), false) => hud[i].1 = text,
        (None, false) => hud.push((key, text)),
        (None, true) => {}
    }
}

/// What the server showed goes with the connection.
fn forget_server(s: &mut State) {
    s.players.clear();
    s.ping_ms = None;
    s.marks.clear();
    s.hud.clear();
    s.notice = None;
    s.title.clear();
    s.max = 0;
    s.since = None;
}

const MOST_LINES: usize = 200;

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(State {
            lines: VecDeque::new(),
            players: BTreeMap::new(),
            status: Status::Off,
            server: String::new(),
            generation: 0,
            outbox: None,
            stream: None,
            ping_sent: None,
            ping_ms: None,
            marks: BTreeMap::new(),
            hud: Vec::new(),
            notice: None,
            title: String::new(),
            max: 0,
            since: None,
        })
    })
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    state().lock().unwrap_or_else(|e| e.into_inner())
}

fn push(s: &mut State, text: impl Into<String>, tone: Tone) {
    s.lines.push_back(Line { text: text.into(), tone, at: Instant::now() });
    while s.lines.len() > MOST_LINES {
        s.lines.pop_front();
    }
    changed();
}

/// A line in the console.
pub fn say(text: impl Into<String>, tone: Tone) {
    push(&mut lock(), text, tone);
}

/// What the console shows.
pub fn view() -> View {
    let s = lock();
    View {
        status: s.status,
        server: s.server.clone(),
        name: name(),
        lines: s.lines.iter().cloned().collect(),
        players: s.players.values().cloned().collect(),
        ping_ms: s.ping_ms,
        me: local_pose(),
        marks: s.marks.values().cloned().collect(),
        hud: s.hud.clone(),
        notice: s.notice.as_ref().filter(|(_, until)| Instant::now() < *until).map(|(t, _)| t.clone()),
    }
}

/// What Discord shows of the multiplayer side ([`crate::discord`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    pub online: bool,
    /// The server's name, its message of the day (never its address).
    pub server: String,
    /// The player and the others there.
    pub players: u32,
    pub max: u32,
    /// When the player came in, Unix seconds.
    pub since: Option<u64>,
}

/// Online or not, and where ([`Presence`]).
pub fn presence() -> Presence {
    let s = lock();
    if s.status != Status::Online {
        return Presence::default();
    }
    Presence { online: true, server: s.title.clone(), players: s.players.len() as u32 + 1, max: s.max, since: s.since }
}

/// Where the player's name is kept: `victory-net.txt` beside the F1 menu's file, else in
/// `%LOCALAPPDATA%\victory`.
fn settings_file() -> Option<PathBuf> {
    // The tests leave the player's own file alone.
    if cfg!(test) {
        return Some(std::env::temp_dir().join(format!("victory-net-test-{}.txt", std::process::id())));
    }
    if let Some(menu) = std::env::var_os("VICTORY_MENU_FILE") {
        return Some(PathBuf::from(menu).with_file_name("victory-net.txt"));
    }
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("victory").join("victory-net.txt"))
}

fn saved(key: &str) -> Option<String> {
    let text = std::fs::read_to_string(settings_file()?).ok()?;
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=').map(|v| v.trim().to_owned())).filter(|v| !v.is_empty())
}

fn save(name: &str, last_server: &str) -> Result<(), String> {
    let path = settings_file().ok_or("pas de dossier pour l'enregistrer")?;
    let text = format!(
        "# Multijoueur (console F8) : ton pseudo et le dernier serveur rejoint (/connect sans adresse y retourne).\r\nNAME={name}\r\nLAST_SERVER={last_server}\r\n"
    );
    std::fs::write(path, text).map_err(|e| e.to_string())
}

/// The name `/name` gave in this run.
static NAME_SET: Mutex<Option<String>> = Mutex::new(None);

/// The account the launcher signed in to (`VICTORY_NET_ACCOUNT`, with its session token in
/// `VICTORY_NET_TOKEN`): its name, if both are there.
fn account() -> Option<&'static (String, String)> {
    static ACCOUNT: OnceLock<Option<(String, String)>> = OnceLock::new();
    ACCOUNT
        .get_or_init(|| {
            let name = std::env::var("VICTORY_NET_ACCOUNT").ok().and_then(|n| victory_net::clean_name(&n))?;
            let token = std::env::var("VICTORY_NET_TOKEN").ok().filter(|t| t.len() >= 32 && t.bytes().all(|b| b.is_ascii_hexdigit()))?;
            Some((name, token))
        })
        .as_ref()
}

/// The player's name: the launcher's account, else `/name` in this run, else saved, else
/// `VICTORY_NET_NAME`, else `Joueur`.
pub fn name() -> String {
    // The saved one read once: `view` asks several times a second, on the thread that draws.
    static SAVED: OnceLock<Option<String>> = OnceLock::new();
    if let Some((account, _)) = account() {
        return account.clone();
    }
    NAME_SET
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .or_else(|| SAVED.get_or_init(|| saved("NAME")).clone())
        .or_else(|| std::env::var("VICTORY_NET_NAME").ok())
        .and_then(|n| victory_net::clean_name(&n))
        .unwrap_or_else(|| "Joueur".to_owned())
}

const HELP: [&str; 11] = [
    "Commandes du jeu (celles du serveur suivent quand tu es connecté) :",
    "  /connect <ip[:port]> [mot de passe]   rejoindre un serveur (port 7777 par défaut ; sans adresse : le dernier)",
    "  /disconnect                           quitter le serveur",
    "  /name <pseudo>                        ton pseudo (lettres, chiffres, _ - . ; 24 au plus)",
    "  /players                              qui est connecté et à quelle distance",
    "  /say <message>, ou un texte sans /    écrire à tous les joueurs",
    "  /pos                                  ta position dans le monde",
    "  /ping                                 le délai jusqu'au serveur",
    "  /clear                                vider la console",
    "  /radar                                montrer ou cacher le radar (joueurs et lieux du serveur)",
    "Entrée valide, Échap ou F8 ferme, ↑ ↓ reprennent ce qui a été tapé, Ctrl+V colle.",
];

/// The radar is shown (`/radar` turns it off and on; `VICTORY_NET_RADAR=0` starts it off).
static RADAR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn radar_on() -> bool {
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| {
        if std::env::var_os("VICTORY_NET_RADAR").is_some_and(|v| v == "0") {
            RADAR.store(false, Ordering::Relaxed);
        }
    });
    RADAR.load(Ordering::Relaxed)
}

/// A command for the server's extensions; false when not joined.
fn to_server(text: &str) -> bool {
    let s = lock();
    match s.outbox.clone() {
        Some(out) if s.status == Status::Online => {
            let _ = out.try_send(ToServer::Command(text.to_owned()).line());
            true
        }
        _ => false,
    }
}

/// A line typed in the console.
pub fn command(input: &str) {
    let input = input.trim();
    if input.is_empty() {
        return;
    }
    say(format!("> {input}"), Tone::Typed);
    let Some(rest) = input.strip_prefix('/') else {
        chat(input);
        return;
    };
    let (cmd, args) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(c, a)| (c, a.trim()));
    match cmd.to_ascii_lowercase().as_str() {
        "help" | "aide" | "?" => {
            {
                let mut s = lock();
                for l in HELP {
                    push(&mut s, l, Tone::Plain);
                }
            }
            to_server("help");
        }
        "radar" => {
            let on = !radar_on();
            RADAR.store(on, Ordering::Relaxed);
            changed();
            say(if on { "Radar affiché." } else { "Radar caché (/radar pour le remettre)." }, Tone::Plain);
        }
        "connect" | "connecter" | "join" => {
            let (address, password) = args.split_once(char::is_whitespace).map_or((args, ""), |(a, p)| (a, p.trim()));
            let address = if address.is_empty() { saved("LAST_SERVER").unwrap_or_default() } else { address.to_owned() };
            if address.is_empty() {
                say("Usage : /connect <ip[:port]> [mot de passe], par exemple /connect 192.168.1.20:7777", Tone::Bad);
                return;
            }
            match victory_net::with_port(&address) {
                Some(full) => connect(full, password.to_owned()),
                None => say(format!("Adresse illisible : « {address} » (ip, ip:port ou nom:port)"), Tone::Bad),
            }
        }
        "disconnect" | "deconnecter" | "déconnecter" | "quit" | "leave" => disconnect("déconnecté"),
        "name" | "nom" | "pseudo" if account().is_some() => say(
            format!("Ton pseudo est celui de ton compte, {} : change de compte dans le lanceur (bouton Compte).", name()),
            Tone::Plain,
        ),
        "name" | "nom" | "pseudo" => match victory_net::clean_name(args) {
            Some(n) => {
                *NAME_SET.lock().unwrap_or_else(|e| e.into_inner()) = Some(n.clone());
                let last = saved("LAST_SERVER").unwrap_or_default();
                match save(&n, &last) {
                    Ok(()) => say(format!("Pseudo : {n}. Il compte à la prochaine connexion."), Tone::Good),
                    Err(e) => say(format!("Pseudo {n} pour cette partie seulement (non enregistré : {e})."), Tone::Bad),
                }
            }
            None => say("Usage : /name <pseudo> (lettres, chiffres, _ - .)", Tone::Bad),
        },
        "players" | "joueurs" | "list" | "liste" => {
            let v = view();
            let mut s = lock();
            if v.status != Status::Online {
                push(&mut s, "Pas connecté à un serveur (/connect).", Tone::Plain);
                return;
            }
            push(&mut s, format!("{} joueur(s) avec toi sur {} :", v.players.len(), v.server), Tone::Plain);
            for p in &v.players {
                let where_ = match (v.me, p.pose) {
                    (Some(me), Some(them)) => format!("à {:.0} m, à {} h", me.distance(&them), clock(me.bearing_to(&them))),
                    (None, Some(_)) => "position connue (la tienne pas encore)".to_owned(),
                    _ => "position pas encore reçue".to_owned(),
                };
                push(&mut s, format!("  {} : {where_}{}", p.name, if p.pose.is_some_and(|q| q.vehicle) { ", en véhicule" } else { "" }), Tone::Plain);
            }
        }
        "say" | "dire" | "chat" | "msg" => chat(args),
        "pos" | "position" => match local_pose() {
            Some(p) => say(
                format!("x {:.1}  y {:.1}  z {:.1}  cap {:.0}°{}", p.x, p.y, p.z, p.heading, if p.vehicle { "  (en véhicule)" } else { "" }),
                Tone::Plain,
            ),
            None => say(
                if POSE_SOURCE.get().is_some() {
                    "Position inconnue pour l'instant (chargement, menu)."
                } else {
                    "La position du joueur n'est pas lisible avec cette version du jeu : les autres ne te verront pas bouger."
                },
                Tone::Bad,
            ),
        },
        "ping" => {
            let mut s = lock();
            match s.outbox.clone() {
                Some(out) if s.status == Status::Online => {
                    // Not 0: the keep-alive pings are 0.
                    let token = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(1, |d| d.as_nanos() as u64)
                        .max(1);
                    s.ping_sent = Some((token, Instant::now()));
                    let _ = out.try_send(ToServer::Ping(token).line());
                }
                _ => push(&mut s, "Pas connecté à un serveur (/connect).", Tone::Plain),
            }
        }
        "clear" | "effacer" | "cls" => {
            lock().lines.clear();
            changed();
        }
        // The server's extensions may know it (/me, /job, /course…).
        other => {
            if !to_server(rest) {
                say(format!("Commande inconnue : /{other} (tape /help ; celles du serveur marchent une fois connecté)"), Tone::Bad);
            }
        }
    }
}

/// Console lines run by themselves once the player is in the world (`VICTORY_NET_AUTORUN`, split by `;`:
/// `/connect 192.168.1.20:7777;salut` joins at each start as a Minecraft server address in the launcher
/// would). In the world: the player's position reads, or 90 s after the first frame when it cannot be
/// read. Called every frame by the console; true once they were run (or there are none).
pub fn autorun(since_start: Duration) -> bool {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    /// The lines left; `None` until the world is there.
    static LEFT: Mutex<Option<VecDeque<String>>> = Mutex::new(None);
    if DONE.load(Ordering::Relaxed) {
        return true;
    }
    let mut left = LEFT.lock().unwrap_or_else(|e| e.into_inner());
    if left.is_none() {
        let Some(lines) = std::env::var("VICTORY_NET_AUTORUN").ok().filter(|v| !v.trim().is_empty()) else {
            DONE.store(true, Ordering::Relaxed);
            return true;
        };
        let ready = if POSE_SOURCE.get().is_some() { local_pose().is_some() } else { since_start > Duration::from_secs(90) };
        if !ready {
            return false;
        }
        tracing::info!(lines = lines.as_str(), "multiplayer: the start's console lines (VICTORY_NET_AUTORUN)");
        *left = Some(lines.split(';').map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect());
    }
    let Some(queue) = left.as_mut() else { return false };
    // One after the other; after a /connect, the next waits until the connection is made or has failed
    // (a message typed meanwhile would find no server).
    while lock().status != Status::Connecting {
        let Some(line) = queue.pop_front() else {
            DONE.store(true, Ordering::Relaxed);
            return true;
        };
        command(&line);
    }
    false
}

fn chat(text: &str) {
    let text = victory_net::clean_text(text, victory_net::MAX_CHAT);
    if text.is_empty() {
        return;
    }
    let out = {
        let s = lock();
        if s.status == Status::Online { s.outbox.clone() } else { None }
    };
    match out {
        Some(out) => {
            let _ = out.try_send(ToServer::Chat(text).line());
        }
        None => say("Pas connecté : tape /connect <ip:port> pour rejoindre un serveur, /help pour l'aide.", Tone::Bad),
    }
}

/// A direction seen from the player's heading (0 ahead, 90 left) as a clock's hour: 12 ahead, 3 on the
/// right, 6 behind, 9 on the left (every font has digits; not every one has slanted arrows).
pub fn clock(bearing: f32) -> u32 {
    let hours = (12 - (bearing / 30.0).round() as i32).rem_euclid(12) as u32;
    if hours == 0 { 12 } else { hours }
}

fn disconnect(why: &str) {
    let mut s = lock();
    if s.status == Status::Off {
        push(&mut s, "Pas connecté.", Tone::Plain);
        return;
    }
    if let Some(out) = s.outbox.take() {
        let _ = out.try_send(ToServer::Bye.line());
    }
    let stream = s.stream.take();
    s.generation += 1;
    s.status = Status::Off;
    forget_server(&mut s);
    let server = std::mem::take(&mut s.server);
    push(&mut s, format!("Déconnecté de {server} ({why})."), Tone::Plain);
    drop(s);
    if let Some(stream) = stream {
        std::thread::spawn(move || {
            // The BYE goes out first.
            std::thread::sleep(Duration::from_millis(200));
            let _ = stream.shutdown(Shutdown::Both);
        });
    }
}

/// Ends connection `generation` from its own threads (if it is still the current one).
fn lost(generation: u64, why: &str, tone: Tone) {
    let mut s = lock();
    if s.generation != generation {
        return;
    }
    s.generation += 1;
    s.status = Status::Off;
    s.outbox = None;
    if let Some(stream) = s.stream.take() {
        let _ = stream.shutdown(Shutdown::Both);
    }
    forget_server(&mut s);
    let server = std::mem::take(&mut s.server);
    push(&mut s, format!("{server} : {why}"), tone);
}

fn connect(address: String, password: String) {
    let generation = {
        let mut s = lock();
        if s.status != Status::Off {
            drop(s);
            disconnect("changement de serveur");
            s = lock();
        }
        s.generation += 1;
        s.status = Status::Connecting;
        s.server = address.clone();
        push(&mut s, format!("Connexion à {address}…"), Tone::Plain);
        s.generation
    };
    let _ = std::thread::Builder::new().name("victory net".into()).spawn(move || {
        if let Err(why) = run(generation, &address, &password) {
            lost(generation, &why, Tone::Bad);
        }
    });
}

/// Reads one line within `limit`, for the start of a connection.
fn read_line(stream: &mut TcpStream, lines: &mut Lines, pending: &mut VecDeque<String>, limit: Duration) -> Result<String, String> {
    let began = Instant::now();
    let mut buf = [0u8; 2048];
    loop {
        if let Some(l) = pending.pop_front() {
            return Ok(l);
        }
        if began.elapsed() > limit {
            return Err("le serveur ne répond pas".to_owned());
        }
        match stream.read(&mut buf) {
            Ok(0) => return Err("le serveur a fermé la connexion".to_owned()),
            Ok(n) => pending.extend(lines.feed(&buf[..n]).map_err(str::to_owned)?),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(format!("connexion perdue ({e})")),
        }
    }
}

/// A connection, from its start to its end; `Err` says why it ended badly.
fn run(generation: u64, address: &str, password: &str) -> Result<(), String> {
    let target = address
        .to_socket_addrs()
        .map_err(|e| format!("adresse introuvable ({e})"))?
        .next()
        .ok_or("adresse introuvable")?;
    let mut stream = TcpStream::connect_timeout(&target, Duration::from_secs(5)).map_err(|e| {
        format!("connexion impossible ({e}). Le serveur tourne-t-il ? Le port est-il ouvert dans le pare-feu ?")
    })?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut lines = Lines::default();
    let mut pending = VecDeque::new();
    let first = read_line(&mut stream, &mut lines, &mut pending, Duration::from_secs(6))?;
    // (Its message of the day comes again after the welcome, as an INFO line.)
    let Some(ToClient::Server { protocol, nonce, build, motd }) = ToClient::parse(&first) else {
        return Err("ce n'est pas un serveur VIctory".to_owned());
    };
    if protocol != PROTOCOL {
        return Err(format!("le serveur parle le protocole {protocol}, ce jeu le {PROTOCOL} : mettez-vous à la même version"));
    }
    let mine = BUILD.get().cloned().unwrap_or_else(|| "-".to_owned());
    if build != "-" && build != mine {
        say("Le serveur demande exactement le même jeu que le sien : il risque de refuser cette version.", Tone::Bad);
    }
    let me = name();
    let hello = ToServer::Hello { protocol: PROTOCOL, build: mine, name: me.clone(), proof: victory_net::proof(&nonce, password) };
    let mut first_lines = hello.line();
    // Signed in from the launcher: the proof of its session token, in the same packet as the HELLO
    // (a server that does not ask for an account only looks at what came with it).
    if let Some((_, token)) = account() {
        first_lines.push_str(&ToServer::Auth(victory_net::proof(&nonce, token)).line());
    }
    stream.write_all(first_lines.as_bytes()).map_err(|e| format!("envoi impossible ({e})"))?;
    let answer = read_line(&mut stream, &mut lines, &mut pending, Duration::from_secs(6))?;
    match ToClient::parse(&answer) {
        Some(ToClient::Welcome { id, tick_hz, online, max }) => {
            let (tx, rx) = sync_channel::<String>(512);
            let mut s = lock();
            if s.generation != generation {
                return Ok(());
            }
            s.status = Status::Online;
            s.title = motd;
            s.max = max;
            s.since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
            s.outbox = Some(tx);
            s.stream = stream.try_clone().ok();
            let server = s.server.clone();
            let _ = save(&me, &server);
            push(&mut s, format!("Connecté à {server} en tant que {me} (joueur n°{id}, {online}/{max} en ligne)."), Tone::Good);
            if POSE_SOURCE.get().is_none() {
                push(&mut s, "Ta position n'est pas lisible avec cette version du jeu : les autres ne te verront pas bouger.", Tone::Bad);
            }
            drop(s);
            let writer = stream.try_clone().map_err(|e| e.to_string())?;
            let _ = std::thread::Builder::new()
                .name("victory net send".into())
                .spawn(move || send_loop(generation, writer, rx, tick_hz.clamp(1, 30)));
        }
        Some(ToClient::Deny(reason)) => return Err(format!("refusé : {reason}")),
        _ => return Err("réponse inattendue du serveur".to_owned()),
    }
    // What the server says, until the end.
    let mut buf = [0u8; 8192];
    loop {
        while let Some(l) = pending.pop_front() {
            if let Some(m) = ToClient::parse(&l)
                && !apply(generation, m)
            {
                return Ok(());
            }
        }
        if lock().generation != generation {
            return Ok(());
        }
        match stream.read(&mut buf) {
            Ok(0) => return Err("le serveur a fermé la connexion".to_owned()),
            Ok(n) => pending.extend(lines.feed(&buf[..n]).map_err(str::to_owned)?),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(format!("connexion perdue ({e})")),
        }
    }
}

/// A message of the server; false when the connection ends with it.
fn apply(generation: u64, m: ToClient) -> bool {
    let mut s = lock();
    if s.generation != generation {
        return false;
    }
    match m {
        ToClient::Join { id, name } => {
            s.players.insert(id, Remote { id, name, pose: None, heard: Instant::now() });
            changed();
        }
        ToClient::Leave { id, name, reason } => {
            s.players.remove(&id);
            push(&mut s, format!("{name} est parti ({reason})."), Tone::Plain);
        }
        ToClient::Pose { id, pose } => {
            // Not `changed()`: moves come ten times a second per player, and the box with the distances
            // is worked out again four times a second anyway.
            if let Some(p) = s.players.get_mut(&id) {
                p.pose = Some(pose);
                p.heard = Instant::now();
            }
        }
        ToClient::Chat { id, name, text } => {
            let line = if id == 0 { format!("[serveur] {text}") } else { format!("<{name}> {text}") };
            push(&mut s, line, Tone::Chat);
        }
        ToClient::Info(text) => push(&mut s, text, Tone::Plain),
        ToClient::Pong(token) => {
            if let Some((sent, at)) = s.ping_sent.take()
                && sent == token
            {
                let ms = at.elapsed().as_millis() as u32;
                s.ping_ms = Some(ms);
                push(&mut s, format!("Délai jusqu'au serveur : {ms} ms."), Tone::Plain);
            }
        }
        ToClient::Kick(reason) => {
            drop(s);
            lost(generation, &format!("déconnecté par le serveur : {reason}"), Tone::Bad);
            return false;
        }
        ToClient::Deny(reason) => {
            drop(s);
            lost(generation, &format!("refusé : {reason}"), Tone::Bad);
            return false;
        }
        // (The launcher's and servers' answers: not sent to a player.)
        ToClient::Server { .. }
        | ToClient::Welcome { .. }
        | ToClient::Status { .. }
        | ToClient::Account(_)
        | ToClient::Entry { .. }
        | ToClient::End
        | ToClient::Verified(_) => {}
        ToClient::Mark(m) => {
            s.marks.insert(m.id, m);
            changed();
        }
        ToClient::Unmark(id) => {
            s.marks.remove(&id);
            changed();
        }
        ToClient::Notify { seconds, text } => {
            s.notice = Some((text.clone(), Instant::now() + Duration::from_secs(u64::from(seconds.clamp(1, 60)))));
            push(&mut s, text, Tone::Good);
        }
        ToClient::Hud { key, text } => {
            set_hud(&mut s.hud, key, text);
            changed();
        }
        ToClient::Teleport(pose) => {
            drop(s);
            ask_game("téléportation", ACTIONS.get().and_then(|a| a.teleport).map(|f| f(pose)));
        }
        ToClient::Time { hour, minute } => {
            drop(s);
            ask_game(&format!("heure {hour}:{minute:02}"), ACTIONS.get().and_then(|a| a.clock).map(|f| f(hour, minute)));
        }
        ToClient::Weather(name) => {
            drop(s);
            ask_game(&format!("météo {name}"), ACTIONS.get().and_then(|a| a.weather).map(|f| f(&name)));
        }
    }
    true
}

/// What came of a request of the server's to the game: said in the console when it could not be made.
fn ask_game(what: &str, done: Option<Result<(), String>>) {
    match done {
        Some(Ok(())) => tracing::info!(what, "multiplayer: the server's request handed to the game"),
        Some(Err(why)) => say(format!("Le serveur demande : {what}, impossible ({why})."), Tone::Bad),
        None => say(format!("Le serveur demande : {what}, que cette version du jeu ne sait pas faire."), Tone::Bad),
    }
}

/// Writes what is queued, and where the player is `tick_hz` times a second (when it moved, and every
/// 2 s regardless, which keeps the connection alive), until the connection ends.
fn send_loop(generation: u64, mut stream: TcpStream, rx: Receiver<String>, tick_hz: u32) {
    let period = Duration::from_millis(1000 / u64::from(tick_hz));
    let mut next = Instant::now();
    let mut last: Option<(Pose, Instant)> = None;
    let mut alive = Instant::now();
    loop {
        let wait = next.saturating_duration_since(Instant::now());
        match rx.recv_timeout(wait) {
            Ok(line) => {
                if stream.write_all(line.as_bytes()).is_err() {
                    lost(generation, "connexion perdue (envoi)", Tone::Bad);
                    return;
                }
                alive = Instant::now();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        next = Instant::now() + period;
        if lock().generation != generation {
            return;
        }
        let pose = local_pose();
        let due = match (pose, last) {
            (Some(p), Some((q, at))) => p != q || at.elapsed() > Duration::from_secs(2),
            (Some(_), None) => true,
            (None, _) => false,
        };
        let line = if due {
            let p = pose.unwrap_or(Pose { x: 0.0, y: 0.0, z: 0.0, heading: 0.0, vehicle: false });
            last = Some((p, Instant::now()));
            Some(ToServer::Pose(p).line())
        } else if alive.elapsed() > Duration::from_secs(4) {
            Some(ToServer::Ping(0).line())
        } else {
            None
        };
        if let Some(line) = line {
            if stream.write_all(line.as_bytes()).is_err() {
                lost(generation, "connexion perdue (envoi)", Tone::Bad);
                return;
            }
            alive = Instant::now();
        }
    }
}

/// A server joined with two other players and some chat, for the console's previews.
#[cfg(test)]
pub(crate) fn preview_state() {
    fn me() -> Option<Pose> {
        Some(Pose { x: 100.0, y: 100.0, z: 10.0, heading: 0.0, vehicle: false })
    }
    set_pose_source(me);
    let mut s = lock();
    s.status = Status::Online;
    s.server = "192.168.1.15:7777".to_owned();
    s.ping_ms = Some(3);
    let at = |x, y, vehicle| Some(Pose { x, y, z: 10.0, heading: 0.0, vehicle });
    s.players.insert(2, Remote { id: 2, name: "Lucas".to_owned(), pose: at(115.0, 120.0, false), heard: Instant::now() });
    s.players.insert(3, Remote { id: 3, name: "Sarah_B".to_owned(), pose: at(-1300.0, 400.0, true), heard: Instant::now() });
    for (text, tone) in [
        ("Console multijoueur. Tape /connect <ip:port> pour rejoindre un serveur, /help pour l'aide.", Tone::Plain),
        ("> /connect 192.168.1.15", Tone::Typed),
        ("Connexion à 192.168.1.15:7777…", Tone::Plain),
        ("Connecté à 192.168.1.15:7777 en tant que Joueur (joueur n°1, 3/8 en ligne).", Tone::Good),
        ("Bienvenue sur le serveur de la bande !", Tone::Plain),
        ("[serveur] Lucas a rejoint la partie (2/8)", Tone::Chat),
        ("<Lucas> salut ! je suis vers le port", Tone::Chat),
        ("> on se retrouve à la plage ?", Tone::Typed),
        ("<Joueur> on se retrouve à la plage ?", Tone::Chat),
        ("<Sarah_B> j'arrive en voiture", Tone::Chat),
    ] {
        push(&mut s, text, tone);
    }
    for m in [
        Mark { id: 1, x: 180.0, y: 160.0, z: 0.0, radius: 0.0, color: 0xffcc00, label: "Garage".into() },
        Mark { id: 2, x: 60.0, y: 40.0, z: 0.0, radius: 40.0, color: 0x4cd08a, label: "Zone sûre".into() },
        Mark { id: 3, x: 900.0, y: 700.0, z: 0.0, radius: 12.0, color: 0xff3b3b, label: "Arrivée".into() },
    ] {
        s.marks.insert(m.id, m);
    }
    set_hud(&mut s.hud, "metier".into(), "Métier : taxi".into());
    set_hud(&mut s.hud, "argent".into(), "Argent : 1 250 $".into());
    s.notice = Some(("La course commence !".into(), Instant::now() + Duration::from_secs(60)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_lines_keep_the_order_they_came_in() {
        let mut hud = Vec::new();
        for (k, t) in [("perso", "Jean Dupont · 32 ans"), ("metier", "Métier : taxi"), ("argent", "Argent : 500 $")] {
            set_hud(&mut hud, k.into(), t.into());
        }
        set_hud(&mut hud, "argent".into(), "Argent : 550 $".into());
        set_hud(&mut hud, "metier".into(), String::new());
        set_hud(&mut hud, "course".into(), String::new());
        let keys: Vec<&str> = hud.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["perso", "argent"]);
        assert_eq!(hud[1].1, "Argent : 550 $");
    }

    #[test]
    fn clock_hours_point_where_the_other_is() {
        assert_eq!(clock(0.0), 12);
        assert_eq!(clock(90.0), 9);
        assert_eq!(clock(-90.0), 3);
        assert_eq!(clock(180.0), 6);
        assert_eq!(clock(-179.0), 6);
        assert_eq!(clock(-30.0), 1);
        assert_eq!(clock(330.0), 1);
        assert_eq!(clock(14.0), 12);
    }

    /// `/connect` against a server of the protocol: the password's proof, the welcome, another player
    /// and where they are, chat both ways, `/disconnect`.
    #[test]
    fn connects_hears_the_others_and_chats() {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let bob = Pose { x: 110.0, y: 20.0, z: 3.0, heading: 0.0, vehicle: true };
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let send = |s: &mut TcpStream, m: ToClient| s.write_all(m.line().as_bytes()).unwrap();
            send(&mut s, ToClient::Server { protocol: PROTOCOL, nonce: "n1".into(), build: "-".into(), motd: "Salut".into() });
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut l = String::new();
            r.read_line(&mut l).unwrap();
            let Some(ToServer::Hello { name, proof, .. }) = ToServer::parse(l.trim_end()) else { panic!("{l}") };
            assert_eq!(proof, victory_net::proof("n1", "secret"));
            send(&mut s, ToClient::Welcome { id: 1, tick_hz: 10, online: 2, max: 8 });
            send(&mut s, ToClient::Join { id: 2, name: "Bob".into() });
            send(&mut s, ToClient::Pose { id: 2, pose: bob });
            send(&mut s, ToClient::Chat { id: 2, name: "Bob".into(), text: "salut".into() });
            loop {
                l.clear();
                r.read_line(&mut l).unwrap();
                if let Some(ToServer::Chat(t)) = ToServer::parse(l.trim_end()) {
                    assert_eq!(t, "coucou");
                    break;
                }
            }
            // What extensions send, then a command of theirs typed in the console.
            let mark = Mark { id: 7, x: 120.0, y: 30.0, z: 0.0, radius: 0.0, color: 0xffcc00, label: "Garage".into() };
            send(&mut s, ToClient::Mark(mark));
            send(&mut s, ToClient::Hud { key: "argent".into(), text: "Argent : 500 $".into() });
            send(&mut s, ToClient::Notify { seconds: 5, text: "Bienvenue".into() });
            loop {
                l.clear();
                r.read_line(&mut l).unwrap();
                if let Some(ToServer::Command(t)) = ToServer::parse(l.trim_end()) {
                    assert_eq!(t, "me salue");
                    break;
                }
            }
            name
        });
        command(&format!("/connect 127.0.0.1:{port} secret"));
        let began = Instant::now();
        loop {
            let v = view();
            let heard = v.lines.iter().any(|l| l.text == "<Bob> salut");
            if v.status == Status::Online && heard && v.players.first().is_some_and(|p| p.pose == Some(bob)) {
                break;
            }
            assert!(began.elapsed() < Duration::from_secs(10), "{v:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
        command("coucou");
        let began = Instant::now();
        loop {
            let v = view();
            if v.marks.len() == 1 && v.hud == [("argent".to_owned(), "Argent : 500 $".to_owned())] && v.notice.as_deref() == Some("Bienvenue") {
                break;
            }
            assert!(began.elapsed() < Duration::from_secs(10), "{v:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
        command("/me salue");
        assert_eq!(server.join().unwrap(), name());
        command("/disconnect");
        let v = view();
        assert_eq!(v.status, Status::Off);
        assert!(v.players.is_empty() && v.marks.is_empty() && v.hud.is_empty() && v.notice.is_none());
        let _ = std::fs::remove_file(settings_file().unwrap());
    }
}
