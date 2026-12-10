//! `victory-server`: a dedicated server for playing VIctory-Fusion with friends, run like a Minecraft
//! server. Each player runs the game on their own PC (from their own dump of the title); the server keeps
//! who is connected, where each one is and the chat, and passes them on ([`victory_net`]'s protocol).
//! Players join from the game's F8 console: `/connect <ip:port>`.
//!
//! - Settings: `server.properties` beside the program (made with its defaults at the first start):
//!   port, players at most, message of the day, password, the game folder whose
//!   `game_scarlett_master.exe` every player must have the same of, how often positions are sent, the
//!   web page's port and its password.
//! - Its console takes commands: `help`, `list`, `say`, `kick`, `ban`, `pardon`, `ext`, `reload`,
//!   `tp`, `time`, `weather`, `notify`, `stop`.
//! - Extensions in Lua (`extensions/`, `scripts.rs`) make game modes and roleplay; the map of the
//!   server (`carte.json`, `map.rs`) is drawn and edited on a web page (`web.rs`).
//! - What it does is also written to `server.log`; banned addresses are kept in `banned-ips.txt`.
//! - Accounts (`accounts.rs`, `comptes.json`), made and opened from the launcher; a server may ask for
//!   one to play (`online-mode`). A server keeps them itself, or leaves them to another (`hub`), which
//!   also lists the servers that announce themselves to it: the launcher's list of servers, with those
//!   that answer on the local network (UDP, the game's port).

mod accounts;
mod map;
mod scripts;
mod vyron;
mod web;

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::io::{BufRead, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use victory_net::{DEFAULT_PORT, Lines, MAX_LINE, Mark, PROTOCOL, Pose, ToClient, ToServer, clean_text};

/// The settings of `server.properties`.
#[derive(Clone, Debug)]
struct Config {
    ip: String,
    port: u16,
    max_players: u32,
    motd: String,
    password: String,
    engine_dir: String,
    require_same_build: bool,
    tick_rate: u32,
    timeout_seconds: u64,
    view_distance: f32,
    http_port: u16,
    admin_password: String,
    online_mode: bool,
    hub: String,
    public: bool,
    allow_register: bool,
    vyron_url: String,
    vyron_key: String,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            ip: String::new(),
            port: DEFAULT_PORT,
            max_players: 8,
            motd: "Serveur VIctory".to_owned(),
            password: String::new(),
            engine_dir: String::new(),
            require_same_build: true,
            tick_rate: 10,
            timeout_seconds: 20,
            view_distance: 0.0,
            http_port: DEFAULT_PORT + 1,
            admin_password: String::new(),
            online_mode: false,
            hub: String::new(),
            public: true,
            allow_register: true,
            vyron_url: String::new(),
            vyron_key: String::new(),
        }
    }
}

const PROPERTIES_HEAD: &str = "\
# Serveur multijoueur VIctory-Fusion, réglé comme le server.properties d'un serveur Minecraft.
# Relancer le serveur après un changement.
#
# server-ip            : l'adresse d'écoute (vide : toutes les cartes réseau de ce PC)
# server-port          : le port TCP (à ouvrir dans le pare-feu et, pour jouer par Internet, à rediriger
#                        sur la box vers ce PC)
# max-players          : joueurs connectés en même temps au plus
# motd                 : le message montré à chaque joueur qui arrive
# password             : un mot de passe (vide : aucun) ; les joueurs le donnent dans /connect
# engine-dir           : le dossier du jeu (avec game_scarlett_master.exe) ; vide : cherché tout seul
# require-same-build   : true : seuls les joueurs qui ont exactement le même jeu que engine-dir entrent
# tick-rate            : envois des positions par seconde (1 à 30)
# timeout-seconds      : un joueur muet plus longtemps est déconnecté
# view-distance        : en mètres, les joueurs plus loin ne sont pas envoyés (0 : tous)
# http-port            : le port de la page web de la carte (http://<adresse>:<port>/ ; 0 : pas de page)
# admin-password       : le mot de passe de la page web ; vide : la page ne s'ouvre que depuis ce PC
#                        (http://127.0.0.1:<port>/). Un serveur hébergé ailleurs a besoin d'un mot de passe.
# online-mode          : true : seuls les joueurs connectés à un compte (lanceur, bouton Compte) entrent,
#                        sous le pseudo de leur compte
# hub                  : le serveur qui tient les comptes et l'annuaire (ip:port) ; vide : celui-ci
#                        (comptes.json à côté du programme)
# public               : true : ce serveur se montre dans la liste du lanceur (l'annuaire de son hub, et
#                        le réseau local)
# allow-register       : true : on peut créer un compte ici depuis le lanceur (si ce serveur tient les comptes)
# vyron-url            : l'adresse du site Vyron qui gère ce serveur (ex. https://vyron.exemple.fr) ; vide : pas de panel
# vyron-key            : la clé API du serveur, créée sur le site (Panel, « Lier un serveur ») ; à garder secrète
";

impl Config {
    fn load(path: &Path) -> Config {
        let mut c = Config::default();
        let Ok(text) = std::fs::read_to_string(path) else {
            let _ = std::fs::write(path, c.render());
            say(&format!("server.properties créé avec les réglages par défaut : {}", path.display()));
            return c;
        };
        let mut http_given = false;
        // (Notepad and PowerShell may begin the file with a byte order mark.)
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "server-ip" => c.ip = v.to_owned(),
                "server-port" => c.port = v.parse().unwrap_or(c.port),
                "max-players" => c.max_players = v.parse().unwrap_or(c.max_players).clamp(1, 64),
                "motd" => c.motd = clean_text(v, victory_net::MAX_CHAT),
                "password" => c.password = v.to_owned(),
                "engine-dir" => c.engine_dir = v.to_owned(),
                "require-same-build" => c.require_same_build = matches!(v, "true" | "1" | "yes" | "oui"),
                "tick-rate" => c.tick_rate = v.parse().unwrap_or(c.tick_rate).clamp(1, 30),
                "timeout-seconds" => c.timeout_seconds = v.parse().unwrap_or(c.timeout_seconds).clamp(5, 600),
                "view-distance" => c.view_distance = v.replace(',', ".").parse().unwrap_or(0.0f32).max(0.0),
                "http-port" => {
                    if let Ok(p) = v.parse() {
                        c.http_port = p;
                        http_given = true;
                    }
                }
                "admin-password" => c.admin_password = v.to_owned(),
                "online-mode" => c.online_mode = matches!(v, "true" | "1" | "yes" | "oui"),
                "hub" => c.hub = v.to_owned(),
                "public" => c.public = matches!(v, "true" | "1" | "yes" | "oui"),
                "allow-register" => c.allow_register = matches!(v, "true" | "1" | "yes" | "oui"),
                "vyron-url" => c.vyron_url = v.to_owned(),
                "vyron-key" => c.vyron_key = v.to_owned(),
                other => say(&format!("server.properties : réglage inconnu ignoré : {other}")),
            }
        }
        // Without a line of its own, the web page is on the game's port + 1.
        if !http_given || (c.http_port != 0 && c.http_port == c.port) {
            c.http_port = c.port.wrapping_add(1).max(1);
        }
        // Older files have no line for the web page or the accounts: they are added with their defaults.
        if !text.contains("http-port") {
            let _ = std::fs::write(path, c.render());
            say("server.properties : réglages de la page web ajoutés (http-port, admin-password)");
        } else if !text.contains("online-mode") {
            let _ = std::fs::write(path, c.render());
            say("server.properties : réglages des comptes ajoutés (online-mode, hub, public, allow-register)");
        } else if !text.contains("vyron-url") {
            let _ = std::fs::write(path, c.render());
            say("server.properties : réglages du panel Vyron ajoutés (vyron-url, vyron-key)");
        }
        c
    }

    fn render(&self) -> String {
        format!(
            "{PROPERTIES_HEAD}server-ip={}\nserver-port={}\nmax-players={}\nmotd={}\npassword={}\nengine-dir={}\nrequire-same-build={}\ntick-rate={}\ntimeout-seconds={}\nview-distance={}\nhttp-port={}\nadmin-password={}\nonline-mode={}\nhub={}\npublic={}\nallow-register={}\nvyron-url={}\nvyron-key={}\n",
            self.ip,
            self.port,
            self.max_players,
            self.motd,
            self.password,
            self.engine_dir,
            self.require_same_build,
            self.tick_rate,
            self.timeout_seconds,
            self.view_distance,
            self.http_port,
            self.admin_password,
            self.online_mode,
            self.hub,
            self.public,
            self.allow_register,
            self.vyron_url,
            self.vyron_key
        )
    }
}

/// A server announced to this one, for the launcher's list.
struct Listed {
    online: u32,
    max: u32,
    flags: String,
    motd: String,
    seen: Instant,
}

/// How long an announced server stays listed without announcing itself again (it does every 30 s).
const LISTED_FOR: Duration = Duration::from_secs(95);
/// Servers listed at most, in all and from one address.
const MOST_LISTED: usize = 256;
const MOST_LISTED_PER_ADDRESS: usize = 8;

