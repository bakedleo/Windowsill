//! Follows what happens on this PC and at home, and says when an automation (auto.rs) begins and when it is over.

use crate::core::auto::{between, device_is, Part, Rule};
use crate::core::pc::Sound;
use crate::core::protocol::Device;
use chrono::{Datelike, Duration, NaiveDateTime, NaiveTime};
use std::collections::HashMap;

/// A program without a window for a moment has not been closed, and one that is not in front for a moment has not
/// been left.
const CLOSED_MS: u64 = 3000;
const LEFT_MS: u64 = 2000;
/// Something is full-screen, or no longer, only once it has been so for this long.
const REALLY_MS: u64 = 3000;
/// A time of day that passed while the PC slept is over.
const LATE_S: i64 = 120;
/// A bell that rang longer ago than this is no news. Seconds.
const JUST_NOW: f64 = 20.0;
/// Minutes without a key or the mouse, and it is not in use.
const UNUSED: u64 = 5;

/// How things are. None: not known.
pub struct Now<'a> {
    pub time: NaiveDateTime,
    /// Never goes back.
    pub ms: u64,
    pub locked: Option<bool>,
    /// Minutes.
    pub idle: Option<u64>,
    pub full: Option<bool>,
    /// The one in front, and all with a window.
    pub programs: Option<(Option<&'a str>, &'a [String])>,
    pub sound: Option<&'a Sound>,
    /// The user has just signed in. Said once.
    pub signed_in: bool,
    pub device: &'a dyn Fn(&str) -> Option<Device>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum News {
    /// lasts: it will be over some time.
    Begins { id: u32, lasts: bool },
    Over { id: u32 },
}

#[derive(Debug, Default)]
struct Trigger {
    is: Option<bool>,
    /// What an event last said.
    said: Option<String>,
}

#[derive(Debug, Default)]
struct Followed {
    when: Vec<Part>,
    triggers: Vec<Trigger>,
    at_work: bool,
}

#[derive(Debug, Default)]
pub struct Follow {
    rules: HashMap<u32, Followed>,
    /// When a program was last there, or in front.
    ran: HashMap<String, u64>,
    front: HashMap<String, u64>,
    know_programs: bool,
    locked: Option<bool>,
    full: Option<bool>,
    full_changes: Option<u64>,
    time: Option<NaiveDateTime>,
    idle: Option<u64>,
}

impl Follow {
    /// One that was at work when the app ended. It is over as soon as that is known.
    pub fn resume(&mut self, r: &Rule) {
        self.follow(r).at_work = true;
    }

    /// Whatever it was doing: it begins anew.
    pub fn forget(&mut self, id: u32) {
        self.rules.remove(&id);
    }

    fn follow(&mut self, r: &Rule) -> &mut Followed {
        let f = self.rules.entry(r.id).or_default();
        if f.when != r.when {
            f.when = r.when.clone();
            f.triggers = r.when.iter().map(|_| Trigger::default()).collect();
        }
        f
    }

    /// Whether one of its lasting triggers is so at the moment.
    pub fn is_so(&self, r: &Rule, now: &Now) -> bool {
        r.when.iter().any(|p| p.lasts() && self.is(p, now, None) == Some(true))
    }

    /// Whether one that was just made or turned on is at work from now on: its program is there already.
    pub fn at_once(&mut self, r: &Rule, now: &Now) -> bool {
        // (nothing is followed while there are none)
        self.view(now);
        r.when.iter().any(|p| p.kind == "program" && p.lasts() && self.is(p, now, None) == Some(true)) && self.allows(r, now)
    }

    pub fn start(&mut self, r: &Rule) {
        self.follow(r).at_work = true;
    }

    fn view(&mut self, now: &Now) {
        self.locked = now.locked.or(self.locked);
        self.idle = now.idle;
        let locked = self.locked == Some(true);
        self.know_programs = now.programs.is_some();
        if let Some((front, all)) = now.programs {
            self.ran.extend(all.iter().map(|p| (p.clone(), now.ms)));
            if locked {
                // (behind the lock screen everything is as it was)
                self.front.values_mut().for_each(|at| *at = now.ms);
            } else if let Some(f) = front {
                self.front.insert(f.into(), now.ms);
            }
            self.ran.retain(|_, at| now.ms < *at + CLOSED_MS);
            self.front.retain(|_, at| now.ms < *at + LEFT_MS);
        }
        // (a locked PC has nothing on the screen, but the movie is not over)
        match now.full.filter(|_| !locked) {
            Some(f) if self.full.is_some_and(|was| was != f) => {
                if now.ms >= *self.full_changes.get_or_insert(now.ms) + REALLY_MS {
                    (self.full, self.full_changes) = (Some(f), None);
                }
            }
            Some(f) => (self.full, self.full_changes) = (Some(f), None),
            None => self.full_changes = None,
        }
    }

