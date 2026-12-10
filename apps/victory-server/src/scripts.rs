//! The server's extensions: Lua 5.4 files in the `extensions` folder beside the program (`nom.lua`, or
//! `nom/main.lua` for one made of several files), for game modes, roleplay, anything the server should
//! do on its own. `LISEZMOI-MULTIJOUEUR.md` (« Extensions ») lists what they can call.
//!
//! They all run on one thread of their own, which gets what happens (a player arrives, leaves, writes,
//! types a command, enters a zone of the map) through a channel: the network's threads never wait for
//! an extension. Each extension has its own globals (its `_ENV`), its own `store` (kept in
//! `donnees/<nom>.json`), and its calls are stopped after 2 s, so a loop without end takes the server
//! down with it. No file, process or network library is open to them.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use mlua::{Function, IntoLuaMulti, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, Value, Variadic};
use victory_net::{Mark, Pose, ToClient};

use crate::{Server, say};

/// What happens, for the extensions.
#[derive(Debug)]
pub enum Event {
    Join(u32),
    Leave { id: u32, name: String, reason: String },
    /// A chat message, passed on to all unless an extension's `chat` handler returns `false`.
    Chat { id: u32, text: String },
    /// `/something` a player typed that the game itself does not know.
    Command { id: u32, text: String },
    /// Load every extension again (`ext reload`, the web page).
    Reload,
    /// The map was changed on the web page.
    MapChanged,
}

/// How often `tick` handlers run and zones are looked at.
const TICK: Duration = Duration::from_millis(100);
/// The longest an extension's call may take.
const BUDGET: Duration = Duration::from_secs(2);

struct Handler {
    ext: Rc<str>,
    f: Function,
}

struct Command {
    ext: Rc<str>,
    help: String,
    f: Function,
}

struct Timer {
    id: u32,
    ext: Rc<str>,
    at: Instant,
    every: Option<Duration>,
    f: Function,
}

#[derive(Default)]
struct Store {
    values: serde_json::Map<String, serde_json::Value>,
    dirty: bool,
}

/// What the extensions registered.
#[derive(Default)]
struct Registry {
    handlers: HashMap<String, Vec<Handler>>,
    commands: BTreeMap<String, Command>,
    timers: Vec<Timer>,
    next_timer: u32,
    stores: BTreeMap<String, Store>,
    /// HUD lines the extensions set, by player (`None`: everyone): taken away at a reload.
    huds: HashSet<(Option<u32>, String)>,
}

const EVENTS: [&str; 7] = ["start", "join", "leave", "chat", "tick", "enter", "exit"];

/// Written to `extensions` at the first start.
const EXAMPLES: [(&str, &str); 4] = [
    ("bienvenue.lua", include_str!("../extensions-exemples/bienvenue.lua")),
    ("roleplay.lua", include_str!("../extensions-exemples/roleplay.lua")),
    ("course.lua", include_str!("../extensions-exemples/course.lua")),
    ("zones.lua", include_str!("../extensions-exemples/zones.lua")),
];

pub struct Engine {
    server: Arc<Server>,
    lua: Lua,
    reg: Rc<RefCell<Registry>>,
    deadline: Rc<Cell<Instant>>,
    loaded: Vec<String>,
    /// The map's zones each player is in.
    inside: HashMap<u32, HashSet<u32>>,
}

fn data_dir(server: &Server) -> PathBuf {
    server.folder.join("donnees")
}

/// The extensions in `dir`: `nom.lua` files and `nom/main.lua` folders, by name.
fn found(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for e in entries.flatten() {
        let path = e.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else { continue };
        if stem.starts_with('_') || stem.starts_with('.') {
            continue; // `_désactivée.lua`: kept aside
        }
        if path.is_dir() {
            let main = path.join("main.lua");
            if main.is_file() {
                out.push((stem, main));
            }
        } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lua")) {
            out.push((stem, path));
        }
    }
    out.sort();
    out
}

fn pose_table(lua: &Lua, p: &Pose) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("x", p.x)?;
    t.set("y", p.y)?;
    t.set("z", p.z)?;
    t.set("heading", p.heading)?;
    t.set("vehicle", p.vehicle)?;
    Ok(t)
}

fn json_to_lua(lua: &Lua, v: &serde_json::Value) -> mlua::Result<Value> {
    lua.to_value_with(v, mlua::serde::SerializeOptions::new().serialize_none_to_null(false).serialize_unit_to_null(false))
}