/// A connected player.
struct Player {
    name: String,
    addr: SocketAddr,
    out: SyncSender<Arc<str>>,
    stream: TcpStream,
    pose: Option<Pose>,
    moved: bool,
    heard: Instant,
}

#[derive(Default)]
struct World {
    players: BTreeMap<u32, Player>,
    next_id: u32,
    banned: HashSet<IpAddr>,
}

/// Who put a mark on the players' map.
#[derive(Clone, Debug, PartialEq)]
enum Owner {
    /// A visible point or zone of `carte.json`.
    Map,
    /// An extension, by its name.
    Extension(String),
}

/// What the players' map shows, and what the extensions set for everyone.
#[derive(Default)]
struct Shown {
    marks: BTreeMap<u32, (Owner, Option<u32>, Mark)>,
    next_mark: u32,
    clock: Option<(u32, u32)>,
    weather: Option<String>,
}

struct Server {
    config: Config,
    /// The BLAKE3 of the server's game, or `-` if every game is let in.
    build: String,
    world: Mutex<World>,
    folder: PathBuf,
    /// The extensions' thread (none in the tests that do not start it).
    events: OnceLock<Sender<scripts::Event>>,
    map: Mutex<map::Map>,
    shown: Mutex<Shown>,
    extensions: Mutex<Vec<String>>,
    /// The accounts kept here (`comptes.json`).
    accounts: accounts::Accounts,
    /// The servers announced to this one (when it keeps the accounts: `hub` empty).
    listed: Mutex<BTreeMap<SocketAddr, Listed>>,
}

fn log_file() -> &'static Mutex<Option<std::fs::File>> {
    static F: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();
    F.get_or_init(|| Mutex::new(None))
}

/// The last lines said, for the web page.
static RECENT: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

fn recent() -> Vec<String> {
    RECENT.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
}

/// The local time, `HH:MM:SS`.
fn clock() -> String {
    #[cfg(windows)]
    {
        let mut t = windows_sys::Win32::Foundation::SYSTEMTIME {
            wYear: 0,
            wMonth: 0,
            wDayOfWeek: 0,
            wDay: 0,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        };
        // SAFETY: a plain query into our structure.
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
        format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
    }
    #[cfg(not(windows))]
    {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        format!("{:02}:{:02}:{:02} UTC", s / 3600 % 24, s / 60 % 60, s % 60)
    }
}

/// A line on the console and in `server.log`.
fn say(text: &str) {
    let line = format!("[{}] {text}", clock());
    println!("{line}");
    if let Some(f) = log_file().lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = writeln!(f, "{line}");
    }
    let mut r = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    r.push_back(line);
    while r.len() > 200 {
        r.pop_front();
    }
}

/// The game folder: the one set, else `VICTORY_GAME_DIR`, else an `Engine` folder beside the program or
/// a folder above it.
fn engine_dir(set: &str, folder: &Path) -> Option<PathBuf> {
    let has = |d: &Path| d.join("game_scarlett_master.exe").is_file();
    if !set.is_empty() {
        let d = PathBuf::from(set);
        return has(&d).then_some(d);
    }
    if let Some(d) = std::env::var_os("VICTORY_GAME_DIR").map(PathBuf::from).filter(|d| has(d)) {
        return Some(d);
    }
    let mut at = Some(folder);
    while let Some(dir) = at {
        let d = dir.join("Engine");
        if has(&d) {
            return Some(d);
        }
        at = dir.parent();
    }
    None
}

/// The BLAKE3 of a file, as `victory` names a build (`victory_loader::prepare`'s `original_hash`).
fn build_of(exe: &Path) -> std::io::Result<String> {
    let mut f = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(exe)?);
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().to_hex().to_string())
}

/// This PC's address on its network, as friends nearby would type it (no packet is sent: a UDP socket
/// is only pointed somewhere to learn which address the system would use).
fn lan_address() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("10.255.255.255:9").ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_unspecified())
}

fn nonce() -> String {
    let mut h = blake3::Hasher::new();
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    h.update(&t.as_nanos().to_le_bytes());
    h.update(&std::process::id().to_le_bytes());
    let local = 0u8;
    h.update(&(&local as *const u8 as usize).to_le_bytes());
    h.finalize().to_hex()[..24].to_owned()
}

impl Server {
    /// Sends a line to one player; a player whose queue is full (who does not read) is let go.
    fn send(&self, w: &mut World, id: u32, line: &Arc<str>) {
        let full = match w.players.get(&id) {
            Some(p) => matches!(p.out.try_send(line.clone()), Err(TrySendError::Full(_))),
            None => false,
        };
        if full {
            self.drop_player(w, id, "connexion trop lente");
        }
    }

    fn broadcast(&self, w: &mut World, except: Option<u32>, msg: &ToClient) {
        let line: Arc<str> = msg.line().into();
        let ids: Vec<u32> = w.players.keys().copied().filter(|&i| Some(i) != except).collect();
        for id in ids {
            self.send(w, id, &line);
        }
    }

    fn chat_from_server(&self, w: &mut World, text: &str) {
        self.broadcast(w, None, &ToClient::Chat { id: 0, name: "serveur".to_owned(), text: text.to_owned() });
    }

