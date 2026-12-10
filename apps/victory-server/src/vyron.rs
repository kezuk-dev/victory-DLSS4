//! The link to a Vyron panel (`vyron-url` and `vyron-key` in `server.properties`).
//!
//! The key is made on the Vyron site (Panel, « Lier un serveur »). Every few seconds this server posts its
//! state to `<vyron-url>/api/agent/heartbeat` (players, extensions, the last lines of its console) with
//! `Authorization: Bearer <key>`; the answer carries the commands typed in the panel since the last call,
//! which run here as if typed in this console. The server is the one calling: nothing to open on its side,
//! it works behind a box or a firewall.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{Server, say};

/// Lines of the console sent with each heartbeat, at most.
const LOG_LINES: usize = 150;

/// What the panel answers.
#[derive(serde::Deserialize)]
struct Answer {
    #[serde(default)]
    server: Option<Named>,
    #[serde(default)]
    interval: Option<u64>,
    #[serde(default)]
    commands: Vec<Command>,
}

#[derive(serde::Deserialize)]
struct Named {
    name: String,
}

#[derive(serde::Deserialize)]
struct Command {
    line: String,
}

/// Where the link stands, to say it once when it changes rather than at every try.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Link {
    Unknown,
    Linked,
    BadKey,
    Down,
}

/// `https://vyron.exemple.fr/` → `https://vyron.exemple.fr/api/agent/heartbeat`.
pub(crate) fn endpoint(base: &str) -> String {
    format!("{}/api/agent/heartbeat", base.trim().trim_end_matches('/'))
}

/// Commands the panel may not run: stopping the server is done in its own console (as on its web page).
pub(crate) fn refused(line: &str) -> bool {
    matches!(line.trim().trim_start_matches('/').split_whitespace().next(), Some("stop" | "arreter" | "arrêter"))
}

fn payload(server: &Server, started: Instant) -> serde_json::Value {
    let players: Vec<serde_json::Value> = server
        .players()
        .into_iter()
        .map(|(id, name, pose)| match pose {
            Some(p) => serde_json::json!({ "id": id, "name": name, "x": p.x, "y": p.y, "z": p.z, "heading": p.heading, "vehicle": p.vehicle }),
            None => serde_json::json!({ "id": id, "name": name }),
        })
        .collect();
    let extensions = server.extensions.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let log = crate::recent();
    let log = log[log.len().saturating_sub(LOG_LINES)..].to_vec();
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "name": server.config.motd,
        "port": server.config.port,
        "max": server.config.max_players,
        "uptime": started.elapsed().as_secs_f64(),
        "players": players,
        "extensions": extensions,
        "log": log,
    })
}

/// The link's thread: runs as long as the server.
pub(crate) fn run(server: Arc<Server>) {
    let url = endpoint(&server.config.vyron_url);
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("victory-server/", env!("CARGO_PKG_VERSION")))
        .build();
    let auth = format!("Bearer {}", server.config.vyron_key.trim());
    let started = Instant::now();
    let mut link = Link::Unknown;
    let mut wait = 3u64;
    say(&format!("panel Vyron : liaison à {}", server.config.vyron_url.trim()));
    loop {
        let sent = agent.post(&url).set("Authorization", &auth).send_json(payload(&server, started));
        let now = match sent {
            Ok(resp) => match resp.into_json::<Answer>() {
                Ok(answer) => {
                    if link != Link::Linked {
                        let name = answer.server.as_ref().map_or("?", |s| s.name.as_str());
                        say(&format!("panel Vyron : lié (serveur « {name} » du panel)"));
                    }
                    wait = answer.interval.unwrap_or(3).clamp(1, 60);
                    for c in answer.commands {
                        let line: String = c.line.chars().take(500).collect();
                        if refused(&line) {
                            say(&format!("(panel Vyron) {line} : refusé, stop se tape dans cette console"));
                            continue;
                        }
                        say(&format!("(panel Vyron) {line}"));
                        server.command(&line);
                    }
                    Link::Linked
                }
                Err(e) => {
                    if link != Link::Down {
                        say(&format!("panel Vyron : réponse illisible ({e}) ; vyron-url est-il bien l'adresse du site ?"));
                    }
                    wait = 30;
                    Link::Down
                }
            },
            Err(ureq::Error::Status(401 | 403, _)) => {
                if link != Link::BadKey {
                    say("panel Vyron : clé refusée (vyron-key) : recopie la clé du panel, ou régénère-la (nouvel essai chaque minute)");
                }
                wait = 60;
                Link::BadKey
            }
            Err(e) => {
                if link != Link::Down {
                    say(&format!("panel Vyron injoignable ({e}) : nouvel essai bientôt"));
                }
                wait = if link == Link::Down { (wait * 2).clamp(5, 60) } else { 5 };
                Link::Down
            }
        };
        link = now;
        std::thread::sleep(Duration::from_secs(wait));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_joins_the_base() {
        assert_eq!(endpoint("http://127.0.0.1:8000"), "http://127.0.0.1:8000/api/agent/heartbeat");
        assert_eq!(endpoint(" https://vyron.exemple.fr/ "), "https://vyron.exemple.fr/api/agent/heartbeat");
    }

    #[test]
    fn stop_is_refused() {
        assert!(refused("stop"));
        assert!(refused("/stop maintenant"));
        assert!(refused("  arrêter"));
        assert!(!refused("say stop"));
        assert!(!refused("stopper"));
        assert!(!refused("list"));
    }

    #[test]
    fn answer_reads_with_or_without_commands() {
        let a: Answer = serde_json::from_str(r#"{"ok":true,"server":{"id":1,"name":"RP"},"interval":3,"commands":[{"id":4,"line":"say salut"}]}"#).unwrap();
        assert_eq!(a.commands.len(), 1);
        assert_eq!(a.commands[0].line, "say salut");
        assert_eq!(a.interval, Some(3));
        let b: Answer = serde_json::from_str(r#"{"ok":true}"#).unwrap();
        assert!(b.commands.is_empty() && b.server.is_none());
    }
}