impl Engine {
    pub fn start(server: Arc<Server>) -> Engine {
        let mut e = Engine::empty(server);
        e.load_all();
        e
    }

    fn empty(server: Arc<Server>) -> Engine {
        // No `io`, `os`, `debug` nor `package`: what they need is given below.
        let lua = Lua::new_with(StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8 | StdLib::COROUTINE, LuaOptions::default())
            .expect("the Lua state");
        let deadline = Rc::new(Cell::new(Instant::now() + BUDGET));
        let d = deadline.clone();
        lua.set_hook(mlua::HookTriggers::new().every_nth_instruction(20_000), move |_, _| {
            if Instant::now() > d.get() {
                Err(mlua::Error::runtime("trop long (plus de 2 s) : arrêté"))
            } else {
                Ok(mlua::VmState::Continue)
            }
        })
        .expect("the Lua hook");
        Engine { server, lua, reg: Rc::default(), deadline, loaded: Vec::new(), inside: HashMap::new() }
    }

    /// Calls `f` with `args` within the budget; an error is said with the extension's name.
    fn call<R: mlua::FromLuaMulti>(&self, ext: &str, what: &str, f: &Function, args: impl IntoLuaMulti) -> Option<R> {
        self.deadline.set(Instant::now() + BUDGET);
        match f.call::<R>(args) {
            Ok(r) => Some(r),
            Err(e) => {
                say(&format!("[{ext}] erreur ({what}) : {}", first_line(&e.to_string())));
                None
            }
        }
    }

    fn handlers(&self, event: &str) -> Vec<(Rc<str>, Function)> {
        self.reg.borrow().handlers.get(event).map(|v| v.iter().map(|h| (h.ext.clone(), h.f.clone())).collect()).unwrap_or_default()
    }

    /// Runs every handler of `event`; false if one returned `false`.
    fn emit(&self, event: &str, args: impl IntoLuaMulti + Clone) -> bool {
        let mut pass = true;
        for (ext, f) in self.handlers(event) {
            if let Some(Value::Boolean(false)) = self.call::<Value>(&ext, event, &f, args.clone()) {
                pass = false;
            }
        }
        pass
    }

    fn load_all(&mut self) {
        let dir = self.server.folder.join("extensions");
        if !dir.is_dir() {
            // The first start: the examples, which are the server owner's to change or delete.
            let _ = std::fs::create_dir_all(&dir);
            for (name, code) in EXAMPLES {
                let _ = std::fs::write(dir.join(name), code);
            }
            say(&format!("extensions d'exemple écrites dans {}", dir.display()));
        }
        if let Err(e) = self.globals() {
            say(&format!("extensions : impossible de préparer Lua ({e})"));
            return;
        }
        for (name, path) in found(&dir) {
            match self.load(&name, &path) {
                Ok(()) => {
                    say(&format!("extension chargée : {name}"));
                    self.loaded.push(name);
                }
                Err(e) => say(&format!("extension {name} non chargée : {}", first_line(&e))),
            }
        }
        if self.loaded.is_empty() {
            say(&format!("aucune extension (dossier {})", dir.display()));
        }
        self.emit("start", ());
    }

    /// Everything the extensions registered goes, its HUD lines and marks are taken away from the
    /// players, the stores are written, and they are all loaded again from their files.
    fn reload(&mut self) {
        self.save_stores();
        let huds: Vec<(Option<u32>, String)> = self.reg.borrow_mut().huds.drain().collect();
        for (to, key) in huds {
            self.server.send_to(to, &ToClient::Hud { key, text: String::new() });
        }
        self.server.clear_marks_of_extensions();
        let server = self.server.clone();
        *self = Engine::empty(server);
        self.load_all();
        // Those already here are greeted again, as if they had just come.
        for (id, _, _) in self.server.players() {
            self.emit("join", id);
        }
    }

