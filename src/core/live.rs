//! Live cards: a number on its way to a target, and a door that stays open. This is what they say and when they
//! are worth a sound; src/app/live.rs shows them. Times are milliseconds of a clock that also runs in standby.

use crate::core::home::{number, value, with_unit, word};
use crate::core::protocol::{Action, Device};
use crate::core::watch::{settled, words};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

const MINUTE: u64 = 60_000;
/// One that is still open this much later is worth another sound.
const AGAIN: u64 = 60 * MINUTE;
/// How far back a start is looked for, and how much of it says how fast it goes.
const BACK: u64 = 30 * MINUTE;
const PACE: u64 = 10 * MINUTE;
/// A sensor that does not answer for so long is no longer in use.
const LOST: u64 = 10 * MINUTE;
/// "At once", or after so many minutes.
pub const AFTER: [u32; 6] = [0, 1, 5, 10, 20, 60];

/// What the user wants of a device.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Wish {
    /// Of a sensor with a number. None: not typed yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<f64>,
    /// Of anything else: minutes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<u32>,
}

/// Whether it can have one, and whether that has a target.
pub fn suits(d: &Device) -> Option<bool> {
    if d.kind == "sensor" {
        return (d.class.as_deref() != Some("timestamp") && (value(d).is_some() || d.unit.is_some())).then_some(true);
    }
    // (what detects something says nothing by how long it does)
    let brief = matches!(d.class.as_deref(), Some("motion" | "occupancy" | "moving" | "vibration" | "sound"));
    (words(d).is_some() && !(d.kind == "binary_sensor" && brief)).then_some(false)
}

/// What is on the card and in the popup.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Words {
    pub title: String,
    pub text: String,
    /// In the popup, on the right and below.
    pub short: String,
    pub below: String,
    /// How far it is, 0 to 1, with the number now and the target.
    pub bar: Option<(f32, String, String)>,
    /// Ends it: "Close it".
    pub end: Option<(&'static str, Action)>,
}

/// What a look at one leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// There is no card.
    None,
    /// There is one, and it may have changed.
    Goes,
    /// It is new, or worth a sound again.
    Rings,
    /// It is over. `true`: that is worth a last word, if the card is still on the screen.
    Over(bool),
}

#[derive(Debug, Clone, PartialEq, Default)]
enum Phase {
    #[default]
    Idle,
    Going {
        from: f64,
        /// The nearest to the target so far.
        best: f64,
    },
    /// At the target. `gone`: and somebody has seen it.
    There { from: f64, gone: bool },
}

/// One device.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Track {
    phase: Phase,
    target: f64,
    seen: VecDeque<(u64, f64)>,
    lost: Option<u64>,
    /// Since when it is open.
    since: Option<u64>,
    shown: bool,
    /// When it rings again. None: never.
    again: Option<u64>,
    /// How long it was open, for the last word.
    was: u64,
}

impl Track {
    pub fn look(&mut self, d: &Device, wish: Wish, now: u64) -> Step {
        match suits(d) {
            Some(true) => wish.target.map_or(Step::None, |t| self.climb(value(d), t, d.unit.as_deref().unwrap_or(""), now)),
            Some(false) => self.stay(d, wish.after.unwrap_or(0), now),
            // (a sensor without its unit is one that is away)
            None => self.climb(None, self.target, "", now),
        }
    }

    // ---------------------------------------------------------------- a number with a target

    fn climb(&mut self, v: Option<f64>, target: f64, unit: &str, now: u64) -> Step {
        if target != self.target {
            *self = Track { target, ..Track::default() };
        }
        let Some(v) = v else {
            let gone = now >= *self.lost.get_or_insert(now) + LOST;
            return match self.phase {
                Phase::Idle | Phase::There { gone: true, .. } => Step::None,
                _ if gone => {
                    *self = Track { target, ..Track::default() };
                    Step::Over(false)
                }
                _ => Step::Goes,
            };
        };
        self.lost = None;
        if self.seen.back().is_none_or(|s| s.1 != v) {
            // (the number before it was true until now)
            self.seen.push_back((now, v));
        }
        while self.seen.len() > 2 && self.seen[1].0 + BACK < now || self.seen.len() > 2000 {
            self.seen.pop_front();
        }
        let far = |a: f64| (target - a).abs();
        match self.phase {
            Phase::Idle => {
                // from the farthest it was on this side of the target
                let side = target > v;
                let from = self.seen.iter().map(|s| s.1).filter(|s| (target > *s) == side && *s != target).fold(v, |a, b| if far(b) > far(a) { b } else { a });
                let least = (far(from) * 0.03).max(if unit.starts_with('°') { 2.0 } else { 0.0 });
                if v == target || far(from) - far(v) < least || far(from) == far(v) {
                    return Step::None;
                }
                self.phase = Phase::Going { from, best: v };
                Step::Rings
            }
            Phase::Going { from, best } => {
                let there = if target > from { v >= target } else { v <= target };
                if there {
                    self.phase = Phase::There { from, gone: false };
                    return Step::Rings;
                }
                let best = if far(v) < far(best) { v } else { best };
                self.phase = Phase::Going { from, best };
                // (taken out before it was done, or a pause that goes back to the start)
                if far(v) - far(best) > (far(from) * 0.25).max(if unit.starts_with('°') { 5.0 } else { 0.0 }) {
                    self.restart(now, v);
                    return Step::Over(false);
                }
                Step::Goes
            }
            Phase::There { from, gone } => {
                let back = if target > from { target - v } else { v - target };
                if back > far(from) * if gone { 0.25 } else { 0.1 } {
                    self.restart(now, v);
                    return if gone { Step::None } else { Step::Over(false) };
                }
                if gone {
                    Step::None
                } else {
                    Step::Goes
                }
            }
        }
    }