    fn world(&self) -> std::sync::MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn shown(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.shown.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn event(&self, ev: scripts::Event) -> bool {
        self.events.get().is_some_and(|tx| tx.send(ev).is_ok())
    }

    // What the extensions and the web page call (`scripts.rs`, `web.rs`).

    /// Every player: id, name, where.
    fn players(&self) -> Vec<(u32, String, Option<Pose>)> {
        self.world().players.iter().map(|(&id, p)| (id, p.name.clone(), p.pose)).collect()
    }

    fn player(&self, id: u32) -> Option<(String, Option<Pose>)> {
        self.world().players.get(&id).map(|p| (p.name.clone(), p.pose))
    }

    /// A player by name (any case) or number.
    fn find(&self, who: &str) -> Option<u32> {
        let who = who.trim();
        self.world().players.iter().find(|(id, p)| p.name.eq_ignore_ascii_case(who) || id.to_string() == who).map(|(&id, _)| id)
    }

    /// A message to one player, or to all (`None`).
    fn send_to(&self, to: Option<u32>, msg: &ToClient) {
        let mut w = self.world();
        match to {
            Some(id) => {
                let line: Arc<str> = msg.line().into();
                self.send(&mut w, id, &line);
            }
            None => self.broadcast(&mut w, None, msg),
        }
    }

    fn kick(&self, id: u32, reason: &str) {
        let mut w = self.world();
        self.drop_player(&mut w, id, reason);
    }

    /// A chat message of a player's, to everyone.
    fn chat_from(&self, id: u32, text: &str) {
        let mut w = self.world();
        let Some(name) = w.players.get(&id).map(|p| p.name.clone()) else { return };
        say(&format!("<{name}> {text}"));
        self.broadcast(&mut w, None, &ToClient::Chat { id, name, text: text.to_owned() });
    }

    /// The game's clock for one player, or for everyone (and those who come after).
    fn set_clock(&self, to: Option<u32>, hour: u32, minute: u32) {
        if to.is_none() {
            self.shown().clock = Some((hour, minute));
        }
        self.send_to(to, &ToClient::Time { hour, minute });
    }

    fn set_weather(&self, to: Option<u32>, name: &str) {
        if to.is_none() {
            self.shown().weather = Some(name.to_owned());
        }
        self.send_to(to, &ToClient::Weather(name.to_owned()));
    }

    fn map(&self) -> map::Map {
        self.map.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// A new map (from the web page): kept, written to `carte.json`, its visible points and zones shown
    /// to the players, and the extensions told.
    fn set_map(&self, new: map::Map) -> Result<(), String> {
        let new = new.checked()?;
        new.save(&self.folder.join("carte.json"))?;
        *self.map.lock().unwrap_or_else(|e| e.into_inner()) = new.clone();
        self.show_map(&new);
        self.event(scripts::Event::MapChanged);
        Ok(())
    }

    /// The map's marks on the players' map: the old ones taken away, the new ones shown.
    fn show_map(&self, m: &map::Map) {
        let (gone, came) = {
            let mut s = self.shown();
            let gone: Vec<u32> = s.marks.iter().filter(|(_, (o, _, _))| *o == Owner::Map).map(|(&id, _)| id).collect();
            for id in &gone {
                s.marks.remove(id);
            }
            let came = m.marks();
            for mark in &came {
                s.marks.insert(mark.id, (Owner::Map, None, mark.clone()));
            }
            (gone, came)
        };
        for id in gone.into_iter().filter(|id| !came.iter().any(|m| m.id == *id)) {
            self.send_to(None, &ToClient::Unmark(id));
        }
        for mark in came {
            self.send_to(None, &ToClient::Mark(mark));
        }
    }

    /// An extension's mark, to one player or to all; its id.
    fn add_mark(&self, extension: &str, to: Option<u32>, mut mark: Mark) -> u32 {
        let id = {
            let mut s = self.shown();
            s.next_mark = s.next_mark % (map::MAP_MARKS - 1) + 1;
            while s.marks.contains_key(&s.next_mark) {
                s.next_mark = s.next_mark % (map::MAP_MARKS - 1) + 1;
            }
            mark.id = s.next_mark;
            s.marks.insert(mark.id, (Owner::Extension(extension.to_owned()), to, mark.clone()));
            mark.id
        };
        self.send_to(to, &ToClient::Mark(mark));
        id
    }

    fn remove_mark(&self, id: u32) {
        let gone = self.shown().marks.remove(&id);
        if let Some((_, to, _)) = gone {
            self.send_to(to, &ToClient::Unmark(id));
        }
    }

    fn clear_marks_of_extensions(&self) {
        let gone: Vec<(u32, Option<u32>)> = {
            let mut s = self.shown();
            let ids: Vec<(u32, Option<u32>)> =
                s.marks.iter().filter(|(_, (o, _, _))| matches!(o, Owner::Extension(_))).map(|(&id, (_, to, _))| (id, *to)).collect();
            for (id, _) in &ids {
                s.marks.remove(id);
            }
            ids
        };
        for (id, to) in gone {
            self.send_to(to, &ToClient::Unmark(id));
        }
    }

    fn set_extensions(&self, names: Vec<String>) {
        *self.extensions.lock().unwrap_or_else(|e| e.into_inner()) = names;
    }

    /// What a player who just came must see: the marks for them, the clock and the weather.
    fn greet(&self, id: u32) -> Vec<ToClient> {
        let s = self.shown();
        let mut out: Vec<ToClient> =
            s.marks.values().filter(|(_, to, _)| to.is_none_or(|t| t == id)).map(|(_, _, m)| ToClient::Mark(m.clone())).collect();
        if let Some((hour, minute)) = s.clock {
            out.push(ToClient::Time { hour, minute });
        }
        if let Some(w) = &s.weather {
            out.push(ToClient::Weather(w.clone()));
        }
        out
    }

    /// What the launcher's list shows of this server: `p` a password, `c` an account needed, `h` the
    /// accounts kept here, `r` new accounts taken here.
    fn flags(&self) -> String {
        let mut f = String::new();
        if !self.config.password.is_empty() {
            f.push('p');
        }
        if self.config.online_mode {
            f.push('c');
        }
        if self.config.hub.is_empty() {
            f.push('h');
            if self.config.allow_register {
                f.push('r');
            }
        }
        f
    }

    fn online(&self) -> u32 {
        self.world().players.len() as u32
    }

    fn status(&self) -> ToClient {
        ToClient::Status { online: self.online(), max: self.config.max_players, flags: self.flags(), motd: self.config.motd.clone() }
    }

    /// A question asked instead of `HELLO` (by the launcher, or another server): its answer, or `None`
    /// if it is not one.
    fn answer(&self, q: ToServer, from: SocketAddr) -> Option<Vec<ToClient>> {
        let keeps = self.config.hub.is_empty();
        let elsewhere = || Err(format!("les comptes de ce serveur sont sur {} : connecte-toi là", self.config.hub));
        Some(match q {
            ToServer::Status => vec![self.status()],
            ToServer::Register { name, secret } => {
                let r = if !keeps {
                    elsewhere()
                } else if !self.config.allow_register {
                    Err("ce serveur ne prend pas de nouveaux comptes (allow-register)".to_owned())
                } else {
                    self.accounts.register(&name, &secret, from.ip())
                };
                match &r {
                    Ok((n, _)) => say(&format!("compte créé : {n} ({})", from.ip())),
                    Err(e) => say(&format!("compte {name} pas créé ({}) : {e}", from.ip())),
                }
                vec![ToClient::Account(r)]
            }
            ToServer::Login { name, secret } => {
                let r = if keeps { self.accounts.login(&name, &secret, from.ip()) } else { elsewhere() };
                match &r {
                    Ok((n, _)) => say(&format!("connexion au compte {n} ({})", from.ip())),
                    Err(e) => say(&format!("connexion au compte {name} refusée ({}) : {e}", from.ip())),
                }
                vec![ToClient::Account(r)]
            }
            ToServer::List => {
                let mut out = Vec::new();
                if self.config.public {
                    let ToClient::Status { online, max, flags, motd } = self.status() else { unreachable!() };
                    out.push(ToClient::Entry { address: String::new(), online, max, flags, motd });
                }
                if keeps {
                    let mut listed = self.listed.lock().unwrap_or_else(|e| e.into_inner());
                    listed.retain(|_, l| l.seen.elapsed() < LISTED_FOR);
                    for (at, l) in listed.iter() {
                        // One on the hub's own PC: ":port", the hub's host as the launcher reached it.
                        let address = if at.ip().is_loopback() { format!(":{}", at.port()) } else { at.to_string() };
                        out.push(ToClient::Entry { address, online: l.online, max: l.max, flags: l.flags.clone(), motd: l.motd.clone() });
                    }
                }
                out.push(ToClient::End);
                out
            }
            ToServer::Announce { port, online, max, flags, motd } => {
                if !keeps {
                    vec![ToClient::Info("ce serveur ne tient pas d'annuaire".to_owned())]
                } else {
                    let at = SocketAddr::new(from.ip(), port);
                    let mut listed = self.listed.lock().unwrap_or_else(|e| e.into_inner());
                    listed.retain(|_, l| l.seen.elapsed() < LISTED_FOR);
                    // At most a few per address, and so many in all: anyone may announce.
                    let from_there = listed.keys().filter(|a| a.ip() == at.ip() && **a != at).count();
                    if !listed.contains_key(&at) && (listed.len() >= MOST_LISTED || from_there >= MOST_LISTED_PER_ADDRESS) {
                        return Some(vec![ToClient::Info("annuaire plein".to_owned())]);
                    }
                    let new = listed.insert(at, Listed { online, max, flags, motd: motd.clone(), seen: Instant::now() }).is_none();
                    drop(listed);
                    if new {
                        say(&format!("annuaire : « {motd} » ({at}) s'y inscrit"));
                    }
                    vec![ToClient::Info("ok".to_owned())]
                }
            }
            ToServer::Verify { name, nonce, proof } => vec![ToClient::Verified(keeps && self.accounts.verify(&name, &nonce, &proof))],
            _ => return None,
        })
    }

    /// Whether `name` proved one of its account's session tokens (`AUTH`), here or at the hub.
    fn check_account(&self, name: &str, nonce: &str, proof: &str) -> Result<(), String> {
        if self.config.hub.is_empty() {
            return if self.accounts.verify(name, nonce, proof) {
                Ok(())
            } else {
                Err("compte inconnu ici ou session expirée : reconnecte-toi dans le lanceur".to_owned())
            };
        }
        let q = ToServer::Verify { name: name.to_owned(), nonce: nonce.to_owned(), proof: proof.to_owned() };
        match ask_remote(&self.config.hub, &q, false) {
            Ok(a) if a.first() == Some(&ToClient::Verified(true)) => Ok(()),
            Ok(_) => Err(format!("compte refusé par le serveur de comptes {}", self.config.hub)),
            Err(e) => Err(format!("serveur de comptes {} injoignable ({e})", self.config.hub)),
        }
    }

    /// Takes a player out and tells the others.
    fn drop_player(&self, w: &mut World, id: u32, reason: &str) {
        let Some(p) = w.players.remove(&id) else { return };
        let _ = p.out.try_send(ToClient::Kick(reason.to_owned()).line().into());
        // The writer sends what is queued, then the connection closes; a reader blocked on it wakes.
        let stream = p.stream.try_clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            if let Ok(s) = stream {
                let _ = s.shutdown(Shutdown::Both);
            }
        });
        say(&format!("{} ({}) a quitté la partie : {reason}", p.name, p.addr));
        self.broadcast(w, None, &ToClient::Leave { id, name: p.name.clone(), reason: reason.to_owned() });
        // Its own marks go with it.
        self.shown().marks.retain(|_, (_, to, _)| *to != Some(id));
        self.event(scripts::Event::Leave { id, name: p.name, reason: reason.to_owned() });
    }