    fn load(&self, name: &str, path: &Path) -> Result<(), String> {
        let ext: Rc<str> = Rc::from(name);
        let env = self.ext_env(&ext, path.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
        let code = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        self.deadline.set(Instant::now() + BUDGET);
        self.lua
            .load(code.trim_start_matches('\u{feff}'))
            .set_name(format!("@{name}"))
            .set_environment(env)
            .exec()
            .map_err(|e| e.to_string())
    }

    /// The globals every extension sees: `player`, `server`, `map` (and Lua's own `table`, `string`…).
    fn globals(&self) -> mlua::Result<()> {
        let lua = &self.lua;
        let g = lua.globals();
        let s = self.server.clone();

        let player = lua.create_table()?;
        let sv = s.clone();
        player.set(
            "list",
            lua.create_function(move |_, ()| Ok(sv.players().into_iter().map(|(id, _, _)| id).collect::<Vec<u32>>()))?,
        )?;
        let sv = s.clone();
        player.set("name", lua.create_function(move |_, id: u32| Ok(sv.player(id).map(|(name, _)| name)))?)?;
        let sv = s.clone();
        player.set(
            "key",
            lua.create_function(move |_, id: u32| Ok(sv.player(id).map(|(name, _)| name.to_lowercase())))?,
        )?;
        let sv = s.clone();
        player.set(
            "pos",
            lua.create_function(move |lua, id: u32| match sv.player(id).and_then(|(_, p)| p) {
                Some(p) => Ok(Value::Table(pose_table(lua, &p)?)),
                None => Ok(Value::Nil),
            })?,
        )?;
        let sv = s.clone();
        player.set(
            "find",
            lua.create_function(move |_, who: Value| {
                let text = match who {
                    Value::Integer(i) => i.to_string(),
                    Value::Number(n) => (n as i64).to_string(),
                    Value::String(s) => s.to_str()?.to_string(),
                    _ => return Ok(None),
                };
                Ok(sv.find(&text))
            })?,
        )?;
        let sv = s.clone();
        player.set(
            "near",
            lua.create_function(move |_, (id, radius): (u32, f32)| {
                let all = sv.players();
                let Some(here) = all.iter().find(|p| p.0 == id).and_then(|p| p.2) else { return Ok(Vec::new()) };
                Ok(all.iter().filter(|p| p.0 != id && p.2.is_some_and(|q| q.distance(&here) <= radius)).map(|p| p.0).collect::<Vec<u32>>())
            })?,
        )?;
        let sv = s.clone();
        player.set(
            "distance",
            lua.create_function(move |_, (a, b): (u32, u32)| {
                let pa = sv.player(a).and_then(|p| p.1);
                let pb = sv.player(b).and_then(|p| p.1);
                Ok(match (pa, pb) {
                    (Some(pa), Some(pb)) => Some(pa.distance(&pb)),
                    _ => None,
                })
            })?,
        )?;
        let sv = s.clone();
        player.set(
            "tell",
            lua.create_function(move |_, (id, text): (u32, String)| {
                sv.send_to(Some(id), &ToClient::Chat { id: 0, name: "serveur".into(), text });
                Ok(())
            })?,
        )?;
        let sv = s.clone();
        let reg = self.reg.clone();
        player.set(
            "notify",
            lua.create_function(move |_, (id, text, seconds): (u32, String, Option<u32>)| {
                sv.send_to(Some(id), &ToClient::Notify { seconds: seconds.unwrap_or(5), text });
                Ok(())
            })?,
        )?;
        let sv = s.clone();
        let r = reg.clone();
        player.set(
            "hud",
            lua.create_function(move |_, (id, key, text): (u32, String, Option<String>)| {
                let text = text.unwrap_or_default();
                let key = victory_net::clean_name(&key).ok_or_else(|| mlua::Error::runtime("clé de HUD vide"))?;
                if text.is_empty() {
                    r.borrow_mut().huds.remove(&(Some(id), key.clone()));
                } else {
                    r.borrow_mut().huds.insert((Some(id), key.clone()));
                }
                sv.send_to(Some(id), &ToClient::Hud { key, text });
                Ok(())
            })?,
        )?;
        let sv = s.clone();
        player.set(
            "kick",
            lua.create_function(move |_, (id, reason): (u32, Option<String>)| {
                sv.kick(id, reason.as_deref().unwrap_or("expulsé"));
                Ok(())
            })?,
        )?;
        let sv = s.clone();
        player.set(
            "teleport",
            lua.create_function(move |_, (id, x, y, z, heading): (u32, f32, f32, f32, Option<f32>)| {
                let pose = Pose { x, y, z, heading: heading.unwrap_or(0.0), vehicle: false };
                if ![x, y, z].iter().all(|c| c.is_finite() && c.abs() <= victory_net::MAX_COORD) {
                    return Err(mlua::Error::runtime("position hors du monde"));
                }
                sv.send_to(Some(id), &ToClient::Teleport(pose));
                Ok(())
            })?,
        )?;
        let sv = s.clone();
        player.set(
            "chat",
            // A message signed by `from` to some players only (a nearby chat, a team's), under another
            // name if one is given (a roleplay character's).
            lua.create_function(move |_, (from, text, to, shown): (u32, String, Vec<u32>, Option<String>)| {
                let name = shown.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| sv.player(from).map_or_else(|| "serveur".to_owned(), |p| p.0));
                for id in to {
                    sv.send_to(Some(id), &ToClient::Chat { id: from, name: name.clone(), text: text.clone() });
                }
                Ok(())
            })?,
        )?;
        g.set("player", player)?;

        let server = lua.create_table()?;
        let sv = s.clone();
        server.set(
            "say",
            lua.create_function(move |_, text: String| {
                say(&format!("<serveur> {text}"));
                sv.send_to(None, &ToClient::Chat { id: 0, name: "serveur".into(), text });
                Ok(())
            })?,
        )?;
        let sv = s.clone();
        server.set(
            "notify",
            lua.create_function(move |_, (text, seconds): (String, Option<u32>)| {
                sv.send_to(None, &ToClient::Notify { seconds: seconds.unwrap_or(5), text });
                Ok(())
            })?,
        )?;
        let sv = s.clone();
        let r = reg.clone();
        server.set(
            "hud",
            lua.create_function(move |_, (key, text): (String, Option<String>)| {
                let text = text.unwrap_or_default();
                let key = victory_net::clean_name(&key).ok_or_else(|| mlua::Error::runtime("clé de HUD vide"))?;
                if text.is_empty() {
                    r.borrow_mut().huds.remove(&(None, key.clone()));
                } else {
                    r.borrow_mut().huds.insert((None, key.clone()));
                }
                sv.send_to(None, &ToClient::Hud { key, text });
                Ok(())
            })?,
        )?;
        let sv = s.clone();
        server.set(
            "time",
            lua.create_function(move |_, (hour, minute, to): (u32, Option<u32>, Option<u32>)| {
                if hour > 23 || minute.unwrap_or(0) > 59 {
                    return Err(mlua::Error::runtime("heure hors de 0:00 à 23:59"));
                }
                sv.set_clock(to, hour, minute.unwrap_or(0));
                Ok(())
            })?,
        )?;
        let sv = s.clone();
        server.set(
            "weather",
            lua.create_function(move |_, (name, to): (String, Option<u32>)| {
                let name = victory_net::clean_name(&name).ok_or_else(|| mlua::Error::runtime("météo sans nom"))?;
                sv.set_weather(to, &name);
                Ok(())
            })?,
        )?;
        server.set("name", s.config.motd.clone())?;
        server.set("max_players", s.config.max_players)?;
        server.set("now", lua.create_function(|_, ()| Ok(unix_seconds()))?)?;
        server.set("clock", lua.create_function(|_, ()| Ok(crate::clock()))?)?;
        g.set("server", server)?;

        let map = lua.create_table()?;
        let sv = s.clone();
        map.set(
            "points",
            lua.create_function(move |lua, category: Option<String>| {
                let m = sv.map();
                let out = lua.create_table()?;
                for p in m.points.iter().filter(|p| category.as_deref().is_none_or(|c| p.category.eq_ignore_ascii_case(c))) {
                    let t = lua.create_table()?;
                    t.set("id", p.id)?;
                    t.set("name", p.name.clone())?;
                    t.set("category", p.category.clone())?;
                    t.set("x", p.x)?;
                    t.set("y", p.y)?;
                    t.set("z", p.z)?;
                    t.set("color", p.color.clone())?;
                    t.set("visible", p.visible)?;
                    out.push(t)?;
                }
                Ok(out)
            })?,
        )?;
        let sv = s.clone();
        map.set(
            "zones",
            lua.create_function(move |lua, category: Option<String>| {
                let m = sv.map();
                let out = lua.create_table()?;
                for z in m.zones.iter().filter(|z| category.as_deref().is_none_or(|c| z.category.eq_ignore_ascii_case(c))) {
                    out.push(zone_table(lua, z)?)?;
                }
                Ok(out)
            })?,
        )?;
        let sv = s.clone();
        map.set(
            "inside",
            lua.create_function(move |lua, id: u32| {
                let out = lua.create_table()?;
                if let Some(p) = sv.player(id).and_then(|p| p.1) {
                    for z in sv.map().zones.iter().filter(|z| z.contains(p.x, p.y)) {
                        out.push(zone_table(lua, z)?)?;
                    }
                }
                Ok(out)
            })?,
        )?;
        g.set("map", map)?;
        Ok(())
    }