    /// Whether something is so. `was`: whether it was so before.
    fn is(&self, p: &Part, now: &Now, was: Option<bool>) -> Option<bool> {
        let program = |all: &HashMap<String, u64>| self.know_programs.then(|| all.contains_key(&p.id));
        let turned = |b: Option<bool>| if p.is == "off" { b.map(|b| !b) } else { b };
        match p.kind.as_str() {
            "program" => match p.is.as_str() {
                "running" => program(&self.ran),
                "closes" | "not_running" => program(&self.ran).map(|b| !b),
                "front" => program(&self.front),
                "leaves" | "not_front" => program(&self.front).map(|b| !b),
                _ => None,
            },
            "full" => turned(self.full),
            "locked" => turned(self.locked),
            "idle" => {
                let long = self.idle? >= p.number.unwrap_or(10.0).max(1.0) as u64;
                // (somebody who watches a movie is not away, and a touch of the mouse on a locked PC is not being back)
                Some(match was {
                    Some(true) => long || self.locked == Some(true),
                    _ => long && self.full != Some(true),
                })
            }
            "sound" => {
                let s = now.sound?;
                let there = s.outputs.contains(&p.id) || s.inputs.contains(&p.id);
                Some(there == (p.is != "out"))
            }
            "device" => {
                let d = (now.device)(&p.id)?;
                let mut than = p.number;
                if let (Some(true), Some(n)) = (was, than) {
                    // (a number that wavers is not over every time)
                    let slack = (n.abs() * 0.005).clamp(0.1, 5.0);
                    than = Some(if p.is == "above" { n - slack } else { n + slack });
                }
                device_is(&d, &p.is, than)
            }
            _ => None,
        }
    }

    pub fn look(&mut self, rules: &[Rule], now: &Now) -> Vec<News> {
        self.view(now);
        self.rules.retain(|id, _| rules.iter().any(|r| r.on && r.id == *id));
        // (a clock that was set back, as in autumn, does not make things happen twice)
        let last = self.time.filter(|t| *t <= now.time + Duration::hours(2)).unwrap_or(now.time);
        self.time = Some(last.max(now.time));
        let mut out = vec![];
        for r in rules.iter().filter(|r| r.on) {
            let known: Vec<Option<bool>> = {
                let f = self.follow(r);
                f.triggers.iter().map(|t| t.is).collect()
            };
            let is: Vec<Option<bool>> = r.when.iter().zip(&known).map(|(p, was)| self.is(p, now, *was)).collect();
            let f = self.rules.get_mut(&r.id).unwrap();
            let (mut begins, mut lasts) = (false, false);
            for ((p, t), is) in r.when.iter().zip(&mut f.triggers).zip(is) {
                let happened = match p.kind.as_str() {
                    "signin" => now.signed_in,
                    "time" => passed(&p.from, last, now.time),
                    "device" if p.is == "rings" => {
                        let d = (now.device)(&p.id).filter(|d| d.available);
                        let said = d.as_ref().and_then(|d| d.state.clone());
                        let new = said.is_some() && t.said.is_some() && t.said != said && d.is_some_and(|d| d.age.is_some_and(|a| a < JUST_NOW));
                        t.said = said.or(t.said.take());
                        new
                    }
                    // (what is so already when it is first looked at does not begin)
                    _ => match is {
                        Some(is) => t.is.replace(is) == Some(false) && is,
                        None => false,
                    },
                };
                begins |= happened;
                lasts |= p.lasts() && t.is == Some(true);
            }
            if f.at_work {
                let over = r.when.iter().zip(&f.triggers).filter(|(p, _)| p.lasts()).all(|(_, t)| t.is == Some(false));
                if over {
                    f.at_work = false;
                    out.push(News::Over { id: r.id });
                }
            }
            if begins && !f.at_work && self.allows(r, now) {
                self.rules.get_mut(&r.id).unwrap().at_work = lasts;
                out.push(News::Begins { id: r.id, lasts });
            }
        }
        out
    }