    /// One connection, from its first line to its end.
    fn serve(self: &Arc<Server>, mut stream: TcpStream, addr: SocketAddr) {
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let n = nonce();
        let hello = ToClient::Server { protocol: PROTOCOL, nonce: n.clone(), build: self.build.clone(), motd: self.config.motd.clone() };
        if stream.write_all(hello.line().as_bytes()).is_err() {
            return;
        }
        let deny = |stream: &mut TcpStream, why: &str| {
            let _ = stream.write_all(ToClient::Deny(why.to_owned()).line().as_bytes());
            let _ = stream.shutdown(Shutdown::Both);
            say(&format!("{addr} refusé : {why}"));
        };
        let mut lines = Lines::default();
        let mut buf = [0u8; 4096];
        let began = Instant::now();
        let mut pending: Vec<String> = Vec::new();
        // The HELLO, within 10 s.
        let (name, build, proof) = loop {
            if let Some(first) = (!pending.is_empty()).then(|| pending.remove(0)) {
                match ToServer::parse(&first) {
                    Some(ToServer::Hello { protocol, build, name, proof }) if protocol == PROTOCOL => break (name, build, proof),
                    Some(ToServer::Hello { protocol, .. }) => {
                        return deny(&mut stream, &format!("version du protocole {protocol}, ce serveur parle la {PROTOCOL} : mets à jour le jeu"));
                    }
                    // The launcher (or another server): one question, one answer.
                    Some(q) => match self.answer(q, addr) {
                        Some(answer) => {
                            let text: String = answer.iter().map(ToClient::line).collect();
                            let _ = stream.write_all(text.as_bytes());
                            let _ = stream.flush();
                            let _ = stream.shutdown(Shutdown::Write);
                            return;
                        }
                        None => return deny(&mut stream, "ce n'est pas un client VIctory"),
                    },
                    None => return deny(&mut stream, "ce n'est pas un client VIctory"),
                }
            }
            if began.elapsed() > Duration::from_secs(10) {
                return deny(&mut stream, "pas de présentation en 10 s");
            }
            match stream.read(&mut buf) {
                Ok(0) => return,
                Ok(k) => match lines.feed(&buf[..k]) {
                    Ok(l) => pending.extend(l),
                    Err(e) => return deny(&mut stream, e),
                },
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => return,
            }
        };
        if self.build != "-" && build != self.build {
            let theirs: String = build.chars().take(12).collect();
            let ours: String = self.build.chars().take(12).collect();
            return deny(&mut stream, &format!("ton jeu n'est pas le même que celui du serveur ({theirs}… contre {ours}…)"));
        }
        if victory_net::proof(&n, &self.config.password) != proof && !self.config.password.is_empty() {
            return deny(&mut stream, "mot de passe faux (/connect <ip:port> <mot de passe>)");
        }
        // A player signed in from the launcher proves its account right after HELLO (`AUTH`); a server
        // that asks for one waits for it a little.
        let mut auth = None;
        let wait_auth = if self.config.online_mode { Duration::from_secs(5) } else { Duration::ZERO };
        let asked = Instant::now();
        loop {
            if let Some(i) = pending.iter().position(|l| l.starts_with("AUTH\t")) {
                if let Some(ToServer::Auth(p)) = ToServer::parse(&pending.remove(i)) {
                    auth = Some(p);
                }
                break;
            }
            if asked.elapsed() >= wait_auth {
                break;
            }
            match stream.read(&mut buf) {
                Ok(0) => return,
                Ok(k) => match lines.feed(&buf[..k]) {
                    Ok(l) => pending.extend(l),
                    Err(e) => return deny(&mut stream, e),
                },
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => return,
            }
        }
        let account = match &auth {
            Some(p) => self.check_account(&name, &n, p),
            None => Err("pas connecté à un compte".to_owned()),
        };
        if self.config.online_mode
            && let Err(why) = &account
        {
            return deny(
                &mut stream,
                &format!("ce serveur demande un compte : connecte-toi dans le lanceur (bouton Compte) puis rejoins-le depuis Serveurs ({why})"),
            );
        }
        // Its queue and the thread that writes it.
        let (tx, rx) = sync_channel::<Arc<str>>(1024);
        let Ok(mut writer) = stream.try_clone() else { return };
        std::thread::Builder::new()
            .name(format!("send {addr}"))
            .spawn(move || {
                for line in rx {
                    if writer.write_all(line.as_bytes()).is_err() {
                        let _ = writer.shutdown(Shutdown::Both);
                        break;
                    }
                }
            })
            .ok();
        let id;
        {
            let mut w = self.world.lock().unwrap_or_else(|e| e.into_inner());
            if w.players.len() as u32 >= self.config.max_players {
                drop(w);
                return deny(&mut stream, &format!("le serveur est plein ({} joueurs)", self.config.max_players));
            }
            if w.players.values().any(|p| p.name.eq_ignore_ascii_case(&name)) {
                drop(w);
                return deny(&mut stream, &format!("le pseudo {name} est déjà pris : change-le avec /name"));
            }
            w.next_id += 1;
            id = w.next_id;
            let Ok(kept) = stream.try_clone() else { return };
            let online = w.players.len() as u32 + 1;
            let welcome = ToClient::Welcome { id, tick_hz: self.config.tick_rate, online, max: self.config.max_players };
            let _ = tx.try_send(welcome.line().into());
            // Who is there, and where.
            for (&other, p) in &w.players {
                let _ = tx.try_send(ToClient::Join { id: other, name: p.name.clone() }.line().into());
                if let Some(pose) = p.pose {
                    let _ = tx.try_send(ToClient::Pose { id: other, pose }.line().into());
                }
            }
            let _ = tx.try_send(ToClient::Info(self.config.motd.clone()).line().into());
            for m in self.greet(id) {
                let _ = tx.try_send(m.line().into());
            }
            w.players.insert(id, Player { name: name.clone(), addr, out: tx, stream: kept, pose: None, moved: false, heard: Instant::now() });
            self.broadcast(&mut w, Some(id), &ToClient::Join { id, name: name.clone() });
            self.chat_from_server(&mut w, &format!("{name} a rejoint la partie ({online}/{})", self.config.max_players));
        }
        say(&format!("{name} ({addr}) a rejoint la partie, joueur n°{id}{}", if account.is_ok() { ", compte vérifié" } else { "" }));
        self.event(scripts::Event::Join(id));

        // Its lines, until it goes. At most 60 lines a second, on average over 2 s.
        let mut allowance = 120.0f32;
        let mut last = Instant::now();
        loop {
            for line in std::mem::take(&mut pending) {
                let now = Instant::now();
                allowance = (allowance + now.duration_since(last).as_secs_f32() * 60.0).min(120.0);
                last = now;
                allowance -= 1.0;
                let mut w = self.world.lock().unwrap_or_else(|e| e.into_inner());
                if !w.players.contains_key(&id) {
                    return;
                }
                if allowance < 0.0 {
                    self.drop_player(&mut w, id, "trop de messages");
                    return;
                }
                if let Some(p) = w.players.get_mut(&id) {
                    p.heard = Instant::now();
                }
                match ToServer::parse(&line) {
                    Some(ToServer::Pose(pose)) => {
                        if let Some(p) = w.players.get_mut(&id) {
                            p.pose = Some(pose);
                            p.moved = true;
                        }
                    }
                    Some(ToServer::Chat(text)) => {
                        // Through the extensions (which may keep it from the others), else to all.
                        if self.events.get().is_none() {
                            say(&format!("<{name}> {text}"));
                            self.broadcast(&mut w, None, &ToClient::Chat { id, name: name.clone(), text });
                        } else {
                            drop(w);
                            self.event(scripts::Event::Chat { id, text });
                        }
                    }
                    Some(ToServer::Command(text)) => {
                        if self.events.get().is_none() {
                            let line: Arc<str> = ToClient::Info(format!("Commande inconnue : /{text}")).line().into();
                            self.send(&mut w, id, &line);
                        } else {
                            drop(w);
                            self.event(scripts::Event::Command { id, text });
                        }
                    }
                    Some(ToServer::Ping(token)) => {
                        let line: Arc<str> = ToClient::Pong(token).line().into();
                        self.send(&mut w, id, &line);
                    }
                    Some(ToServer::Bye) => {
                        self.drop_player(&mut w, id, "déconnecté");
                        return;
                    }
                    // (HELLO again, a late AUTH, the launcher's questions: not in a game.)
                    _ => {}
                }
            }
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(k) => match lines.feed(&buf[..k]) {
                    Ok(l) => pending = l,
                    Err(e) => {
                        let mut w = self.world.lock().unwrap_or_else(|e| e.into_inner());
                        self.drop_player(&mut w, id, e);
                        return;
                    }
                },
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                    if !self.world.lock().unwrap_or_else(|e| e.into_inner()).players.contains_key(&id) {
                        return;
                    }
                }
                Err(_) => break,
            }
        }
        let mut w = self.world.lock().unwrap_or_else(|e| e.into_inner());
        self.drop_player(&mut w, id, "connexion perdue");
    }

    /// Every tick: the positions that changed, to the others (within `view-distance`); every second,
    /// those who said nothing for too long are let go.
    fn tick(self: &Arc<Server>) {
        let period = Duration::from_secs_f64(1.0 / f64::from(self.config.tick_rate));
        let mut checked = Instant::now();
        loop {
            std::thread::sleep(period);
            let mut w = self.world.lock().unwrap_or_else(|e| e.into_inner());
            let moved: Vec<(u32, Pose)> = w
                .players
                .iter_mut()
                .filter_map(|(&id, p)| std::mem::take(&mut p.moved).then_some(p.pose.map(|pose| (id, pose))).flatten())
                .collect();
            if !moved.is_empty() {
                let ids: Vec<u32> = w.players.keys().copied().collect();
                for to in ids {
                    let here = w.players.get(&to).and_then(|p| p.pose);
                    for (from, pose) in &moved {
                        if *from == to {
                            continue;
                        }
                        if self.config.view_distance > 0.0 && here.is_some_and(|h| h.distance(pose) > self.config.view_distance) {
                            continue;
                        }
                        let line: Arc<str> = ToClient::Pose { id: *from, pose: *pose }.line().into();
                        self.send(&mut w, to, &line);
                    }
                }
            }
            if checked.elapsed() >= Duration::from_secs(1) {
                checked = Instant::now();
                let limit = Duration::from_secs(self.config.timeout_seconds);
                let late: Vec<u32> = w.players.iter().filter(|(_, p)| p.heard.elapsed() > limit).map(|(&id, _)| id).collect();
                for id in late {
                    self.drop_player(&mut w, id, "plus de nouvelles (délai dépassé)");
                }
            }
        }
    }

    fn save_bans(&self, w: &World) {
        let mut text = String::from("# Adresses bannies (ban / pardon dans la console du serveur).\n");
        for ip in &w.banned {
            text.push_str(&format!("{ip}\n"));
        }
        let _ = std::fs::write(self.folder.join("banned-ips.txt"), text);
    }

    /// A command typed in the server's console.
    fn command(self: &Arc<Server>, line: &str) -> bool {
        let line = line.trim().trim_start_matches('/');
        let (cmd, rest) = line.split_once(' ').map_or((line, ""), |(c, r)| (c, r.trim()));
        let mut w = self.world.lock().unwrap_or_else(|e| e.into_inner());
        let find = |w: &World, who: &str| w.players.iter().find(|(id, p)| p.name.eq_ignore_ascii_case(who) || id.to_string() == who).map(|(&id, _)| id);
        match cmd {
            "" => {}
            "help" | "aide" | "?" => {
                for l in [
                    "list                  les joueurs connectés, leur adresse et leur position",
                    "say <message>         un message à tous, signé « serveur »",
                    "kick <pseudo> [raison] déconnecte un joueur",
                    "ban <pseudo|ip>       déconnecte et bannit l'adresse (banned-ips.txt)",
                    "pardon <ip>           lève un bannissement",
                    "ext                   les extensions chargées (dossier extensions)",
                    "reload                recharge les extensions et la carte (carte.json)",
                    "tp <pseudo> <x> <y> <z>  téléporte un joueur",
                    "time <h> [min]        l'heure du jeu pour tous",
                    "weather <nom>         la météo pour tous (CLEAR, RAIN, THUNDER…)",
                    "notify <message>      un message en grand sur l'écran de tous",
                    "comptes               les comptes tenus ici (comptes.json) ; comptes suppr <pseudo> en retire un",
                    "annuaire              les serveurs inscrits à l'annuaire de celui-ci",
                    "stop                  prévient les joueurs et arrête le serveur",
                ] {
                    say(l);
                }
            }
            "ext" | "extensions" => {
                let names = self.extensions.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if names.is_empty() {
                    say(&format!("aucune extension chargée ({})", self.folder.join("extensions").display()));
                } else {
                    say(&format!("extensions : {}", names.join(", ")));
                }
            }
            "reload" | "recharger" => {
                drop(w);
                match map::Map::load(&self.folder.join("carte.json")) {
                    Ok(m) => {
                        *self.map.lock().unwrap_or_else(|e| e.into_inner()) = m.clone();
                        self.show_map(&m);
                        say(&format!("carte rechargée : {} point(s), {} zone(s)", m.points.len(), m.zones.len()));
                    }
                    Err(e) => say(&e),
                }
                if !self.event(scripts::Event::Reload) {
                    say("les extensions ne tournent pas");
                }
                return true;
            }
            "tp" | "teleport" => {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                let coords: Option<Vec<f32>> = parts.get(1..4).map(|c| c.iter().filter_map(|v| v.replace(',', ".").parse().ok()).collect());
                match (parts.first().and_then(|who| find(&w, who)), coords) {
                    (Some(id), Some(c)) if c.len() == 3 && c.iter().all(|v| v.is_finite() && v.abs() <= victory_net::MAX_COORD) => {
                        drop(w);
                        self.send_to(Some(id), &ToClient::Teleport(Pose { x: c[0], y: c[1], z: c[2], heading: 0.0, vehicle: false }));
                        say(&format!("téléportation demandée : x {} y {} z {}", c[0], c[1], c[2]));
                        return true;
                    }
                    _ => say("usage : tp <pseudo> <x> <y> <z>"),
                }
            }
            "time" | "heure" => {
                let mut it = rest.split(|c: char| c == ':' || c == 'h' || c.is_whitespace()).filter(|s| !s.is_empty());
                let hour = it.next().and_then(|h| h.parse::<u32>().ok()).filter(|&h| h < 24);
                let minute = it.next().and_then(|m| m.parse::<u32>().ok()).unwrap_or(0).min(59);
                match hour {
                    Some(h) => {
                        drop(w);
                        self.set_clock(None, h, minute);
                        say(&format!("heure du jeu : {h}:{minute:02}"));
                        return true;
                    }
                    None => say("usage : time <heure 0-23> [minutes]"),
                }
            }
            "weather" | "meteo" | "météo" => match victory_net::clean_name(rest) {
                Some(name) => {
                    drop(w);
                    self.set_weather(None, &name.to_uppercase());
                    say(&format!("météo : {}", name.to_uppercase()));
                    return true;
                }
                None => say("usage : weather <nom> (CLEAR, EXTRASUNNY, CLOUDS, RAIN, THUNDER, FOGGY…)"),
            },
            "notify" | "annonce" if !rest.is_empty() => {
                self.broadcast(&mut w, None, &ToClient::Notify { seconds: 6, text: rest.to_owned() });
                say(&format!("annonce : {rest}"));
            }
            "list" | "liste" => {
                say(&format!("{} joueur(s) sur {} :", w.players.len(), self.config.max_players));
                for (id, p) in &w.players {
                    let at = p.pose.map_or("position inconnue".to_owned(), |q| {
                        format!("x {:.0} y {:.0} z {:.0}{}", q.x, q.y, q.z, if q.vehicle { " (en véhicule)" } else { "" })
                    });
                    say(&format!("  n°{id} {} ({}) : {at}, entendu il y a {:.1} s", p.name, p.addr, p.heard.elapsed().as_secs_f32()));
                }
            }
            "say" | "dire" if !rest.is_empty() => {
                say(&format!("<serveur> {rest}"));
                self.chat_from_server(&mut w, rest);
            }
            "kick" | "expulser" => {
                let (who, why) = rest.split_once(' ').map_or((rest, "expulsé par le serveur"), |(a, b)| (a, b));
                match find(&w, who) {
                    Some(id) => self.drop_player(&mut w, id, why),
                    None => say(&format!("personne ne s'appelle « {who} » (list)")),
                }
            }
            "ban" | "bannir" => {
                let ip = match find(&w, rest) {
                    Some(id) => w.players.get(&id).map(|p| p.addr.ip()),
                    None => rest.parse::<IpAddr>().ok(),
                };
                match ip {
                    Some(ip) => {
                        w.banned.insert(ip);
                        let gone: Vec<u32> = w.players.iter().filter(|(_, p)| p.addr.ip() == ip).map(|(&id, _)| id).collect();
                        for id in gone {
                            self.drop_player(&mut w, id, "banni du serveur");
                        }
                        self.save_bans(&w);
                        say(&format!("{ip} est banni"));
                    }
                    None => say(&format!("ni un joueur ni une adresse : « {rest} »")),
                }
            }
            "pardon" => match rest.parse::<IpAddr>() {
                Ok(ip) if w.banned.remove(&ip) => {
                    self.save_bans(&w);
                    say(&format!("{ip} n'est plus banni"));
                }
                _ => say(&format!("« {rest} » n'est pas une adresse bannie")),
            },
            "comptes" | "accounts" => match rest.split_once(' ') {
                Some(("suppr" | "supprimer" | "remove", who)) => {
                    if self.accounts.remove(who.trim()) {
                        say(&format!("compte {} supprimé", who.trim()));
                    } else {
                        say(&format!("pas de compte « {} »", who.trim()));
                    }
                }
                _ if !self.config.hub.is_empty() => say(&format!("les comptes de ce serveur sont sur {}", self.config.hub)),
                _ => {
                    let names = self.accounts.names();
                    say(&format!("{} compte(s){}{}", names.len(), if names.is_empty() { "" } else { " : " }, names.join(", ")));
                }
            },
            "annuaire" | "directory" => {
                let listed = self.listed.lock().unwrap_or_else(|e| e.into_inner());
                let live: Vec<String> = listed
                    .iter()
                    .filter(|(_, l)| l.seen.elapsed() < LISTED_FOR)
                    .map(|(at, l)| format!("{} ({at}, {}/{})", l.motd, l.online, l.max))
                    .collect();
                if live.is_empty() {
                    say("aucun autre serveur inscrit à cet annuaire (hub=<adresse de ce serveur> dans leur server.properties)");
                } else {
                    say(&format!("{} serveur(s) inscrit(s) : {}", live.len(), live.join(" ; ")));
                }
            }
            "stop" | "arreter" | "arrêter" => {
                let ids: Vec<u32> = w.players.keys().copied().collect();
                for id in ids {
                    self.drop_player(&mut w, id, "le serveur s'arrête");
                }
                say("arrêt du serveur");
                return false;
            }
            other => say(&format!("commande inconnue : {other} (help)")),
        }
        true
    }
}