    fn restart(&mut self, now: u64, v: f64) {
        *self = Track { target: self.target, seen: [(now, v)].into(), ..Track::default() };
    }

    /// Whether it has arrived and only waits to be seen.
    pub fn is_there(&self) -> bool {
        matches!(self.phase, Phase::There { gone: false, .. })
    }

    /// Its card was closed. One that has arrived is over with that.
    pub fn closed(&mut self) {
        if let Phase::There { gone, .. } = &mut self.phase {
            *gone = true;
        }
    }

    /// "Leave it open": no more sounds this time.
    pub fn leave(&mut self) {
        self.again = None;
    }

    /// Minutes until it is there.
    fn minutes(&self, v: f64, now: u64) -> Option<f64> {
        let first = self.seen.iter().rev().take_while(|s| s.0 + PACE >= now).last().or(self.seen.back())?;
        // (what came before the first of these says how long that number stood)
        let start = self.seen.iter().rev().find(|s| s.0 < first.0 && s.0 + 2 * PACE >= now).unwrap_or(first);
        let (time, way) = (now.saturating_sub(start.0) as f64 / MINUTE as f64, (self.target - start.1).abs() - (self.target - v).abs());
        (time >= 1.0 && way > 0.0).then(|| (self.target - v).abs() / (way / time)).filter(|m| *m < 24.0 * 60.0)
    }

    // ---------------------------------------------------------------- open, unlocked, on

    fn stay(&mut self, d: &Device, after: u32, now: u64) -> Step {
        let Some(state) = settled(d) else {
            // (on its way, or away: as it was)
            return if self.shown { Step::Goes } else { Step::None };
        };
        if !matches!(state.as_str(), "open" | "unlocked" | "on") {
            let (since, shown) = (self.since.take(), std::mem::take(&mut self.shown));
            self.was = since.map_or(0, |s| now.saturating_sub(s));
            return if shown { Step::Over(true) } else { Step::None };
        }
        let told = d.age.map(|a| d.heard.saturating_sub((a.max(0.0) * 1000.0) as u64));
        let since = *self.since.get_or_insert(told.unwrap_or(now));
        let from = since + after as u64 * MINUTE;
        if !self.shown {
            if now < from {
                return Step::None;
            }
            self.shown = true;
            self.again = Some(from.max(now) + AGAIN);
            return Step::Rings;
        }
        if self.again.is_some_and(|a| now >= a) {
            self.again = None;
            return Step::Rings;
        }
        Step::Goes
    }

    // ---------------------------------------------------------------- in words

    /// `clock`: says when that many milliseconds ago was.
    pub fn words(&self, d: &Device, name: &str, now: u64, clock: impl Fn(u64) -> String) -> Words {
        match (&self.phase, self.since) {
            (Phase::Going { from, .. } | Phase::There { from, .. }, _) => self.climb_words(d, name, *from, now),
            (_, Some(since)) => {
                let state = word(d).to_lowercase();
                let time = now.saturating_sub(since);
                let (end, leave) = match d.kind.as_str() {
                    "lock" => (Some(("Lock it", Action::Press("lock"))), true),
                    "cover" | "valve" => (Some(("Close it", Action::Press("close"))), d.can.iter().any(|c| c == "close")),
                    "binary_sensor" => (None, false),
                    _ => (Some(("Turn it off", Action::Off)), true),
                };
                Words {
                    title: format!("{name} is {state}"),
                    text: if time < MINUTE { "Just now".into() } else { format!("For {}", long(time)) },
                    short: short(time),
                    below: format!("Since {}", clock(time)),
                    bar: None,
                    end: end.filter(|_| leave),
                }
            }
            _ => {
                let state = word(d).to_lowercase();
                Words { title: format!("{name} is {state}"), text: format!("It was {} for {}", before(&state), long(self.was)), ..Words::default() }
            }
        }
    }