    /// An extension's own globals: `on`, `command`, `timer`, `store`, `mark`, `unmark`, `log`,
    /// `include`, the rest read from the shared globals.
    fn ext_env(&self, ext: &Rc<str>, dir: &Path) -> mlua::Result<Table> {
        let lua = &self.lua;
        let env = lua.create_table()?;
        let meta = lua.create_table()?;
        meta.set("__index", lua.globals())?;
        env.set_metatable(Some(meta))?;
        env.set("_NAME", ext.as_ref())?;

        let (r, e) = (self.reg.clone(), ext.clone());
        env.set(
            "on",
            lua.create_function(move |_, (event, f): (String, Function)| {
                if !EVENTS.contains(&event.as_str()) {
                    return Err(mlua::Error::runtime(format!("événement inconnu « {event} » ({})", EVENTS.join(", "))));
                }
                r.borrow_mut().handlers.entry(event).or_default().push(Handler { ext: e.clone(), f });
                Ok(())
            })?,
        )?;
        let (r, e) = (self.reg.clone(), ext.clone());
        env.set(
            "command",
            lua.create_function(move |_, (name, help, f): (String, String, Function)| {
                let name = name.trim().trim_start_matches('/').to_lowercase();
                if name.is_empty() || name.contains(char::is_whitespace) {
                    return Err(mlua::Error::runtime("nom de commande vide ou avec des espaces"));
                }
                let mut reg = r.borrow_mut();
                if let Some(other) = reg.commands.get(&name)
                    && *other.ext != *e
                {
                    say(&format!("[{e}] la commande /{name} de {} est remplacée", other.ext));
                }
                reg.commands.insert(name, Command { ext: e.clone(), help, f });
                Ok(())
            })?,
        )?;

        let timer = lua.create_table()?;
        for every in [false, true] {
            let (r, e) = (self.reg.clone(), ext.clone());
            timer.set(
                if every { "every" } else { "after" },
                lua.create_function(move |_, (seconds, f): (f64, Function)| {
                    if !seconds.is_finite() || seconds < 0.0 || (every && seconds < 0.05) {
                        return Err(mlua::Error::runtime("durée impossible"));
                    }
                    let d = Duration::from_secs_f64(seconds.min(86_400.0 * 30.0));
                    let mut reg = r.borrow_mut();
                    reg.next_timer += 1;
                    let id = reg.next_timer;
                    reg.timers.push(Timer { id, ext: e.clone(), at: Instant::now() + d, every: every.then_some(d), f });
                    Ok(id)
                })?,
            )?;
        }
        let r = self.reg.clone();
        timer.set(
            "cancel",
            lua.create_function(move |_, id: u32| {
                r.borrow_mut().timers.retain(|t| t.id != id);
                Ok(())
            })?,
        )?;
        env.set("timer", timer)?;

        // The store: values kept between two starts of the server (numbers, text, true/false, tables).
        let store = lua.create_table()?;
        {
            let path = data_dir(&self.server).join(format!("{ext}.json"));
            let values = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&t).ok())
                .unwrap_or_default();
            self.reg.borrow_mut().stores.insert(ext.to_string(), Store { values, dirty: false });
        }
        let (r, e) = (self.reg.clone(), ext.clone());
        store.set(
            "get",
            lua.create_function(move |lua, (key, default): (String, Value)| {
                let v = r.borrow().stores.get(e.as_ref()).and_then(|s| s.values.get(&key).cloned());
                match v {
                    Some(v) => json_to_lua(lua, &v),
                    None => Ok(default),
                }
            })?,
        )?;
        let (r, e) = (self.reg.clone(), ext.clone());
        store.set(
            "set",
            lua.create_function(move |lua, (key, value): (String, Value)| {
                let v: serde_json::Value = if value.is_nil() { serde_json::Value::Null } else { lua.from_value(value)? };
                let mut reg = r.borrow_mut();
                let s = reg.stores.entry(e.to_string()).or_default();
                if v.is_null() {
                    s.values.remove(&key);
                } else {
                    s.values.insert(key, v);
                }
                s.dirty = true;
                Ok(())
            })?,
        )?;
        let (r, e) = (self.reg.clone(), ext.clone());
        store.set(
            "keys",
            lua.create_function(move |_, prefix: Option<String>| {
                let reg = r.borrow();
                let p = prefix.unwrap_or_default();
                Ok(reg.stores.get(e.as_ref()).map(|s| s.values.keys().filter(|k| k.starts_with(&p)).cloned().collect::<Vec<_>>()).unwrap_or_default())
            })?,
        )?;
        env.set("store", store)?;

        let (sv, e) = (self.server.clone(), ext.clone());
        env.set(
            "mark",
            lua.create_function(move |_, t: Table| {
                let x: f32 = t.get("x")?;
                let y: f32 = t.get("y")?;
                let z: f32 = t.get::<Option<f32>>("z")?.unwrap_or(0.0);
                let radius: f32 = t.get::<Option<f32>>("radius")?.unwrap_or(0.0).max(0.0);
                if ![x, y, z, radius].iter().all(|c| c.is_finite() && c.abs() <= victory_net::MAX_COORD) {
                    return Err(mlua::Error::runtime("repère hors du monde"));
                }
                let color = crate::map::color(&t.get::<Option<String>>("color")?.unwrap_or_else(|| "#ffcc00".into()));
                let label: String = t.get::<Option<String>>("label")?.unwrap_or_default();
                let to: Option<u32> = t.get("to")?;
                Ok(sv.add_mark(&e, to, Mark { id: 0, x, y, z, radius, color, label }))
            })?,
        )?;
        let sv = self.server.clone();
        env.set(
            "unmark",
            lua.create_function(move |_, id: u32| {
                sv.remove_mark(id);
                Ok(())
            })?,
        )?;
        let e = ext.clone();
        env.set(
            "log",
            lua.create_function(move |_, args: Variadic<Value>| {
                let text: Vec<String> = args.iter().map(|v| v.to_string().unwrap_or_else(|_| format!("{v:?}"))).collect();
                say(&format!("[{e}] {}", text.join(" ")));
                Ok(())
            })?,
        )?;
        // Another file of the same extension's folder, run with its globals.
        let (dir, env_for) = (dir.to_path_buf(), env.clone());
        let e = ext.clone();
        env.set(
            "include",
            lua.create_function(move |lua, file: String| {
                let plain = file.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')) && !file.contains("..");
                if !plain {
                    return Err(mlua::Error::runtime("nom de fichier refusé"));
                }
                let code = std::fs::read_to_string(dir.join(&file)).map_err(|err| mlua::Error::runtime(format!("{file} : {err}")))?;
                lua.load(code.trim_start_matches('\u{feff}')).set_name(format!("@{e}/{file}")).set_environment(env_for.clone()).exec()
            })?,
        )?;
        Ok(env)
    }

    /// Writes the stores that changed.
    fn save_stores(&self) {
        let dir = data_dir(&self.server);
        let mut reg = self.reg.borrow_mut();
        for (ext, s) in reg.stores.iter_mut().filter(|(_, s)| s.dirty) {
            let _ = std::fs::create_dir_all(&dir);
            let path = dir.join(format!("{ext}.json"));
            let tmp = path.with_extension("json.tmp");
            let text = serde_json::to_string_pretty(&s.values).unwrap_or_default();
            match std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path)) {
                Ok(()) => s.dirty = false,
                Err(e) => say(&format!("[{ext}] données non enregistrées : {e}")),
            }
        }
    }

    pub fn event(&mut self, ev: Event) {
        match ev {
            Event::Join(id) => {
                self.emit("join", id);
            }
            Event::Leave { id, name, reason } => {
                self.inside.remove(&id);
                self.reg.borrow_mut().huds.retain(|(to, _)| *to != Some(id));
                self.emit("leave", (id, name, reason));
            }
            Event::Chat { id, text } => {
                if self.emit("chat", (id, text.clone())) {
                    self.server.chat_from(id, &text);
                }
            }
            Event::Command { id, text } => self.command(id, &text),
            Event::Reload => {
                say("extensions : rechargement");
                self.reload();
            }
            Event::MapChanged => {
                self.emit("start", "map");
            }
        }
    }

    fn command(&self, id: u32, text: &str) {
        let (name, args) = text.split_once(char::is_whitespace).map_or((text, ""), |(n, a)| (n, a.trim()));
        let name = name.trim_start_matches('/').to_lowercase();
        if matches!(name.as_str(), "help" | "aide" | "?") {
            let reg = self.reg.borrow();
            if reg.commands.is_empty() {
                return;
            }
            let mut lines = vec!["Commandes du serveur :".to_owned()];
            lines.extend(reg.commands.iter().map(|(n, c)| format!("  /{n}   {}", c.help)));
            drop(reg);
            for l in lines {
                self.server.send_to(Some(id), &ToClient::Info(l));
            }
            return;
        }
        let found = self.reg.borrow().commands.get(&name).map(|c| (c.ext.clone(), c.f.clone()));
        match found {
            Some((ext, f)) => {
                let words: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
                if let Some(who) = self.server.player(id) {
                    say(&format!("{} : /{name} {args}", who.0));
                }
                self.call::<()>(&ext, &format!("/{name}"), &f, (id, args.to_owned(), words));
            }
            None => self.server.send_to(Some(id), &ToClient::Info(format!("Commande inconnue : /{name} (tape /help)"))),
        }
    }

    /// Every [`TICK`]: the `tick` handlers, then who entered or left a zone of the map.
    fn tick(&mut self, dt: f32) {
        self.emit("tick", dt);
        let zones = self.server.map().zones;
        if zones.is_empty() && self.inside.is_empty() {
            return;
        }
        for (id, _, pose) in self.server.players() {
            let now: HashSet<u32> = match pose {
                Some(p) => zones.iter().filter(|z| z.contains(p.x, p.y)).map(|z| z.id).collect(),
                None => continue,
            };
            let before = self.inside.remove(&id).unwrap_or_default();
            for z in zones.iter().filter(|z| now.contains(&z.id) && !before.contains(&z.id)) {
                if let Ok(t) = zone_table(&self.lua, z) {
                    self.emit("enter", (id, t));
                }
            }
            for z in zones.iter().filter(|z| before.contains(&z.id) && !now.contains(&z.id)) {
                if let Ok(t) = zone_table(&self.lua, z) {
                    self.emit("exit", (id, t));
                }
            }
            self.inside.insert(id, now);
        }
    }

    /// The timers that are due.
    fn timers(&self) {
        let now = Instant::now();
        let due: Vec<(Rc<str>, Function)> = {
            let mut reg = self.reg.borrow_mut();
            let mut out = Vec::new();
            reg.timers.retain_mut(|t| {
                if t.at > now {
                    return true;
                }
                out.push((t.ext.clone(), t.f.clone()));
                match t.every {
                    Some(d) => {
                        t.at = (t.at + d).max(now);
                        true
                    }
                    None => false,
                }
            });
            out
        };
        for (ext, f) in due {
            self.call::<()>(&ext, "timer", &f, ());
        }
    }

    fn next_timer(&self) -> Option<Instant> {
        self.reg.borrow().timers.iter().map(|t| t.at).min()
    }

    pub fn names(&self) -> Vec<String> {
        self.loaded.clone()
    }
}