/// One question to another server (its hub): the answer, up to `END` when `until_end`, else its first line.
fn ask_remote(address: &str, q: &ToServer, until_end: bool) -> Result<Vec<ToClient>, String> {
    use std::net::ToSocketAddrs;
    let full = victory_net::with_port(address).ok_or("adresse illisible")?;
    let target = full.to_socket_addrs().map_err(|e| format!("adresse introuvable ({e})"))?.next().ok_or("adresse introuvable")?;
    let mut s = TcpStream::connect_timeout(&target, Duration::from_secs(3)).map_err(|e| e.to_string())?;
    let _ = s.set_nodelay(true);
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(3)));
    let mut lines = Lines::default();
    let mut got: VecDeque<String> = VecDeque::new();
    let mut buf = [0u8; 4096];
    let mut asked = false;
    let mut out = Vec::new();
    let began = Instant::now();
    loop {
        while let Some(l) = got.pop_front() {
            if !asked {
                if !matches!(ToClient::parse(&l), Some(ToClient::Server { .. })) {
                    return Err("ce n'est pas un serveur VIctory".to_owned());
                }
                s.write_all(q.line().as_bytes()).map_err(|e| e.to_string())?;
                asked = true;
                continue;
            }
            match ToClient::parse(&l) {
                Some(ToClient::End) => return Ok(out),
                Some(m) => {
                    out.push(m);
                    if !until_end {
                        return Ok(out);
                    }
                }
                None => {}
            }
        }
        if began.elapsed() > Duration::from_secs(6) {
            return Err("pas de réponse".to_owned());
        }
        match s.read(&mut buf) {
            Ok(0) => return if asked { Ok(out) } else { Err("connexion fermée".to_owned()) },
            Ok(n) => got.extend(lines.feed(&buf[..n]).map_err(str::to_owned)?),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                return Err("pas de réponse".to_owned());
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Every 30 s: this server, to its hub's directory.
fn announce(server: Arc<Server>) {
    let mut listed = None;
    loop {
        let ToClient::Status { online, max, flags, motd } = server.status() else { unreachable!() };
        let q = ToServer::Announce { port: server.config.port, online, max, flags, motd };
        let now = ask_remote(&server.config.hub, &q, false);
        match (&now, listed) {
            (Ok(_), Some(true)) | (Err(_), Some(false)) => {}
            (Ok(_), _) => say(&format!("inscrit à l'annuaire de {} (liste des serveurs du lanceur)", server.config.hub)),
            (Err(e), _) => say(&format!("annuaire de {} injoignable : {e} (nouvel essai toutes les 30 s)", server.config.hub)),
        }
        listed = Some(now.is_ok());
        std::thread::sleep(Duration::from_secs(30));
    }
}

/// The answer to the launcher's look for servers on the local network: `VICTORY?` in a UDP packet to the
/// game's port gets `VICTORY! <port> <online> <max> <flags> <motd>`.
fn discovery(server: Arc<Server>, bind: String) {
    let socket = match std::net::UdpSocket::bind(&bind) {
        Ok(s) => s,
        Err(e) => {
            say(&format!("découverte sur le réseau local impossible sur {bind} (UDP) : {e}"));
            return;
        }
    };
    let mut buf = [0u8; 64];
    loop {
        // (On Windows a send to a closed port makes the next receive fail once: it goes on.)
        let Ok((n, from)) = socket.recv_from(&mut buf) else { continue };
        if !buf[..n].starts_with(b"VICTORY?") {
            continue;
        }
        let ToClient::Status { online, max, flags, motd } = server.status() else { continue };
        let reply = format!("VICTORY!\t{}\t{online}\t{max}\t{flags}\t{}\n", server.config.port, clean_text(&motd, victory_net::MAX_CHAT));
        let _ = socket.send_to(reply.as_bytes(), from);
    }
}

fn main() {
    let folder = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
    let mut args = std::env::args().skip(1);
    let mut config_path = folder.join("server.properties");
    let mut port_arg = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" => config_path = args.next().map(PathBuf::from).unwrap_or(config_path),
            "--port" => port_arg = args.next().and_then(|p| p.parse::<u16>().ok()),
            "--help" | "-h" => {
                println!("victory-server [--config <server.properties>] [--port <port>]");
                return;
            }
            other => println!("argument inconnu ignoré : {other}"),
        }
    }
    let folder = config_path.parent().map_or(folder, Path::to_path_buf);
    *log_file().lock().unwrap_or_else(|e| e.into_inner()) =
        std::fs::OpenOptions::new().create(true).append(true).open(folder.join("server.log")).ok();
    say(&format!("victory-server {} (protocole {PROTOCOL})", env!("CARGO_PKG_VERSION")));
    let mut config = Config::load(&config_path);
    if let Some(p) = port_arg {
        config.port = p;
        if config.http_port == p {
            config.http_port = p.wrapping_add(1).max(1);
        }
    }

    let build = match engine_dir(&config.engine_dir, &folder) {
        Some(dir) => match build_of(&dir.join("game_scarlett_master.exe")) {
            Ok(b) => {
                say(&format!("jeu du serveur : {} (version {}…)", dir.display(), &b[..16]));
                if config.require_same_build { b } else { "-".to_owned() }
            }
            Err(e) => {
                say(&format!("jeu du serveur illisible ({e}) : toutes les versions sont acceptées"));
                "-".to_owned()
            }
        },
        None => {
            say("dossier du jeu introuvable (engine-dir dans server.properties) : toutes les versions sont acceptées");
            "-".to_owned()
        }
    };
    let mut banned = HashSet::new();
    if let Ok(text) = std::fs::read_to_string(folder.join("banned-ips.txt")) {
        banned.extend(text.lines().filter_map(|l| l.trim().parse::<IpAddr>().ok()));
    }
    let bind = if config.ip.is_empty() { format!("0.0.0.0:{}", config.port) } else { format!("{}:{}", config.ip, config.port) };
    let listener = match TcpListener::bind(&bind) {
        Ok(l) => l,
        Err(e) => {
            say(&format!("impossible d'écouter sur {bind} : {e} (port déjà pris ? autre serveur lancé ?)"));
            std::process::exit(1);
        }
    };
    let carte = match map::Map::load(&folder.join("carte.json")) {
        Ok(m) => m,
        Err(e) => {
            say(&format!("{e} : carte vide pour cette fois (le fichier n'est pas touché)"));
            map::Map::default()
        }
    };
    let accounts = match accounts::Accounts::load(folder.join("comptes.json")) {
        Ok(a) => a,
        Err(e) => {
            say(&e);
            std::process::exit(1);
        }
    };
    let server = Arc::new(Server {
        config: config.clone(),
        build,
        world: Mutex::new(World { banned, ..World::default() }),
        folder: folder.clone(),
        events: OnceLock::new(),
        map: Mutex::new(carte.clone()),
        shown: Mutex::new(Shown::default()),
        extensions: Mutex::new(Vec::new()),
        accounts,
        listed: Mutex::new(BTreeMap::new()),
    });
    server.show_map(&carte);
    say(&format!("en écoute sur {bind}, {} joueurs au plus{}", config.max_players, if config.password.is_empty() { "" } else { ", avec mot de passe" }));
    if config.hub.is_empty() {
        say(&format!(
            "comptes : {} (comptes.json){}{} ; annuaire des serveurs : celui-ci",
            server.accounts.count(),
            if config.allow_register { ", inscription ouverte depuis le lanceur" } else { "" },
            if config.online_mode { " ; un compte est demandé pour jouer (online-mode)" } else { "" }
        ));
    } else {
        say(&format!(
            "comptes et annuaire : sur {}{}",
            config.hub,
            if config.online_mode { " ; un compte est demandé pour jouer (online-mode)" } else { "" }
        ));
    }
    // Listed: in its hub's directory (announced every 30 s) and on the local network (UDP, same port).
    if config.public {
        if !config.hub.is_empty() {
            let s = server.clone();
            std::thread::Builder::new().name("announce".into()).spawn(move || announce(s)).ok();
        }
        let s = server.clone();
        let udp = if config.ip.is_empty() { format!("0.0.0.0:{}", config.port) } else { format!("{}:{}", config.ip, config.port) };
        std::thread::Builder::new().name("discovery".into()).spawn(move || discovery(s, udp)).ok();
    }
    say(&format!("sur ce PC : /connect 127.0.0.1:{}", config.port));
    if let Some(ip) = lan_address() {
        say(&format!("sur le même réseau : /connect {ip}:{}", config.port));
    }
    say(&format!("par Internet : redirige le port TCP {} de ta box vers ce PC, puis donne ton adresse publique", config.port));
    // The extensions, on their own thread.
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = server.events.set(tx);
    let s = server.clone();
    std::thread::Builder::new().name("extensions".into()).spawn(move || scripts::run(s, rx)).ok();
    // The map's web page.
    if config.http_port != 0 {
        web::start(server.clone());
    }
    // The Vyron panel, when this server is linked to one (vyron-url, vyron-key).
    match (config.vyron_url.trim().is_empty(), config.vyron_key.trim().is_empty()) {
        (false, false) => {
            let s = server.clone();
            std::thread::Builder::new().name("vyron".into()).spawn(move || vyron::run(s)).ok();
        }
        (false, true) => say("panel Vyron : vyron-url est réglé mais vyron-key est vide (crée la clé sur le site, Panel)"),
        _ => {}
    }
    say("tape « help » pour les commandes");

    let s = server.clone();
    std::thread::Builder::new().name("tick".into()).spawn(move || s.tick()).ok();
    let s = server.clone();
    std::thread::Builder::new()
        .name("accept".into())
        .spawn(move || {
            for conn in listener.incoming() {
                let Ok(stream) = conn else { continue };
                let Ok(addr) = stream.peer_addr() else { continue };
                if s.world.lock().unwrap_or_else(|e| e.into_inner()).banned.contains(&addr.ip()) {
                    let mut stream = stream;
                    let _ = stream.write_all(ToClient::Deny("tu es banni de ce serveur".into()).line().as_bytes());
                    say(&format!("{addr} refusé : banni"));
                    continue;
                }
                let s = s.clone();
                std::thread::Builder::new().name(format!("player {addr}")).spawn(move || s.serve(stream, addr)).ok();
            }
        })
        .ok();

    // The console: commands until `stop` (or the end of the input, then the server keeps running).
    let stdin = std::io::stdin();
    let mut line = String::new();
    loop {
        line.clear();
        match stdin.lock().read_line(&mut line) {
            Ok(0) | Err(_) => loop {
                std::thread::sleep(Duration::from_secs(3600));
            },
            Ok(_) => {
                if line.len() > MAX_LINE {
                    continue;
                }
                if !server.command(&line) {
                    std::thread::sleep(Duration::from_millis(500));
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    fn start(config: Config, build: &str) -> (Arc<Server>, SocketAddr) {
        start_in(config, build, std::env::temp_dir(), map::Map::default())
    }

    fn start_in(config: Config, build: &str, folder: PathBuf, carte: map::Map) -> (Arc<Server>, SocketAddr) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = Arc::new(Server {
            config,
            build: build.to_owned(),
            world: Mutex::new(World::default()),
            folder,
            events: OnceLock::new(),
            map: Mutex::new(carte.clone()),
            shown: Mutex::new(Shown::default()),
            extensions: Mutex::new(Vec::new()),
            accounts: accounts::Accounts::load(std::env::temp_dir().join(format!("victory-comptes-test-{}-{}.json", std::process::id(), addr.port())))
                .unwrap(),
            listed: Mutex::new(BTreeMap::new()),
        });
        server.show_map(&carte);
        let s = server.clone();
        std::thread::spawn(move || s.tick());
        let s = server.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let stream = conn.unwrap();
                let peer = stream.peer_addr().unwrap();
                let s = s.clone();
                std::thread::spawn(move || s.serve(stream, peer));
            }
        });
        (server, addr)
    }

    struct Client {
        out: TcpStream,
        r: BufReader<TcpStream>,
    }

    impl Client {
        fn join(addr: SocketAddr, name: &str, build: &str, password: &str) -> (Client, ToClient) {
            let s = TcpStream::connect(addr).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut c = Client { out: s.try_clone().unwrap(), r: BufReader::new(s) };
            let Some(ToClient::Server { nonce, .. }) = c.next() else { panic!("no SERVER line") };
            let hello = ToServer::Hello { protocol: PROTOCOL, build: build.into(), name: name.into(), proof: victory_net::proof(&nonce, password) };
            c.send(&hello);
            let first = c.next().unwrap();
            (c, first)
        }
        fn send(&mut self, m: &ToServer) {
            self.out.write_all(m.line().as_bytes()).unwrap();
        }
        fn next(&mut self) -> Option<ToClient> {
            let mut l = String::new();
            self.r.read_line(&mut l).ok()?;
            ToClient::parse(l.trim_end_matches('\n'))
        }
        /// The next message that `want` takes, skipping others.
        #[track_caller]
        fn wait(&mut self, want: impl Fn(&ToClient) -> bool) -> ToClient {
            let mut skipped = Vec::new();
            for _ in 0..50 {
                match self.next() {
                    Some(m) if want(&m) => return m,
                    Some(m) => skipped.push(m),
                    None => break,
                }
            }
            panic!("not seen; skipped: {skipped:#?}");
        }
    }

    #[test]
    fn two_players_see_each_other_move_and_chat_then_one_leaves() {
        let (_server, addr) = start(Config::default(), "-");
        let (mut a, wa) = Client::join(addr, "Alice", "x", "");
        assert!(matches!(wa, ToClient::Welcome { id: 1, online: 1, .. }), "{wa:?}");
        let (mut b, wb) = Client::join(addr, "Bob", "y", "");
        assert!(matches!(wb, ToClient::Welcome { id: 2, online: 2, .. }), "{wb:?}");
        // Bob learns of Alice; Alice of Bob.
        b.wait(|m| matches!(m, ToClient::Join { id: 1, name } if name == "Alice"));
        a.wait(|m| matches!(m, ToClient::Join { id: 2, name } if name == "Bob"));
        let pose = Pose { x: 10.0, y: 20.0, z: 3.0, heading: 45.0, vehicle: false };
        a.send(&ToServer::Pose(pose));
        assert_eq!(b.wait(|m| matches!(m, ToClient::Pose { .. })), ToClient::Pose { id: 1, pose });
        b.send(&ToServer::Chat("coucou".into()));
        a.wait(|m| matches!(m, ToClient::Chat { id: 2, text, .. } if text == "coucou"));
        b.send(&ToServer::Ping(9));
        b.wait(|m| *m == ToClient::Pong(9));
        b.send(&ToServer::Bye);
        a.wait(|m| matches!(m, ToClient::Leave { id: 2, .. }));
    }

    /// One question of the launcher's: its answer lines, up to `END` or the connection's end.
    fn ask(addr: SocketAddr, q: &ToServer) -> Vec<ToClient> {
        let s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut c = Client { out: s.try_clone().unwrap(), r: BufReader::new(s) };
        assert!(matches!(c.next(), Some(ToClient::Server { .. })));
        c.send(q);
        let mut out = Vec::new();
        while let Some(m) = c.next() {
            let end = m == ToClient::End;
            out.push(m);
            if end {
                break;
            }
        }
        out
    }

    /// An account made from the launcher opens an `online-mode` server to the game, which proves its
    /// session token after the HELLO; a wrong proof is refused; the list shows the server itself.
    #[test]
    fn an_account_opens_an_online_mode_server_and_the_list_shows_it() {
        let (_server, addr) = start(Config { online_mode: true, ..Config::default() }, "-");
        let secret = "5e".repeat(32);
        let made = ask(addr, &ToServer::Register { name: "Lea".into(), secret });
        let [ToClient::Account(Ok((name, token)))] = made.as_slice() else { panic!("no account: {made:?}") };
        assert_eq!(name, "Lea");
        let status = ask(addr, &ToServer::Status);
        let [ToClient::Status { online: 0, flags, .. }] = status.as_slice() else { panic!("no status: {status:?}") };
        assert_eq!(flags, "chr");
        let list = ask(addr, &ToServer::List);
        assert!(matches!(&list[..], [ToClient::Entry { address, .. }, ToClient::End] if address.is_empty()), "{list:?}");
        let join = |proof_of: &str| {
            let s = TcpStream::connect(addr).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
            let mut c = Client { out: s.try_clone().unwrap(), r: BufReader::new(s) };
            let Some(ToClient::Server { nonce, .. }) = c.next() else { panic!("no SERVER line") };
            let hello = ToServer::Hello { protocol: PROTOCOL, build: "-".into(), name: "Lea".into(), proof: "-".into() };
            let auth = ToServer::Auth(victory_net::proof(&nonce, proof_of));
            c.out.write_all(format!("{}{}", hello.line(), auth.line()).as_bytes()).unwrap();
            c.next().unwrap()
        };
        assert!(matches!(join(&"00".repeat(32)), ToClient::Deny(why) if why.contains("compte")));
        assert!(matches!(join(token), ToClient::Welcome { online: 1, .. }));

        // Another server that keeps its accounts on the first one (`hub`) asks it about the same token.
        let (_other, other) = start(Config { online_mode: true, hub: addr.to_string(), ..Config::default() }, "-");
        let s = TcpStream::connect(other).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        let mut c = Client { out: s.try_clone().unwrap(), r: BufReader::new(s) };
        let Some(ToClient::Server { nonce, .. }) = c.next() else { panic!("no SERVER line") };
        let hello = ToServer::Hello { protocol: PROTOCOL, build: "-".into(), name: "Lea".into(), proof: "-".into() };
        c.out.write_all(format!("{}{}", hello.line(), ToServer::Auth(victory_net::proof(&nonce, token)).line()).as_bytes()).unwrap();
        assert!(matches!(c.next(), Some(ToClient::Welcome { online: 1, .. })));
    }

    /// The example extensions, as a fresh server writes them: a welcome, the commands of all of them,
    /// a job kept on the screen and in `donnees`, a chat heard only nearby, a safe zone announced.
    #[test]
    fn the_example_extensions_greet_answer_and_keep_lines_on_screen() {
        let dir = std::env::temp_dir().join(format!("victory-server-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zone = map::Zone {
            id: 1,
            name: "Hôpital".into(),
            category: "sure".into(),
            radius: 20.0,
            color: "#4cd08a".into(),
            visible: true,
            ..map::Zone::default()
        };
        let checkpoint = |id, name: &str, x| map::Point { id, name: name.into(), category: "course".into(), x, ..map::Point::default() };
        let points = vec![checkpoint(1, "1 Départ", 50.0), checkpoint(2, "2 Arrivée", 100.0)];
        let carte = map::Map { zones: vec![zone], points, ..map::Map::default() };
        let (server, addr) = start_in(Config::default(), "-", dir.clone(), carte);
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = server.events.set(tx);
        let s = server.clone();
        std::thread::spawn(move || scripts::run(s, rx));
        let at = |x, y| Pose { x, y, z: 0.0, heading: 0.0, vehicle: false };

        let (mut a, _) = Client::join(addr, "Alice", "x", "");
        a.wait(|m| matches!(m, ToClient::Mark(k) if k.label == "Hôpital" && k.radius == 20.0));
        a.wait(|m| matches!(m, ToClient::Notify { text, .. } if text.contains("Bienvenue") && text.contains("Alice")));
        a.wait(|m| matches!(m, ToClient::Hud { key, text } if key == "argent" && text == "Argent : 500 $"));
        let loaded = server.extensions.lock().unwrap().clone();
        assert_eq!(loaded, ["bienvenue", "course", "roleplay", "zones"]);
        a.send(&ToServer::Command("help".into()));
        a.wait(|m| matches!(m, ToClient::Info(t) if t.contains("/metier")));
        a.send(&ToServer::Command("metier taxi".into()));
        a.wait(|m| matches!(m, ToClient::Hud { key, text } if key == "metier" && text == "Métier : taxi"));
        a.send(&ToServer::Command("nimporte quoi".into()));
        a.wait(|m| matches!(m, ToClient::Info(t) if t.contains("Commande inconnue")));
        // Into the safe zone.
        a.send(&ToServer::Pose(at(5.0, 5.0)));
        a.wait(|m| matches!(m, ToClient::Notify { text, .. } if text.contains("zone sûre")));

        // Bob far away does not hear Alice; near her, she hears him.
        let (mut b, _) = Client::join(addr, "Bob", "x", "");
        b.send(&ToServer::Pose(at(900.0, 900.0)));
        a.wait(|m| matches!(m, ToClient::Pose { pose, .. } if pose.x == 900.0));
        a.send(&ToServer::Chat("tu m'entends ?".into()));
        a.wait(|m| matches!(m, ToClient::Chat { name, text, .. } if name == "Alice" && text == "tu m'entends ?"));
        b.send(&ToServer::Pose(at(8.0, 5.0)));
        b.send(&ToServer::Chat("oui".into()));
        a.wait(|m| matches!(m, ToClient::Chat { name, text, .. } if name == "Bob" && text == "oui"));
        // (The first a player hears from: the welcome extension's line is the server's.)
        let heard = b.wait(|m| matches!(m, ToClient::Chat { name, .. } if name != "serveur"));
        assert!(matches!(heard, ToClient::Chat { ref text, .. } if text == "oui"), "Bob heard Alice from 900 m: {heard:?}");
        // /me goes to those near.
        b.send(&ToServer::Command("me salue".into()));
        a.wait(|m| matches!(m, ToClient::Chat { text, .. } if text == "* Bob salue"));
        // Alice makes her character: it is shown, and speaks for her.
        a.send(&ToServer::Command("personnage jean dupont 32".into()));
        a.wait(|m| matches!(m, ToClient::Hud { key, text } if key == "perso" && text == "Jean Dupont · 32 ans"));
        a.send(&ToServer::Chat("bonjour".into()));
        b.wait(|m| matches!(m, ToClient::Chat { name, text, .. } if name == "Jean_Dupont" && text == "bonjour"));
        a.send(&ToServer::Command("me sourit".into()));
        b.wait(|m| matches!(m, ToClient::Chat { text, .. } if text == "* Jean Dupont sourit"));

        // A race over the map's two points of category « course » (5 s of countdown).
        a.send(&ToServer::Command("course".into()));
        a.send(&ToServer::Command("course go".into()));
        a.wait(|m| matches!(m, ToClient::Notify { text, .. } if text == "Partez !"));
        let ToClient::Mark(first) = a.wait(|m| matches!(m, ToClient::Mark(k) if k.label == "Point 1")) else { unreachable!() };
        assert!(first.id < victory_net::MAP_MARKS && first.x == 50.0 && first.radius == 12.0, "{first:?}");
        a.wait(|m| matches!(m, ToClient::Hud { key, text } if key == "course" && text == "Course : point 1 / 2"));
        a.send(&ToServer::Pose(at(52.0, 3.0)));
        a.wait(|m| *m == ToClient::Unmark(first.id));
        a.wait(|m| matches!(m, ToClient::Mark(k) if k.label == "Arrivée" && k.x == 100.0));
        a.send(&ToServer::Pose(at(100.0, 1.0)));
        a.wait(|m| matches!(m, ToClient::Hud { key, text } if key == "course" && text.is_empty()));
        a.wait(|m| matches!(m, ToClient::Notify { text, .. } if text.starts_with("Arrivée : ")));

        // The job is kept on disk (every 2 s).
        let file = dir.join("donnees").join("roleplay.json");
        let mut kept = String::new();
        for _ in 0..40 {
            kept = std::fs::read_to_string(&file).unwrap_or_default();
            if kept.contains("taxi") {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(kept.contains("taxi") && kept.contains("joueur.alice") && kept.contains("Dupont"), "{kept}");
        drop((a, b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrong_build_password_and_taken_names_are_denied() {
        let config = Config { password: "secret".into(), max_players: 2, ..Config::default() };
        let (_server, addr) = start(config, "abcdef0123456789");
        let (_, m) = Client::join(addr, "A", "ffff", "secret");
        assert!(matches!(m, ToClient::Deny(ref r) if r.contains("même")), "{m:?}");
        let (_, m) = Client::join(addr, "A", "abcdef0123456789", "faux");
        assert!(matches!(m, ToClient::Deny(ref r) if r.contains("mot de passe")), "{m:?}");
        let (_a, m) = Client::join(addr, "A", "abcdef0123456789", "secret");
        assert!(matches!(m, ToClient::Welcome { .. }), "{m:?}");
        let (_, m) = Client::join(addr, "a", "abcdef0123456789", "secret");
        assert!(matches!(m, ToClient::Deny(ref r) if r.contains("pris")), "{m:?}");
        let (_b, m) = Client::join(addr, "B", "abcdef0123456789", "secret");
        assert!(matches!(m, ToClient::Welcome { .. }), "{m:?}");
        let (_, m) = Client::join(addr, "C", "abcdef0123456789", "secret");
        assert!(matches!(m, ToClient::Deny(ref r) if r.contains("plein")), "{m:?}");
    }

    #[test]
    fn properties_read_back_as_written() {
        let dir = std::env::temp_dir().join(format!("victory-server-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.properties");
        let _ = std::fs::remove_file(&path);
        let first = Config::load(&path);
        assert!(path.is_file());
        assert_eq!(first.port, DEFAULT_PORT);
        let changed = Config { port: 25565, max_players: 4, motd: "Salut".into(), view_distance: 500.0, ..first };
        std::fs::write(&path, changed.render()).unwrap();
        let again = Config::load(&path);
        assert_eq!((again.port, again.max_players, again.motd.as_str(), again.view_distance), (25565, 4, "Salut", 500.0));
        // Saved by Notepad or PowerShell with a byte order mark.
        std::fs::write(&path, "\u{feff}server-port=7790\r\nmax-players=3\r\n").unwrap();
        let marked = Config::load(&path);
        assert_eq!((marked.port, marked.max_players), (7790, 3));
        // No http-port line: the web page is on the game's port + 1, and the line is added.
        assert_eq!(marked.http_port, 7791);
        assert!(std::fs::read_to_string(&path).unwrap().contains("http-port=7791"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