    /// Whether its conditions are met. What is not known is not.
    pub fn allows(&self, r: &Rule, now: &Now) -> bool {
        let met = |p: &Part| self.met(p, now) == Some(true);
        match r.any {
            true => r.ifs.is_empty() || r.ifs.iter().any(met),
            false => r.ifs.iter().all(met),
        }
    }

    fn met(&self, p: &Part, now: &Now) -> Option<bool> {
        let full = self.full.unwrap_or(false);
        match p.kind.as_str() {
            "time" => Some(between(now.time.time(), &p.from, &p.to)),
            "days" => Some(p.days.contains(&(now.time.weekday().num_days_from_monday() as u8))),
            "pc" => match p.is.as_str() {
                "locked" => self.locked,
                "not_locked" => self.locked.map(|l| !l),
                "used" => Some(!self.locked? && (self.idle? < UNUSED || full)),
                "full" => self.full,
                "not_full" => self.full.map(|f| !f),
                _ => None,
            },
            _ => self.is(p, now, None),
        }
    }
}

fn passed(at: &str, last: NaiveDateTime, now: NaiveDateTime) -> bool {
    let Ok(t) = NaiveTime::parse_from_str(at, "%H:%M") else { return false };
    // (yesterday too: midnight may lie in between)
    [now.date(), now.date() - Duration::days(1)].into_iter().any(|d| {
        let at = d.and_time(t);
        last < at && at <= now && (now - at).num_seconds() < LATE_S
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Pc {
        f: Follow,
        ms: u64,
        time: NaiveDateTime,
        locked: bool,
        idle: u64,
        full: bool,
        front: Option<&'static str>,
        programs: Option<Vec<String>>,
        sound: Sound,
        signed_in: bool,
        device: RefCell<Option<Device>>,
    }

    fn at(t: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    impl Pc {
        fn new() -> Pc {
            Pc { f: Follow::default(), ms: 1000, time: at("2026-12-25 12:00:00"), locked: false, idle: 0, full: false, front: None, programs: Some(vec![]), sound: Sound::default(), signed_in: false, device: RefCell::new(None) }
        }

        fn look_with<T>(&mut self, what: impl FnOnce(&mut Follow, &Now) -> T) -> T {
            let device = |_: &str| self.device.borrow().clone();
            let programs = self.programs.as_deref().map(|p| (self.front, p));
            let now = Now { time: self.time, ms: self.ms, locked: Some(self.locked), idle: Some(self.idle), full: Some(self.full), programs, sound: Some(&self.sound), signed_in: self.signed_in, device: &device };
            what(&mut self.f, &now)
        }

        fn look(&mut self, r: &[Rule]) -> Vec<News> {
            self.look_with(|f, now| f.look(r, now))
        }

        /// The news of the next `s` seconds.
        fn wait(&mut self, r: &[Rule], s: u64) -> Vec<News> {
            let mut out = vec![];
            for _ in 0..s {
                self.ms += 1000;
                self.time += Duration::seconds(1);
                out.extend(self.look(r));
            }
            out
        }
    }

    fn p(kind: &str, id: &str, is: &str) -> Part {
        Part { kind: kind.into(), id: id.into(), is: is.into(), ..Default::default() }
    }

    fn rule(when: Vec<Part>) -> [Rule; 1] {
        [Rule { id: 1, on: true, when, ..Default::default() }]
    }

    const BEGINS: News = News::Begins { id: 1, lasts: true };
    const ONCE: News = News::Begins { id: 1, lasts: false };
    const OVER: News = News::Over { id: 1 };

    #[test]
    fn a_program_from_start_to_end() {
        let mut pc = Pc::new();
        let r = rule(vec![p("program", "Game", "running")]);
        pc.programs = None;
        assert_eq!(pc.wait(&r, 2), []);
        // it runs already
        pc.programs = Some(vec!["Game".into()]);
        assert_eq!(pc.wait(&r, 2), []);
        pc.programs = Some(vec![]);
        assert_eq!(pc.wait(&r, 5), []);
        pc.programs = Some(vec!["Game".into()]);
        assert_eq!(pc.wait(&r, 2), [BEGINS]);
        // for a moment it has no window
        pc.programs = Some(vec![]);
        assert_eq!(pc.wait(&r, 2), []);
        pc.programs = Some(vec!["Game".into()]);
        assert_eq!(pc.wait(&r, 5), []);
        pc.programs = Some(vec![]);
        assert_eq!(pc.wait(&r, 5), [OVER]);
        let r = rule(vec![p("program", "Game", "closes")]);
        assert_eq!(pc.wait(&r, 2), []);
        pc.programs = Some(vec!["Game".into()]);
        assert_eq!(pc.wait(&r, 2), []);
        pc.programs = Some(vec![]);
        assert_eq!(pc.wait(&r, 5), [ONCE]);
    }

    #[test]
    fn a_program_in_front() {
        let mut pc = Pc::new();
        let r = rule(vec![p("program", "Game", "front")]);
        pc.wait(&r, 1);
        pc.front = Some("Game");
        assert_eq!(pc.wait(&r, 1), [BEGINS]);
        // the lock screen is no other program
        (pc.locked, pc.front) = (true, None);
        assert_eq!(pc.wait(&r, 60), []);
        (pc.locked, pc.front) = (false, Some("Game"));
        assert_eq!(pc.wait(&r, 2), []);
        pc.front = Some("Browser");
        assert_eq!(pc.wait(&r, 3), [OVER]);
    }

    #[test]
    fn locked_away_and_a_movie() {
        let mut pc = Pc::new();
        let lock = rule(vec![p("locked", "", "on")]);
        let away = rule(vec![Part { number: Some(10.0), ..p("idle", "", "") }]);
        pc.look(&lock);
        pc.locked = true;
        assert_eq!(pc.wait(&lock, 1), [BEGINS]);
        pc.locked = false;
        assert_eq!(pc.wait(&lock, 1), [OVER]);
        pc.wait(&away, 1);
        (pc.idle, pc.full) = (60, true);
        let mut f = pc.wait(&away, 5);
        // (away before the movie counted as one)
        f.truncate(1);
        assert_eq!(f, [BEGINS]);
        let mut pc = Pc::new();
        pc.full = true;
        pc.wait(&away, 5);
        pc.idle = 60;
        assert_eq!(pc.wait(&away, 5), []);
        pc.full = false;
        assert_eq!(pc.wait(&away, 5), [BEGINS]);
        // the mouse moves on the lock screen
        (pc.locked, pc.idle) = (true, 0);
        assert_eq!(pc.wait(&away, 5), []);
        pc.locked = false;
        assert_eq!(pc.wait(&away, 1), [OVER]);
    }

    #[test]
    fn full_screen_counts_after_a_while() {
        let mut pc = Pc::new();
        let r = rule(vec![p("full", "", "on")]);
        pc.look(&r);
        pc.full = true;
        assert_eq!(pc.wait(&r, 2), []);
        assert_eq!(pc.wait(&r, 3), [BEGINS]);
        (pc.full, pc.locked) = (false, true);
        assert_eq!(pc.wait(&r, 20), []);
        pc.locked = false;
        assert_eq!(pc.wait(&r, 5), [OVER]);
    }

    #[test]
    fn a_time_of_day() {
        let mut pc = Pc::new();
        let r = rule(vec![Part { from: "00:00".into(), ..p("time", "", "") }]);
        pc.time = at("2026-12-25 23:59:55");
        assert_eq!(pc.look(&r), []);
        assert_eq!(pc.wait(&r, 100), [ONCE]);
        // asleep at that time: a minute late is fine, an hour is not
        for (woken, n) in [("2026-12-27 00:01:00", 1), ("2026-12-28 01:00:00", 0)] {
            pc.time = at(woken);
            assert_eq!(pc.look(&r).len(), n, "{woken}");
        }
        // the clock is set back an hour
        let r = rule(vec![Part { from: "01:30".into(), ..p("time", "", "") }]);
        pc.time = at("2026-12-28 01:29:59");
        pc.f = Follow::default();
        pc.look(&r);
        assert_eq!(pc.wait(&r, 3), [ONCE]);
        pc.time = at("2026-12-28 01:29:59") - Duration::minutes(20);
        assert_eq!(pc.wait(&r, 1300), []);
    }

    #[test]
    fn any_trigger_and_conditions() {
        let mut pc = Pc::new();
        let mut r = rule(vec![p("program", "A", "running"), p("program", "B", "running"), p("signin", "", "")]);
        pc.look(&r);
        pc.programs = Some(vec!["A".into()]);
        assert_eq!(pc.wait(&r, 1), [BEGINS]);
        pc.programs = Some(vec!["A".into(), "B".into()]);
        assert_eq!(pc.wait(&r, 5), []);
        pc.programs = Some(vec!["B".into()]);
        assert_eq!(pc.wait(&r, 5), []);
        pc.programs = Some(vec![]);
        assert_eq!(pc.wait(&r, 5), [OVER]);
        pc.signed_in = true;
        assert_eq!(pc.look(&r), [ONCE]);
        // it is Friday, twelve o'clock
        r[0].ifs = vec![Part { days: vec![4], ..p("days", "", "") }, Part { from: "18:00".into(), to: "23:00".into(), ..p("time", "", "") }];
        assert_eq!(pc.look(&r), []);
        r[0].any = true;
        assert_eq!(pc.look(&r), [ONCE]);
        r[0].ifs = vec![p("pc", "", "used"), p("program", "A", "not_running")];
        r[0].any = false;
        assert_eq!(pc.look(&r), [ONCE]);
        pc.programs = None;
        assert_eq!(pc.look(&r), []);
        r[0].on = false;
        assert_eq!(pc.look(&r), []);
    }

    #[test]
    fn devices_and_a_connection_that_breaks_off() {
        let mut pc = Pc::new();
        let r = rule(vec![Part { number: Some(75.0), ..p("device", "t", "above") }]);
        let says = |v: &str| Some(Device { kind: "sensor".into(), available: true, text: Some(v.into()), ..Default::default() });
        assert_eq!(pc.look(&r), []);
        for (v, n) in [("80", None), ("70", None), ("75.2", Some(BEGINS)), ("74.9", None), ("", None), ("74", Some(OVER))] {
            *pc.device.borrow_mut() = says(v);
            assert_eq!(pc.wait(&r, 1).first().copied(), n, "{v}");
        }
        let r = rule(vec![p("device", "b", "rings")]);
        let rang = |at: &str, age: f64| Some(Device { kind: "event".into(), available: true, state: Some(at.into()), age: Some(age), ..Default::default() });
        for (d, n) in [(rang("1", 1.0), None), (rang("2", 1.0), Some(ONCE)), (rang("2", 5.0), None), (None, None), (rang("3", 900.0), None), (rang("4", 0.0), Some(ONCE))] {
            *pc.device.borrow_mut() = d;
            assert_eq!(pc.wait(&r, 1).first().copied(), n);
        }
    }

    #[test]
    fn after_a_restart_of_the_app() {
        let mut pc = Pc::new();
        let r = rule(vec![p("program", "Game", "running")]);
        pc.f.resume(&r[0]);
        pc.programs = None;
        assert_eq!(pc.wait(&r, 3), []);
        pc.programs = Some(vec!["Game".into()]);
        assert_eq!(pc.wait(&r, 3), []);
        assert!(pc.look_with(|f, now| f.is_so(&r[0], now)));
        pc.programs = Some(vec![]);
        assert_eq!(pc.wait(&r, 5), [OVER]);
        pc.f.resume(&r[0]);
        assert_eq!(pc.wait(&r, 1), [OVER]);
    }

    #[test]
    fn a_new_one_begins_if_its_program_is_there_already() {
        let mut pc = Pc::new();
        pc.programs = Some(vec!["Game".into()]);
        let mut r = Rule { id: 1, on: true, when: vec![p("program", "Game", "running")], ..Default::default() };
        assert!(pc.look_with(|f, now| f.at_once(&r, now)));
        r.ifs = vec![p("pc", "", "locked")];
        assert!(!pc.look_with(|f, now| f.at_once(&r, now)));
        // the end of another one, or the lock, are things that happen
        for when in [p("program", "Other", "closes"), p("locked", "", "off")] {
            let r = Rule { id: 1, on: true, when: vec![when], ..Default::default() };
            assert!(!pc.look_with(|f, now| f.at_once(&r, now)));
        }
    }
}
