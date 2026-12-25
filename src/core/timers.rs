//! Timers that were set through the assistant. Home Assistant counts too, but the ringing must not depend
//! on the connection: once a timer is known here, it rings here. Times are milliseconds of a clock that
//! also runs while the PC sleeps.

use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;

/// Home Assistant says when a timer is over; without that word it rings here this much later.
const GRACE_MS: u64 = 3000;
/// A timer that is gone was cancelled, unless it was as good as over.
const NEARLY_MS: u64 = 1500;

/// As Home Assistant tells it (custom_components/windowsill/timers.py). Seconds.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Told {
    pub id: String,
    pub name: String,
    pub total: u64,
    pub left: u64,
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Timer {
    id: String,
    name: String,
    /// When it is over, or how long it still has.
    ends: Result<u64, u64>,
    /// Home Assistant does not know it (any more).
    own: bool,
}

/// For the popup.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub left: String,
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Over {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    Cancel,
    Pause,
    Resume,
}

#[derive(Default)]
pub struct Timers {
    list: Vec<Timer>,
    /// Changes when Home Assistant starts anew, and has forgotten its timers.
    run: String,
    rung: HashSet<String>,
    made: u32,
}

impl Timers {
    /// What Home Assistant says. Returns those that ring now.
    pub fn told(&mut self, run: &str, timers: Vec<Told>, done: &[String], now: u64) -> Vec<Over> {
        let forgotten = !self.run.is_empty() && self.run != run;
        self.run = run.into();
        let mut over = vec![];
        for t in std::mem::take(&mut self.list) {
            if t.own || (forgotten && !done.contains(&t.id)) {
                self.list.push(Timer { own: true, ..t });
            } else if done.contains(&t.id) || (t.ends.is_ok_and(|e| e <= now + NEARLY_MS) && !timers.iter().any(|n| n.id == t.id)) {
                self.ring(t, &mut over);
            }
        }
        for t in timers {
            if !self.rung.contains(&t.id) {
                let left = t.left * 1000;
                self.list.push(Timer { id: t.id, name: t.name, ends: if t.paused { Err(left) } else { Ok(now + left) }, own: false });
            }
        }
        over
    }

    /// Returns those that ring now.
    pub fn tick(&mut self, now: u64, online: bool) -> Vec<Over> {
        let mut over = vec![];
        for t in std::mem::take(&mut self.list) {
            let grace = if online && !t.own { GRACE_MS } else { 0 };
            match t.ends {
                Ok(e) if now >= e + grace => self.ring(t, &mut over),
                _ => self.list.push(t),
            }
        }
        over
    }

    fn ring(&mut self, t: Timer, over: &mut Vec<Over>) {
        if self.rung.insert(t.id.clone()) {
            over.push(Over { id: t.id, name: t.name });
        }
    }

    /// Something was pressed. Returns the message for Home Assistant, if the timer is one of its own.
    pub fn act(&mut self, id: &str, what: Do, now: u64, online: bool) -> Option<String> {
        let at = self.list.iter().position(|t| t.id == id)?;
        let t = &mut self.list[at];
        // (without a connection Home Assistant goes on with it, but it does not ring here)
        if !t.own && !online && what != Do::Cancel {
            return None;
        }
        let own = t.own;
        let word = match (what, t.ends) {
            (Do::Cancel, _) => {
                self.rung.insert(id.into());
                self.list.remove(at);
                "cancel"
            }
            (Do::Pause, Ok(e)) => (t.ends = Err(e.saturating_sub(now)), "pause").1,
            (Do::Resume, Err(left)) => (t.ends = Ok(now + left), "resume").1,
            _ => return None,
        };
        (!own && online).then(|| json!({"type": "timer", "id": id, "do": word}).to_string())
    }

    /// One that only this PC knows.
    pub fn start_own(&mut self, name: &str, seconds: u64, now: u64) {
        self.made += 1;
        self.list.push(Timer { id: format!("own{}", self.made), name: name.into(), ends: Ok(now + seconds * 1000), own: true });
    }

