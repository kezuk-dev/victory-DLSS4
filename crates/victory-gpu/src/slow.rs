//! A causal test (`VICTORY_SLOW`, off by default): one kind of thread is
//! made to spin a given time at one place each frame (or each landing,
//! each list), as if it had that much more work. The kind whose slowing
//! costs the frame that time, one for one, is the one the frame waits
//! for; one whose slowing costs nothing has room. Work taken off a thread
//! of the second kind never shows in the frame rate (what three changes
//! of 2026-12 found, each removing work with no measurable gain).
//!
//! `VICTORY_SLOW=submit:8000,title:8000,relay:700,list:40`, microseconds:
//! - `submit`: the submitting thread, at each present it passes on;
//! - `title`: the title's thread that presents, as it presents;
//! - `relay`: the thread that lands flights, at each landing;
//! - `list`: a thread that translates lists, at each list.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(crate) enum At {
    Submit = 0,
    Title = 1,
    Relay = 2,
    List = 3,
}

const NAMES: [&str; 4] = ["submit", "title", "relay", "list"];

fn parse(text: &str) -> [u64; 4] {
    let mut us = [0u64; 4];
    for part in text.split([',', ';']) {
        let Some((name, value)) = part.split_once(':') else { continue };
        let (name, value) = (name.trim(), value.trim());
        if let (Some(i), Ok(v)) = (NAMES.iter().position(|n| *n == name), value.parse::<u64>()) {
            us[i] = v.min(200_000);
        }
    }
    us
}

fn micros() -> &'static [u64; 4] {
    static US: OnceLock<[u64; 4]> = OnceLock::new();
    US.get_or_init(|| {
        let us = std::env::var("VICTORY_SLOW").map(|v| parse(&v)).unwrap_or_default();
        if us.iter().any(|&u| u > 0) {
            tracing::warn!(
                submit = us[0],
                title = us[1],
                relay = us[2],
                list = us[3],
                "a causal test: threads spin this many microseconds at their place (VICTORY_SLOW); not for play"
            );
        }
        us
    })
}

/// Spins the time asked for `at`, if any: busy, as work would be.
pub(crate) fn spin(at: At) {
    let us = micros()[at as usize];
    if us == 0 {
        return;
    }
    let until = Instant::now() + Duration::from_micros(us);
    while Instant::now() < until {
        std::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_names_each_kind_in_microseconds() {
        assert_eq!(parse("submit:8000,title:5;relay: 700 , list:40"), [8000, 5, 700, 40]);
        assert_eq!(parse("nothing:1,submit:x"), [0; 4]);
        assert_eq!(parse("title:999999999"), [0, 200_000, 0, 0]);
    }
}
