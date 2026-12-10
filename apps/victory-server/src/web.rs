//! The server's web page (`http://<server>:<http-port>/`): the map with the players on it, live; the
//! points and zones of `carte.json` placed, moved and named with the mouse; a background image of the
//! game's map laid on the world by two points or more; the server's console and its extensions.
//!
//! Without `admin-password` it answers this PC only (127.0.0.1). With one, it answers everywhere and
//! every call but the page itself must carry it (`X-Admin`).

use std::io::Read;
use std::sync::Arc;

use tiny_http::{Header, Method, Request, Response};

use crate::{Server, map, say};

/// The page, all of it in one file.
const PAGE: &str = include_str!("carte.html");
/// The largest background image taken.
const MOST_IMAGE: u64 = 64 << 20;
/// The largest map or command taken.
const MOST_BODY: u64 = 4 << 20;

pub fn start(server: Arc<Server>) {
    let open = !server.config.admin_password.is_empty();
    let host = if open {
        if server.config.ip.is_empty() { "0.0.0.0".to_owned() } else { server.config.ip.clone() }
    } else {
        "127.0.0.1".to_owned()
    };
    let addr = format!("{host}:{}", server.config.http_port);
    let http = match tiny_http::Server::http(&addr) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            say(&format!("page web : impossible d'écouter sur {addr} ({e}) ; change http-port"));
            return;
        }
    };
    if open {
        say(&format!("page web de la carte : http://<adresse du serveur>:{}/ (mot de passe : admin-password)", server.config.http_port));
    } else {
        say(&format!(
            "page web de la carte : http://127.0.0.1:{}/ (depuis ce PC seulement ; mets un admin-password pour l'ouvrir ailleurs)",
            server.config.http_port
        ));
    }
    for i in 0..4 {
        let (http, server) = (http.clone(), server.clone());
        std::thread::Builder::new()
            .name(format!("web {i}"))
            .spawn(move || {
                while let Ok(req) = http.recv() {
                    handle(&server, req);
                }
            })
            .ok();
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("a plain header")
}

fn json(value: &serde_json::Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(value.to_string().into_bytes())
        .with_header(header("Content-Type", "application/json; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"))
}

fn error(code: u16, text: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    json(&serde_json::json!({ "error": text })).with_status_code(code)
}

/// Whether the call carries the password (or none is asked).
fn allowed(server: &Server, req: &Request) -> bool {
    let want = &server.config.admin_password;
    if want.is_empty() {
        return true;
    }
    let given = req.headers().iter().find(|h| h.field.equiv("X-Admin")).map(|h| h.value.as_str().to_owned()).unwrap_or_default();
    // Compared over the whole length, whatever differs first.
    given.len() == want.len() && given.bytes().zip(want.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

fn body(req: &mut Request, most: u64) -> Result<Vec<u8>, String> {
    if req.body_length().is_some_and(|n| n as u64 > most) {
        return Err("trop gros".to_owned());
    }
    let mut data = Vec::new();
    req.as_reader().take(most + 1).read_to_end(&mut data).map_err(|e| e.to_string())?;
    if data.len() as u64 > most {
        return Err("trop gros".to_owned());
    }
    Ok(data)
}

fn state(server: &Server) -> serde_json::Value {
    let players: Vec<serde_json::Value> = server
        .players()
        .into_iter()
        .map(|(id, name, pose)| match pose {
            Some(p) => serde_json::json!({ "id": id, "name": name, "x": p.x, "y": p.y, "z": p.z, "heading": p.heading, "vehicle": p.vehicle }),
            None => serde_json::json!({ "id": id, "name": name }),
        })
        .collect();
    let extensions = server.extensions.lock().unwrap_or_else(|e| e.into_inner()).clone();
    serde_json::json!({
        "name": server.config.motd,
        "max": server.config.max_players,
        "port": server.config.port,
        "players": players,
        "map": server.map(),
        "extensions": extensions,
        "log": crate::recent(),
    })
}

fn image_type(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    [("png", "image/png"), ("jpg", "image/jpeg"), ("jpeg", "image/jpeg"), ("webp", "image/webp")]
        .into_iter()
        .find(|(ext, _)| lower.ends_with(&format!(".{ext}")))
        .map(|(_, t)| t)
}

fn handle(server: &Arc<Server>, mut req: Request) {
    let url = req.url().to_owned();
    let (path, query) = url.split_once('?').map_or((url.as_str(), ""), |(p, q)| (p, q));
    let method = req.method().clone();
    let answer = match (&method, path) {
        (Method::Get, "/") | (Method::Get, "/index.html") => Response::from_data(PAGE.as_bytes().to_vec())
            .with_header(header("Content-Type", "text/html; charset=utf-8"))
            .with_header(header("Cache-Control", "no-store")),
        _ if !allowed(server, &req) => error(401, "mot de passe (admin-password) manquant ou faux"),
        (Method::Get, "/api/state") => json(&state(server)),
        (Method::Get, p) if p.starts_with("/web/") => {
            let name = &p[5..];
            let plain = !name.is_empty() && !name.starts_with('.') && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'));
            match (plain, image_type(name)) {
                (true, Some(kind)) => match std::fs::read(server.folder.join("web").join(name)) {
                    Ok(data) => Response::from_data(data).with_header(header("Content-Type", kind)),
                    Err(_) => error(404, "image introuvable"),
                },
                _ => error(404, "introuvable"),
            }
        }
        (Method::Post, "/api/map") => match body(&mut req, MOST_BODY)
            .and_then(|b| serde_json::from_slice::<map::Map>(&b).map_err(|e| format!("carte illisible : {e}")))
            .and_then(|m| server.set_map(m))
        {
            Ok(()) => json(&serde_json::json!({ "ok": true, "map": server.map() })),
            Err(e) => error(400, &e),
        },
        (Method::Post, "/api/console") => match body(&mut req, MOST_BODY)
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).map_err(|e| e.to_string()))
        {
            Ok(v) => {
                let line = v.get("line").and_then(|l| l.as_str()).unwrap_or("").chars().take(500).collect::<String>();
                if matches!(line.trim().trim_start_matches('/').split_whitespace().next(), Some("stop" | "arreter" | "arrêter")) {
                    error(400, "stop se tape dans la console du serveur elle-même")
                } else {
                    say(&format!("(page web) {line}"));
                    server.command(&line);
                    json(&serde_json::json!({ "ok": true }))
                }
            }
            Err(e) => error(400, &e),
        },
        (Method::Post, "/api/reload") => {
            server.command("reload");
            json(&serde_json::json!({ "ok": server.events.get().is_some() }))
        }
        (Method::Post, "/api/image") => {
            let name = query.split('&').find_map(|kv| kv.strip_prefix("name=")).unwrap_or("carte.png");
            match image_type(name) {
                None => error(400, "image PNG, JPEG ou WebP seulement"),
                Some(_) => {
                    let ext = name.rsplit('.').next().unwrap_or("png").to_ascii_lowercase();
                    let file = format!("carte.{ext}");
                    let dir = server.folder.join("web");
                    match body(&mut req, MOST_IMAGE).and_then(|data| {
                        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                        std::fs::write(dir.join(&file), data).map_err(|e| e.to_string())?;
                        let mut m = server.map();
                        m.image = Some(file.clone());
                        server.set_map(m)
                    }) {
                        Ok(()) => {
                            say(&format!("page web : image de fond {file} enregistrée"));
                            json(&serde_json::json!({ "ok": true, "image": file }))
                        }
                        Err(e) => error(400, &e),
                    }
                }
            }
        }
        _ => error(404, "introuvable"),
    };
    let _ = req.respond(answer);
}