    /// The next one to end comes first, and paused ones last.
    pub fn rows(&self, now: u64) -> Vec<Row> {
        let mut all: Vec<&Timer> = self.list.iter().collect();
        all.sort_by_key(|t| (t.ends.is_err(), t.ends.unwrap_or_else(|l| l)));
        let row = |t: &&Timer| {
            let left = t.ends.map_or_else(|l| l, |e| e.saturating_sub(now));
            Row { id: t.id.clone(), name: title(&t.name), left: clock(left.div_ceil(1000)), paused: t.ends.is_err() }
        };
        all.iter().map(row).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }
}

/// Has Home Assistant start one, so that it can be talked about.
pub fn start(name: &str, seconds: u64) -> String {
    json!({"type": "timer", "do": "start", "name": name, "seconds": seconds}).to_string()
}

/// "Pizza timer", or "Timer".
pub fn title(name: &str) -> String {
    let name = name.trim();
    let mut c = name.chars();
    match c.next() {
        None => "Timer".into(),
        Some(first) => format!("{}{} timer", first.to_uppercase(), c.as_str()),
    }
}

fn clock(s: u64) -> String {
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(id: &str, left: u64, paused: bool) -> Told {
        Told { id: id.into(), name: "pizza".into(), total: 600, left, paused }
    }
    fn ids(over: Vec<Over>) -> Vec<String> {
        over.into_iter().map(|o| o.id).collect()
    }

    #[test]
    fn it_rings_once_whoever_notices_first() {
        let mut t = Timers::default();
        assert!(t.told("r", vec![told("a", 10, false), told("b", 5, false)], &[], 1000).is_empty());
        assert_eq!(t.rows(1000).iter().map(|r| r.left.as_str()).collect::<Vec<_>>(), ["0:05", "0:10"]);
        assert_eq!(ids(t.told("r", vec![told("a", 5, false)], &["b".into()], 6000)), ["b"]);
        // while Home Assistant can still say it, this PC waits a moment
        assert!(t.tick(11_100, true).is_empty());
        assert_eq!(ids(t.tick(11_100, false)), ["a"]);
        assert!(t.told("r", vec![], &["a".into()], 11_500).is_empty());
        assert!(t.told("r", vec![told("a", 1, false)], &[], 11_500).is_empty() && t.is_empty());
    }

    #[test]
    fn gone_is_cancelled_unless_it_was_over_or_home_assistant_restarted() {
        let mut t = Timers::default();
        t.told("r", vec![told("a", 100, false), told("b", 10, false)], &[], 0);
        assert_eq!(ids(t.told("r", vec![], &[], 9_000)), ["b"]);
        assert!(t.is_empty());
        t.told("r", vec![told("c", 100, false)], &[], 10_000);
        assert!(t.told("new", vec![], &[], 20_000).is_empty());
        assert_eq!(t.rows(20_000)[0].left, "1:30");
        // now it is this PC's own
        assert_eq!(t.act("c", Do::Pause, 20_000, true), None);
        assert!(t.told("new", vec![], &[], 30_000).is_empty() && t.tick(500_000, true).is_empty());
        t.act("c", Do::Resume, 500_000, true);
        assert_eq!(ids(t.tick(590_000, true)), ["c"]);
    }

    #[test]
    fn pressed() {
        let mut t = Timers::default();
        t.told("r", vec![told("a", 4000, false)], &[], 0);
        assert_eq!((t.rows(0)[0].left.as_str(), t.rows(0)[0].name.as_str()), ("1:06:40", "Pizza timer"));
        assert!(t.act("a", Do::Pause, 1000, true).unwrap().contains("\"pause\""));
        assert!(t.rows(90_000)[0].paused);
        assert_eq!(t.act("a", Do::Resume, 1000, false), None);
        assert!(t.act("a", Do::Cancel, 1000, true).unwrap().contains("\"cancel\""));
        assert!(t.is_empty() && t.act("a", Do::Cancel, 1000, true).is_none());
        t.start_own("", 60, 0);
        assert_eq!(t.rows(1)[0].name, "Timer");
    }
}