    fn climb_words(&self, d: &Device, name: &str, from: f64, now: u64) -> Words {
        let unit = d.unit.as_deref();
        let show = |v: f64| with_unit(&number(v), unit);
        let v = value(d).or(self.seen.back().map(|s| s.1)).unwrap_or(from);
        let there = matches!(self.phase, Phase::There { .. });
        let warm = unit.is_some_and(|u| u.starts_with('°'));
        let left = match unit {
            // (a machine that says itself how long it needs)
            Some("min") if self.target == 0.0 => Some(v),
            Some("h") if self.target == 0.0 => Some(v * 60.0),
            Some("s") if self.target == 0.0 => Some(v / 60.0),
            _ => self.minutes(v, now),
        };
        let text = match (there, left) {
            (true, _) if warm && self.target > from => "Done. Take it out.".into(),
            (true, _) => "Done.".into(),
            (false, Some(m)) => about(m),
            (false, None) => format!("On its way to {}", show(self.target)),
        };
        let whole = (self.target - from).abs();
        let part = if there || whole == 0.0 { 1.0 } else { (1.0 - (self.target - v).abs() / whole).clamp(0.0, 1.0) };
        Words {
            title: name.into(),
            text: text.clone(),
            short: format!("{} of {}", show(v), show(self.target)),
            below: text,
            bar: Some((part as f32, show(v), show(self.target))),
            end: None,
        }
    }
}

fn before(state: &str) -> &'static str {
    match state {
        "closed" => "open",
        "locked" => "unlocked",
        "off" => "on",
        "dry" => "wet",
        "unplugged" => "plugged in",
        "disconnected" => "connected",
        "away" => "home",
        "normal" => "low",
        _ => "on",
    }
}

