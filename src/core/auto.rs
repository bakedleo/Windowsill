//! Things that happen by themselves when the user locks the PC, walks away, starts a movie or signs in.
//! They only switch devices that are shared with this PC, and never anything that opens a door.

use crate::core::protocol::{Action, Device};
use serde::{Deserialize, Serialize};

/// A game that changes the screen is not over yet.
const REALLY_MS: u64 = 3000;
/// How long it is still worth doing once Home Assistant is back.
pub const LATE_MS: u64 = 2 * 60_000;
pub const MINUTES: [u32; 6] = [5, 10, 15, 20, 30, 60];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Lock,
    Away,
    Full,
    /// Has no end.
    Start,
}

pub const ALL: [When; 4] = [When::Lock, When::Away, When::Full, When::Start];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Auto {
    pub on: bool,
    pub devices: Vec<String>,
    /// Afterwards, what was turned off comes on again.
    pub back: bool,
    /// For `Away`.
    pub minutes: u32,
}

impl Default for Auto {
    fn default() -> Self {
        Auto { on: false, devices: vec![], back: true, minutes: 10 }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Autos {
    pub lock: Auto,
    pub away: Auto,
    pub full: Auto,
    pub start: Auto,
}

impl Autos {
    pub fn get(&self, w: When) -> &Auto {
        match w {
            When::Lock => &self.lock,
            When::Away => &self.away,
            When::Full => &self.full,
            When::Start => &self.start,
        }
    }

    pub fn get_mut(&mut self, w: When) -> &mut Auto {
        match w {
            When::Lock => &mut self.lock,
            When::Away => &mut self.away,
            When::Full => &mut self.full,
            When::Start => &mut self.start,
        }
    }

    /// Whether this PC has to be watched for them.
    pub fn any(&self) -> bool {
        ALL.iter().any(|w| self.get(*w).on)
    }
}

/// What to tell a device. None: it is nothing to switch.
pub fn turn(d: &Device, on: bool) -> Option<Action> {
    let can = |what: &str| d.can.iter().any(|c| c == what);
    match d.kind.as_str() {
        "light" | "switch" | "input_boolean" | "fan" | "humidifier" => Some(if on { Action::On } else { Action::Off }),
        "media_player" if can("play") && can("pause") => Some(Action::Press(if on { "play" } else { "pause" })),
        "media_player" if can("turn_on") && can("turn_off") => Some(if on { Action::On } else { Action::Off }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Seen {
    pub locked: Option<bool>,
    /// Minutes.
    pub idle: Option<u64>,
    pub full: Option<bool>,
}

/// Follows what the user does. Says once when something begins, and once when it ends.
#[derive(Debug, Default)]
pub struct Follow {
    /// None: not looked yet. What is already so then does not count as beginning.
    now: [Option<bool>; 3],
    full_changes: Option<u64>,
}

impl Follow {
    pub fn look(&mut self, s: Seen, minutes: u32, ms: u64) -> Vec<(When, bool)> {
        let mut out = vec![];
        let locked = s.locked == Some(true);
        let mut set = |i: usize, w: When, v: bool, now: &mut [Option<bool>; 3]| {
            if now[i].replace(v).is_some_and(|was| was != v) {
                out.push((w, v));
            }
        };
        if let Some(l) = s.locked {
            set(0, When::Lock, l, &mut self.now);
        }
        // (somebody who watches a movie is not away, and a touch of the mouse on a locked PC is not being back)
        if let Some(idle) = s.idle {
            let long = idle >= u64::from(minutes.max(1));
            let away = self.now[1] == Some(true);
            if !(long && !away && s.full == Some(true) || !long && away && locked) {
                set(1, When::Away, long, &mut self.now);
            }
        }
        // (a locked PC has nothing on the screen, but the movie is not over)
        match s.full.filter(|_| !locked) {
            Some(f) if self.now[2].is_some_and(|was| was != f) => {
                if ms >= *self.full_changes.get_or_insert(ms) + REALLY_MS {
                    self.full_changes = None;
                    set(2, When::Full, f, &mut self.now);
                }
            }
            Some(f) => {
                self.full_changes = None;
                self.now[2] = Some(f);
            }
            None => self.full_changes = None,
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(locked: bool, idle: u64, full: bool) -> Seen {
        Seen { locked: Some(locked), idle: Some(idle), full: Some(full) }
    }

    #[test]
    fn locking_and_coming_back() {
        let mut f = Follow::default();
        assert_eq!(f.look(seen(false, 0, false), 10, 0), []);
        assert_eq!(f.look(seen(true, 0, false), 10, 1), [(When::Lock, true)]);
        assert_eq!(f.look(seen(true, 10, false), 10, 2), [(When::Away, true)]);
        // the mouse moves on the lock screen
        assert_eq!(f.look(seen(true, 0, false), 10, 3), []);
        assert_eq!(f.look(seen(false, 0, false), 10, 4), [(When::Lock, false), (When::Away, false)]);
        // started on a locked PC
        assert_eq!(Follow::default().look(seen(true, 50, false), 10, 0), []);
        assert_eq!(f.look(Seen::default(), 10, 5), []);
    }

    #[test]
    fn a_movie() {
        let mut f = Follow::default();
        f.look(seen(false, 0, false), 10, 0);
        assert_eq!(f.look(seen(false, 0, true), 10, 1000), []);
        assert_eq!(f.look(seen(false, 0, true), 10, 4000), [(When::Full, true)]);
        // nobody touches anything for an hour
        assert_eq!(f.look(seen(false, 60, true), 10, 5000), []);
        // a moment without, and locked in between
        assert_eq!(f.look(seen(false, 0, false), 10, 6000), []);
        assert_eq!(f.look(seen(false, 0, true), 10, 7000), []);
        assert_eq!(f.look(seen(true, 0, false), 10, 20_000), [(When::Lock, true)]);
        assert_eq!(f.look(seen(true, 0, false), 10, 30_000), []);
        assert_eq!(f.look(seen(false, 0, false), 10, 31_000), [(When::Lock, false)]);
        assert_eq!(f.look(seen(false, 0, false), 10, 34_000), [(When::Full, false)]);
    }

    #[test]
    fn only_what_can_be_switched() {
        let d = |kind: &str, can: &[&str]| Device { kind: kind.into(), can: can.iter().map(|c| c.to_string()).collect(), ..Default::default() };
        assert!(matches!(turn(&d("light", &[]), false), Some(Action::Off)));
        assert!(matches!(turn(&d("media_player", &["play", "pause", "turn_off"]), false), Some(Action::Press("pause"))));
        for kind in ["lock", "cover", "climate", "sensor", "vacuum", "media_player"] {
            assert!(turn(&d(kind, &["open"]), true).is_none(), "{kind}");
        }
    }
}