fn zone_table(lua: &Lua, z: &crate::map::Zone) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("id", z.id)?;
    t.set("name", z.name.clone())?;
    t.set("category", z.category.clone())?;
    let (x, y, r) = z.circle();
    t.set("x", x)?;
    t.set("y", y)?;
    t.set("radius", r)?;
    t.set("color", z.color.clone())?;
    Ok(t)
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").chars().take(300).collect()
}

fn unix_seconds() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// The extensions' thread: what happens, the ticks and the timers, until the channel closes.
pub fn run(server: Arc<Server>, rx: Receiver<Event>) {
    let mut engine = Engine::start(server.clone());
    server.set_extensions(engine.names());
    let mut next_tick = Instant::now() + TICK;
    let mut last_tick = Instant::now();
    let mut saved = Instant::now();
    loop {
        let until = engine.next_timer().map_or(next_tick, |t| t.min(next_tick));
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(ev) => {
                let reload = matches!(ev, Event::Reload);
                engine.event(ev);
                if reload {
                    server.set_extensions(engine.names());
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                engine.save_stores();
                return;
            }
        }
        let now = Instant::now();
        if now >= next_tick {
            engine.tick(now.duration_since(last_tick).as_secs_f32());
            last_tick = now;
            next_tick = (next_tick + TICK).max(now);
        }
        engine.timers();
        if saved.elapsed() > Duration::from_secs(2) {
            engine.save_stores();
            saved = Instant::now();
        }
    }
}