fn count(n: u64, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// "3 minutes", "1 hour and 5 minutes"
fn long(ms: u64) -> String {
    let m = ms / MINUTE;
    match (m / 60, m % 60) {
        (0, 0) => "less than a minute".into(),
        (0, m) => count(m, "minute"),
        (h, 0) => count(h, "hour"),
        (h, m) if h < 24 => format!("{} and {}", count(h, "hour"), count(m, "minute")),
        (h, _) => count(h / 24, "day"),
    }
}

fn short(ms: u64) -> String {
    let m = ms / MINUTE;
    match m / 60 {
        0 => format!("{m} min"),
        h if h < 24 => format!("{h}:{:02} h", m % 60),
        h => count(h / 24, "day"),
    }
}

/// Never more exact than it can be.
fn about(minutes: f64) -> String {
    let m = minutes.ceil().max(1.0) as u64;
    match m {
        1..=10 => format!("About {} to go", count(m, "minute")),
        11..=90 => format!("About {} minutes to go", (m + 2) / 5 * 5),
        _ => format!("About {} hours to go", number((minutes / 30.0).round() / 2.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: u64 = MINUTE;

    fn probe(v: f64) -> Device {
        Device { kind: "sensor".into(), available: true, text: Some(number(v)), unit: Some("°F".into()), ..Default::default() }
    }

    fn garage(state: &str) -> Device {
        Device { kind: "cover".into(), available: true, state: Some(state.into()), can: vec!["close".into()], ..Default::default() }
    }

    #[test]
    fn a_roast() {
        let (w, mut t) = (Wish { target: Some(135.0), after: None }, Track::default());
        let at = |t: &Track, v, now| t.words(&probe(v), "Steak", now, |_| String::new());
        // in the drawer nothing happens, and in the cold meat it falls first
        for (i, v) in [71.0, 71.5, 70.0, 45.0, 40.0, 41.0].into_iter().enumerate() {
            assert_eq!(t.look(&probe(v), w, i as u64 * M), Step::None, "{v}");
        }
        assert_eq!(t.look(&probe(45.0), w, 10 * M), Step::Rings);
        for i in 1..=60 {
            assert_eq!(t.look(&probe(45.0 + i as f64), w, (10 + i) * M), Step::Goes);
        }
        let x = at(&t, 105.0, 70 * M);
        assert_eq!((x.text.as_str(), x.short.as_str()), ("About 30 minutes to go", "105° of 135°"));
        assert!(x.bar.is_some_and(|b| b.0 > 0.3 && b.0 < 0.8));
        // out of reach for a moment
        assert_eq!(t.look(&Device { available: false, ..probe(0.0) }, w, 71 * M), Step::Goes);
        assert_eq!(t.look(&probe(135.2), w, 100 * M), Step::Rings);
        assert_eq!((t.is_there(), at(&t, 135.2, 100 * M).text.as_str()), (true, "Done. Take it out."));
        assert_eq!(t.look(&probe(138.0), w, 101 * M), Step::Goes);
        // closed: it does not start again while it cools down a little
        t.closed();
        assert_eq!(t.look(&probe(133.0), w, 102 * M), Step::None);
        assert_eq!(t.look(&probe(134.0), w, 103 * M), Step::None);
        // cold again, and the next one
        assert_eq!(t.look(&probe(70.0), w, 200 * M), Step::None);
        assert_eq!(t.look(&probe(80.0), w, 210 * M), Step::Rings);
        // taken out too early
        assert_eq!(t.look(&probe(120.0), w, 240 * M), Step::Goes);
        assert_eq!(t.look(&probe(75.0), w, 245 * M), Step::Over(false));
    }

    #[test]
    fn a_machine_that_counts_down_and_a_sensor_that_is_gone() {
        let d = |v: f64| Device { unit: Some("min".into()), ..probe(v) };
        let (w, mut t) = (Wish { target: Some(0.0), after: None }, Track::default());
        assert_eq!((t.look(&d(0.0), w, 0), t.look(&d(50.0), w, M), t.look(&d(48.0), w, 3 * M)), (Step::None, Step::None, Step::Rings));
        assert_eq!(t.words(&d(48.0), "Washer", 3 * M, |_| String::new()).text, "About 50 minutes to go");
        let away = Device { available: false, text: None, ..d(0.0) };
        assert_eq!((t.look(&away, w, 4 * M), t.look(&away, w, 15 * M), t.look(&away, w, 16 * M)), (Step::Goes, Step::Over(false), Step::None));
        assert_eq!((t.look(&d(9.0), w, 20 * M), t.look(&d(8.0), w, 21 * M), t.look(&d(0.0), w, 30 * M)), (Step::None, Step::Rings, Step::Rings));
        assert_eq!(t.words(&d(0.0), "Washer", 30 * M, |_| String::new()).text, "Done.");
    }

    #[test]
    fn a_garage_that_stays_open() {
        let (w, mut t) = (Wish { target: None, after: Some(5) }, Track::default());
        assert_eq!((t.look(&garage("closed"), w, 0), t.look(&garage("open"), w, M), t.look(&garage("open"), w, 5 * M)), (Step::None, Step::None, Step::None));
        assert_eq!((t.look(&garage("open"), w, 6 * M), t.look(&garage("open"), w, 7 * M)), (Step::Rings, Step::Goes));
        let x = t.words(&garage("open"), "Garage door", 21 * M, |ago| format!("{} ago", ago / M));
        assert_eq!((x.title.as_str(), x.text.as_str(), x.short.as_str(), x.below.as_str()), ("Garage door is open", "For 20 minutes", "20 min", "Since 20 ago"));
        assert_eq!(x.end.unwrap().0, "Close it");
        assert_eq!((t.look(&garage("open"), w, 66 * M), t.look(&garage("open"), w, 67 * M)), (Step::Rings, Step::Goes));
        assert_eq!((t.look(&garage("closing"), w, 68 * M), t.look(&garage("closed"), w, 69 * M)), (Step::Goes, Step::Over(true)));
        let x = t.words(&garage("closed"), "Garage door", 69 * M, |_| String::new());
        assert_eq!((x.title.as_str(), x.text.as_str()), ("Garage door is closed", "It was open for 1 hour and 8 minutes"));
        assert_eq!(t.look(&garage("closed"), w, 70 * M), Step::None);
    }

    #[test]
    fn open_since_before_the_app_ran_and_left_open() {
        let (w, mut t) = (Wish { target: None, after: Some(10) }, Track::default());
        let d = Device { age: Some(1200.0), heard: 30 * M, ..garage("open") };
        assert_eq!(t.look(&d, w, 30 * M), Step::Rings);
        assert_eq!(t.words(&d, "G", 30 * M, |_| String::new()).short, "20 min");
        t.leave();
        assert_eq!(t.look(&d, w, 300 * M), Step::Goes);
    }

    #[test]
    fn what_can_have_one() {
        let of = |kind: &str, class: &str| suits(&Device { kind: kind.into(), class: Some(class.into()), ..Default::default() });
        assert_eq!((of("cover", "garage"), of("binary_sensor", "door"), of("binary_sensor", "motion"), of("scene", "")), (Some(false), Some(false), None, None));
        assert_eq!((suits(&probe(3.0)), of("sensor", "timestamp")), (Some(true), None));
        assert_eq!((about(0.2), about(33.0), about(135.0)), ("About 1 minute to go".into(), "About 35 minutes to go".into(), "About 2.5 hours to go".into()));
    }
}
