//! Follows what happens on this PC and at home, and says which triggers of the automations (auto.rs) go off, and
//! whether conditions are met.

use crate::core::auto::{Join, Part};
use crate::core::choose::{between, device_is};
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
/// The sound devices are as they are once nothing has changed for this long.
const SOUND_MS: u64 = 1000;
/// After the start, and after the PC slept, sound devices are not new for this long.
const QUIET_MS: u64 = 10_000;
/// Nobody looked for this long: the PC slept.
const SLEPT_S: i64 = 20;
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

/// An automation, and in it the part that waits for a trigger (0: the automation itself).
pub type Key = (u32, u32);

/// Triggers to look at, and how they belong together.
pub type Watch<'a> = (Key, Join, &'a [Part]);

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
    /// Whether none of them was so.
    none: Option<bool>,
}

/// What just happened to the sound devices.
#[derive(Debug, Default, PartialEq)]
struct Heard {
    /// Plugged in, and unplugged: outputs, then inputs.
    came: [Vec<String>; 2],
    went: [Vec<String>; 2],
    /// The new default: of the output, of it for calls, and the same of the input.
    now: [Option<String>; 4],
}

#[derive(Debug, Default)]
pub struct Follow {
    all: HashMap<Key, Followed>,
    /// When a program was last there, or in front.
    ran: HashMap<String, u64>,
    front: HashMap<String, u64>,
    know_programs: bool,
    locked: Option<bool>,
    full: Option<bool>,
    full_changes: Option<u64>,
    time: Option<NaiveDateTime>,
    idle: Option<u64>,
    /// The sound devices as they were taken note of, and as they are since a moment.
    sound: Option<Sound>,
    other: Option<(Sound, u64)>,
    quiet_until: Option<u64>,
    heard: Heard,
}

fn defaults(s: &Sound) -> [&Option<String>; 4] {
    [&s.output, &s.output_calls, &s.input, &s.input_calls]
}

impl Follow {
    /// This automation was at work when the app ended: that its program has closed since is still news.
    pub fn resume(&mut self, key: Key, when: &[Part]) {
        for (p, t) in when.iter().zip(&mut self.follow(key, when).triggers) {
            if p.kind == "program" && matches!(p.is.as_str(), "closes" | "leaves") {
                t.is = Some(false);
            }
        }
    }

    pub fn forget(&mut self, key: Key) {
        self.all.remove(&key);
    }

    fn follow(&mut self, key: Key, when: &[Part]) -> &mut Followed {
        let f = self.all.entry(key).or_default();
        if f.when != when {
            f.when = when.to_vec();
            f.triggers = when.iter().map(|_| Trigger::default()).collect();
            f.none = None;
        }
        f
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
        self.listen(now);
    }

    fn listen(&mut self, now: &Now) {
        self.heard = Heard::default();
        let slept = self.time.is_some_and(|t| (now.time - t).num_seconds() > SLEPT_S);
        if self.quiet_until.is_none() || slept {
            self.quiet_until = Some(now.ms + QUIET_MS);
        }
        let Some(s) = now.sound else { return };
        let same = |a: &Sound| a.outputs == s.outputs && a.inputs == s.inputs && defaults(a) == defaults(s);
        if self.sound.as_ref().is_some_and(same) {
            self.other = None;
            return;
        }
        if self.sound.is_some() {
            match &self.other {
                Some((o, since)) if same(o) => {
                    if now.ms < since + SOUND_MS {
                        return;
                    }
                }
                _ => {
                    self.other = Some((s.clone(), now.ms));
                    return;
                }
            }
        }
        self.other = None;
        let Some(was) = self.sound.replace(s.clone()).filter(|_| self.quiet_until.is_some_and(|t| now.ms >= t)) else { return };
        let not_in = |a: &[String], b: &[String]| a.iter().filter(|n| !b.contains(n)).cloned().collect::<Vec<_>>();
        self.heard = Heard {
            came: [not_in(&s.outputs, &was.outputs), not_in(&s.inputs, &was.inputs)],
            went: [not_in(&was.outputs, &s.outputs), not_in(&was.inputs, &s.inputs)],
            now: Default::default(),
        };
        for ((to, new), old) in self.heard.now.iter_mut().zip(defaults(s)).zip(defaults(&was)) {
            // (while there is none, as between two devices, nothing has changed yet)
            if new != old {
                *to = new.clone();
            }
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
                let back = p.is == "back";
                let long = self.idle? >= p.number.unwrap_or(10.0).max(1.0) as u64;
                // (somebody who watches a movie is not away, and a touch of the mouse on a locked PC is not being back)
                let away = match was {
                    Some(was) if was != back => long || self.locked == Some(true),
                    _ => long && self.full != Some(true),
                };
                Some(away != back)
            }
            "device" => {
                let d = (now.device)(&p.id)?;
                let mut than = p.number;
                if let (Some(true), Some(n)) = (was, than) {
                    // (a number that wavers does not get there every time)
                    let slack = (n.abs() * 0.005).clamp(0.1, 5.0);
                    than = Some(if p.is == "above" { n - slack } else { n + slack });
                }
                device_is(&d, &p.is, than)
            }
            _ => None,
        }
    }

    /// Whether one of the things that only happen, and are not so afterwards, just did.
    fn happens(&self, p: &Part, now: &Now, last: NaiveDateTime, t: &mut Trigger) -> bool {
        let one_of = |all: &[String]| if p.id.is_empty() { !all.is_empty() } else { all.contains(&p.id) };
        match p.kind.as_str() {
            "signin" => now.signed_in,
            "time" => passed(&p.from, last, now.time),
            "outdev" | "indev" => {
                let i = (p.kind == "indev") as usize;
                one_of(if p.is == "out" { &self.heard.went[i] } else { &self.heard.came[i] })
            }
            "defout" | "defin" => {
                let i = 2 * (p.kind == "defin") as usize + (p.is == "calls") as usize;
                self.heard.now[i].as_ref().is_some_and(|n| p.id.is_empty() || *n == p.id)
            }
            "device" if p.is == "rings" => {
                let d = (now.device)(&p.id).filter(|d| d.available);
                let said = d.as_ref().and_then(|d| d.state.clone());
                let new = said.is_some() && t.said.is_some() && t.said != said && d.is_some_and(|d| d.age.is_some_and(|a| a < JUST_NOW));
                t.said = said.or(t.said.take());
                new
            }
            _ => false,
        }
    }

    /// Whether what a trigger waits for is so now. None: not known, or it is only a moment.
    fn lasts(&self, p: &Part, now: &Now, is: Option<bool>) -> Option<bool> {
        match p.kind.as_str() {
            "outdev" | "indev" | "defout" | "defin" if p.lasts() => self.one(p, 0, now),
            _ => is,
        }
    }

    /// The triggers that go off now, by their number.
    pub fn look(&mut self, all: &[Watch], now: &Now) -> Vec<(Key, u32)> {
        self.view(now);
        self.all.retain(|key, _| all.iter().any(|a| a.0 == *key));
        // (a clock that was set back, as in autumn, does not make things happen twice)
        let last = self.time.filter(|t| *t <= now.time + Duration::hours(2)).unwrap_or(now.time);
        let mut out = vec![];
        for (key, join, when) in all {
            let mut triggers = std::mem::take(&mut self.follow(*key, when).triggers);
            let mut off = vec![];
            for (p, t) in when.iter().zip(&mut triggers).filter(|(p, _)| !p.off) {
                let is = self.is(p, now, t.is);
                // (what is so already when it is first looked at does not begin)
                let begins = is.is_some_and(|is| t.is.replace(is) == Some(false) && is);
                if self.happens(p, now, last, t) || begins {
                    off.push(p.no);
                }
            }
            let so = |but: u32| when.iter().zip(&triggers).filter(move |(p, _)| !p.off && p.no != but).map(|(p, t)| self.lasts(p, now, t.is));
            match join {
                Join::Any => {}
                Join::All => off = off.into_iter().find(|no| so(*no).all(|is| is == Some(true))).into_iter().collect(),
                Join::None => {
                    // (what is only a moment is over at once)
                    let known: Vec<bool> = so(0).zip(when.iter().filter(|p| !p.off)).filter_map(|(is, p)| if p.lasts() { is } else { Some(false) }).collect();
                    let all = when.iter().filter(|p| !p.off).count();
                    let none = if known.contains(&true) { Some(false) } else { (known.len() == all).then_some(true) };
                    let was = self.follow(*key, when).none;
                    off = if (was, none) == (Some(false), Some(true)) { when.iter().find(|p| !p.off).map(|p| p.no).into_iter().collect() } else { vec![] };
                    self.follow(*key, when).none = none.or(was);
                }
            }
            out.extend(off.into_iter().map(|no| (*key, no)));
            self.follow(*key, when).triggers = triggers;
        }
        self.time = Some(last.max(now.time));
        out
    }

    /// Whether what this trigger waits for is so now. None: not known, or it is only a moment.
    pub fn so(&self, p: &Part, now: &Now) -> Option<bool> {
        self.lasts(p, now, self.is(p, now, None))
    }

    /// Whether what started this automation is over. What is not known, or was only a moment, is not.
    pub fn is_over(&self, key: Key, join: Join, by: u32, now: &Now) -> bool {
        let Some(f) = self.all.get(&key) else { return false };
        let mut so = f.when.iter().zip(&f.triggers).filter(|(p, _)| !p.off && (join != Join::Any || p.no == by)).map(|(p, t)| self.lasts(p, now, t.is));
        match join {
            Join::None => so.any(|is| is == Some(true)),
            _ => so.any(|is| is == Some(false)),
        }
    }

    /// Whether all of these conditions are met. What is not known is not. `by`: the trigger that started it.
    pub fn met(&self, ifs: &[Part], by: u32, now: &Now) -> bool {
        self.stops(ifs, by, now).is_none()
    }

    /// The first of these conditions that is not met.
    pub fn stops(&self, ifs: &[Part], by: u32, now: &Now) -> Option<u32> {
        ifs.iter().filter(|p| !p.off).find(|p| self.one(p, by, now) != Some(true)).map(|p| p.no)
    }

    fn one(&self, p: &Part, by: u32, now: &Now) -> Option<bool> {
        let full = self.full.unwrap_or(false);
        let any = || {
            let all: Vec<_> = p.ifs.iter().filter(|p| !p.off).map(|p| self.one(p, by, now)).collect();
            match all.contains(&Some(true)) {
                true => Some(true),
                false if all.contains(&None) => None,
                false => Some(false),
            }
        };
        match p.kind.as_str() {
            "any" => any(),
            "not" => any().map(|a| !a),
            "trigger" => Some(p.by == by && by != 0),
            "time" => Some(between(now.time.time(), &p.from, &p.to)),
            "days" => Some(p.days.contains(&(now.time.weekday().num_days_from_monday() as u8))),
            "outdev" | "indev" => {
                let s = now.sound?;
                let all = if p.kind == "outdev" { &s.outputs } else { &s.inputs };
                let there = if p.id.is_empty() { !all.is_empty() } else { all.contains(&p.id) };
                Some(there == (p.is != "out"))
            }
            "defout" | "defin" => {
                let i = 2 * (p.kind == "defin") as usize + (p.is == "calls") as usize;
                Some(defaults(now.sound?)[i].as_ref() == Some(&p.id))
            }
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
            Pc {
                f: Follow::default(),
                ms: 1000,
                time: at("2026-12-25 12:00:00"),
                locked: false,
                idle: 0,
                full: false,
                front: None,
                programs: Some(vec![]),
                sound: Sound::default(),
                signed_in: false,
                device: RefCell::new(None),
            }
        }

        fn look_with<T>(&mut self, what: impl FnOnce(&mut Follow, &Now) -> T) -> T {
            let device = |_: &str| self.device.borrow().clone();
            let programs = self.programs.as_deref().map(|p| (self.front, p));
            let now = Now {
                time: self.time,
                ms: self.ms,
                locked: Some(self.locked),
                idle: Some(self.idle),
                full: Some(self.full),
                programs,
                sound: Some(&self.sound),
                signed_in: self.signed_in,
                device: &device,
            };
            what(&mut self.f, &now)
        }

        /// The numbers of the triggers that go off.
        fn look(&mut self, when: &[Part]) -> Vec<u32> {
            self.look_with(|f, now| f.look(&[((1, 0), Join::Any, when)], now)).into_iter().map(|n| n.1).collect()
        }

        /// The same in the next `s` seconds.
        fn wait(&mut self, when: &[Part], s: u64) -> Vec<u32> {
            let mut out = vec![];
            for _ in 0..s {
                self.ms += 1000;
                self.time += Duration::seconds(1);
                out.extend(self.look(when));
            }
            out
        }

        fn met(&mut self, ifs: &[Part], by: u32) -> bool {
            self.look_with(|f, now| f.met(ifs, by, now))
        }
    }

    fn p(kind: &str, id: &str, is: &str) -> Part {
        Part { no: 1, kind: kind.into(), id: id.into(), is: is.into(), ..Default::default() }
    }

    fn two(a: Part, b: Part) -> [Part; 2] {
        [a, Part { no: 2, ..b }]
    }

    const NONE: [u32; 0] = [];

    #[test]
    fn what_started_it_is_over() {
        let mut pc = Pc::new();
        let when = two(p("locked", "", "on"), p("time", "", ""));
        let over = |pc: &mut Pc, join, by| {
            pc.look_with(|f, now| {
                f.look(&[((1, 0), join, &when)], now);
                f.is_over((1, 0), join, by, now)
            })
        };
        pc.locked = true;
        assert!(!over(&mut pc, Join::Any, 1) && !over(&mut pc, Join::All, 1) && over(&mut pc, Join::None, 1));
        pc.locked = false;
        assert!(over(&mut pc, Join::Any, 1) && over(&mut pc, Join::All, 2));
        // a time of day is only a moment
        assert!(!over(&mut pc, Join::Any, 2));
        // one that is not known has not ended
        assert!(!pc.look_with(|f, now| f.is_over((9, 0), Join::Any, 1, now)));
    }

    #[test]
    fn joined_triggers() {
        let mut pc = Pc::new();
        let when = two(p("locked", "", "on"), p("program", "Game", "running"));
        let look = |pc: &mut Pc, join, s: u64| {
            let mut out = vec![];
            for _ in 0..s {
                pc.ms += 1000;
                pc.time += Duration::seconds(1);
                out.extend(pc.look_with(|f, now| f.look(&[((join as u32, 0), join, &when)], now)).into_iter().map(|n| n.1));
            }
            out
        };
        let run = |pc: &mut Pc, on: bool| pc.programs = Some(if on { vec!["Game".into()] } else { vec![] });
        // all of them: at the moment the last one is so
        assert_eq!(look(&mut pc, Join::All, 2), NONE);
        pc.locked = true;
        assert_eq!(look(&mut pc, Join::All, 5), NONE);
        run(&mut pc, true);
        assert_eq!(look(&mut pc, Join::All, 5), [2]);
        pc.locked = false;
        assert_eq!(look(&mut pc, Join::All, 5), NONE);
        pc.locked = true;
        assert_eq!(look(&mut pc, Join::All, 5), [1]);
        // none of them: at the moment the last one is over, and not at the start
        assert_eq!(look(&mut pc, Join::None, 2), NONE);
        pc.locked = false;
        assert_eq!(look(&mut pc, Join::None, 5), NONE);
        run(&mut pc, false);
        assert_eq!(look(&mut pc, Join::None, 6), [1]);
        assert_eq!(look(&mut pc, Join::None, 6), NONE);
    }

    #[test]
    fn a_moment_among_joined_triggers() {
        let mut pc = Pc::new();
        let when = two(p("locked", "", "on"), Part { from: "12:00".into(), ..p("time", "", "") });
        pc.time = at("2026-12-25 11:59:55");
        pc.locked = true;
        let mut out = vec![];
        for _ in 0..10 {
            pc.ms += 1000;
            pc.time += Duration::seconds(1);
            out.extend(pc.look_with(|f, now| f.look(&[((1, 0), Join::All, &when)], now)).into_iter().map(|n| n.1));
        }
        // at that time, if the other one is so
        assert_eq!(out, [2]);
        // (and not later, when that one begins)
        pc.locked = false;
        pc.look_with(|f, now| f.look(&[((1, 0), Join::All, &when)], now));
        pc.locked = true;
        assert!(pc.look_with(|f, now| f.look(&[((1, 0), Join::All, &when)], now)).is_empty());
        let r = crate::core::auto::Rule { when: when.to_vec(), ..Default::default() };
        assert!(r.can_join(Join::All) && r.can_join(Join::None));
        let both = crate::core::auto::Rule { when: two(p("signin", "", ""), p("time", "", "")).to_vec(), ..Default::default() };
        assert!(!both.can_join(Join::All) && !both.can_join(Join::None));
    }

    #[test]
    fn a_program_from_start_to_end() {
        let mut pc = Pc::new();
        let r = two(p("program", "Game", "running"), p("program", "Game", "closes"));
        pc.programs = None;
        assert_eq!(pc.wait(&r, 2), NONE);
        // it runs already
        pc.programs = Some(vec!["Game".into()]);
        assert_eq!(pc.wait(&r, 2), NONE);
        pc.programs = Some(vec![]);
        assert_eq!(pc.wait(&r, 5), [2]);
        pc.programs = Some(vec!["Game".into()]);
        assert_eq!(pc.wait(&r, 2), [1]);
        // for a moment it has no window
        pc.programs = Some(vec![]);
        assert_eq!(pc.wait(&r, 2), NONE);
        pc.programs = Some(vec!["Game".into()]);
        assert_eq!(pc.wait(&r, 5), NONE);
        // the same trigger is off
        let mut r = r;
        r[1].off = true;
        pc.wait(&r, 1);
        pc.programs = Some(vec![]);
        assert_eq!(pc.wait(&r, 5), NONE);
    }

    #[test]
    fn a_program_in_front() {
        let mut pc = Pc::new();
        let r = two(p("program", "Game", "front"), p("program", "Game", "leaves"));
        pc.wait(&r, 1);
        pc.front = Some("Game");
        assert_eq!(pc.wait(&r, 1), [1]);
        // the lock screen is no other program
        (pc.locked, pc.front) = (true, None);
        assert_eq!(pc.wait(&r, 60), NONE);
        (pc.locked, pc.front) = (false, Some("Game"));
        assert_eq!(pc.wait(&r, 2), NONE);
        pc.front = Some("Browser");
        assert_eq!(pc.wait(&r, 3), [2]);
    }

    #[test]
    fn locked_away_and_a_movie() {
        let mut pc = Pc::new();
        let lock = two(p("locked", "", "on"), p("locked", "", "off"));
        let long = |is: &str| Part { number: Some(10.0), ..p("idle", "", is) };
        let away = two(long(""), long("back"));
        pc.look(&lock);
        pc.locked = true;
        assert_eq!(pc.wait(&lock, 1), [1]);
        pc.locked = false;
        assert_eq!(pc.wait(&lock, 1), [2]);
        let mut pc = Pc::new();
        pc.full = true;
        pc.wait(&away, 5);
        pc.idle = 60;
        assert_eq!(pc.wait(&away, 5), NONE);
        pc.full = false;
        assert_eq!(pc.wait(&away, 5), [1]);
        // the mouse moves on the lock screen
        (pc.locked, pc.idle) = (true, 0);
        assert_eq!(pc.wait(&away, 5), NONE);
        pc.locked = false;
        assert_eq!(pc.wait(&away, 1), [2]);
    }

    #[test]
    fn full_screen_counts_after_a_while() {
        let mut pc = Pc::new();
        let r = two(p("full", "", "on"), p("full", "", "off"));
        pc.look(&r);
        pc.full = true;
        assert_eq!(pc.wait(&r, 2), NONE);
        assert_eq!(pc.wait(&r, 3), [1]);
        (pc.full, pc.locked) = (false, true);
        assert_eq!(pc.wait(&r, 20), NONE);
        pc.locked = false;
        assert_eq!(pc.wait(&r, 5), [2]);
    }

    #[test]
    fn a_time_of_day() {
        let mut pc = Pc::new();
        let r = [Part { from: "00:00".into(), ..p("time", "", "") }];
        pc.time = at("2026-12-25 23:59:55");
        assert_eq!(pc.look(&r), NONE);
        assert_eq!(pc.wait(&r, 100), [1]);
        // asleep at that time: a minute late is fine, an hour is not
        for (woken, n) in [("2026-12-27 00:01:00", 1), ("2026-12-28 01:00:00", 0)] {
            pc.time = at(woken);
            assert_eq!(pc.look(&r).len(), n, "{woken}");
        }
        // the clock is set back an hour
        let r = [Part { from: "01:30".into(), ..p("time", "", "") }];
        pc.time = at("2026-12-28 01:29:59");
        pc.f = Follow::default();
        pc.look(&r);
        assert_eq!(pc.wait(&r, 3), [1]);
        pc.time = at("2026-12-28 01:29:59") - Duration::minutes(20);
        assert_eq!(pc.wait(&r, 1300), NONE);
    }

    #[test]
    fn sound_devices() {
        let mut pc = Pc::new();
        let r = [
            p("outdev", "", "in"),
            Part { no: 2, ..p("outdev", "Headset", "out") },
            Part { no: 3, ..p("indev", "", "in") },
            Part { no: 4, ..p("defout", "", "sound") },
            Part { no: 5, ..p("defout", "Headset", "calls") },
        ];
        let set = |pc: &mut Pc, all: &[&str], now: &str| {
            pc.sound.outputs = all.iter().map(|n| n.to_string()).collect();
            pc.sound.output = Some(now.into());
        };
        set(&mut pc, &["Speakers"], "Speakers");
        pc.look(&r);
        // (one that comes right after the start was there already)
        set(&mut pc, &["Speakers", "Monitor"], "Speakers");
        assert_eq!(pc.wait(&r, 15), NONE);
        set(&mut pc, &["Speakers", "Monitor", "Headset"], "Headset");
        assert_eq!(pc.wait(&r, 1), NONE);
        assert_eq!(pc.wait(&r, 5), [1, 4]);
        pc.sound.output_calls = Some("Headset".into());
        assert_eq!(pc.wait(&r, 5), [5]);
        pc.sound.inputs.push("Webcam".into());
        assert_eq!(pc.wait(&r, 5), [3]);
        // gone for a moment only
        set(&mut pc, &["Speakers", "Monitor"], "Headset");
        assert_eq!(pc.wait(&r, 1), NONE);
        set(&mut pc, &["Speakers", "Monitor", "Headset"], "Headset");
        assert_eq!(pc.wait(&r, 5), NONE);
        // the PC sleeps, and they come back one by one
        pc.time += Duration::hours(3);
        set(&mut pc, &["Speakers"], "Speakers");
        assert_eq!(pc.wait(&r, 3), NONE);
        set(&mut pc, &["Speakers", "Headset"], "Headset");
        assert_eq!(pc.wait(&r, 15), NONE);
        set(&mut pc, &["Speakers"], "Speakers");
        assert_eq!(pc.wait(&r, 5), [2, 4]);
        assert!(pc.met(&[p("outdev", "Headset", "out"), p("indev", "", "in"), p("defout", "Speakers", "sound")], 0));
        assert!(!pc.met(&[p("defout", "Speakers", "calls")], 0));
    }

    #[test]
    fn conditions() {
        let mut pc = Pc::new();
        pc.look(&[]);
        // it is Friday, twelve o'clock
        let friday = Part { days: vec![4], ..p("days", "", "") };
        let evening = Part { from: "18:00".into(), to: "23:00".into(), ..p("time", "", "") };
        let block = |kind: &str, ifs: &[&Part]| Part { ifs: ifs.iter().map(|p| (*p).clone()).collect(), ..p(kind, "", "") };
        assert!(pc.met(&[], 0) && pc.met(&[friday.clone()], 0) && !pc.met(&[friday.clone(), evening.clone()], 0));
        assert!(pc.met(&[friday.clone(), Part { off: true, ..evening.clone() }], 0));
        assert!(pc.met(&[block("any", &[&friday, &evening])], 0) && !pc.met(&[block("not", &[&friday, &evening])], 0));
        assert!(pc.met(&[block("not", &[&evening])], 0));
        assert!(pc.met(&[p("pc", "", "used"), p("program", "A", "not_running")], 0));
        assert!(pc.met(&[Part { by: 3, ..p("trigger", "", "") }], 3) && !pc.met(&[Part { by: 3, ..p("trigger", "", "") }], 4));
        // what is not known is not met, whichever way it is asked
        pc.programs = None;
        pc.look(&[]);
        let runs = p("program", "A", "running");
        assert!(!pc.met(&[runs.clone()], 0) && !pc.met(&[block("not", &[&runs])], 0));
    }

    #[test]
    fn devices_and_a_connection_that_breaks_off() {
        let mut pc = Pc::new();
        let r = [Part { number: Some(75.0), ..p("device", "t", "above") }];
        let says = |v: &str| Some(Device { kind: "sensor".into(), available: true, text: Some(v.into()), ..Default::default() });
        assert_eq!(pc.look(&r), NONE);
        for (v, n) in [("80", 0), ("70", 0), ("75.2", 1), ("74.9", 0), ("75.2", 0), ("", 0), ("74", 0), ("76", 1)] {
            *pc.device.borrow_mut() = says(v);
            assert_eq!(pc.wait(&r, 1).len(), n, "{v}");
        }
        let r = [p("device", "b", "rings")];
        let rang = |at: &str, age: f64| Some(Device { kind: "event".into(), available: true, state: Some(at.into()), age: Some(age), ..Default::default() });
        for (d, n) in [(rang("1", 1.0), 0), (rang("2", 1.0), 1), (rang("2", 5.0), 0), (None, 0), (rang("3", 900.0), 0), (rang("4", 0.0), 1)] {
            *pc.device.borrow_mut() = d;
            assert_eq!(pc.wait(&r, 1).len(), n);
        }
    }

    #[test]
    fn after_a_restart_of_the_app() {
        let mut pc = Pc::new();
        let r = two(p("program", "Game", "running"), p("program", "Game", "closes"));
        pc.f.resume((1, 0), &r);
        pc.programs = None;
        assert_eq!(pc.wait(&r, 3), NONE);
        pc.programs = Some(vec!["Game".into()]);
        assert_eq!(pc.wait(&r, 3), NONE);
        pc.programs = Some(vec![]);
        assert_eq!(pc.wait(&r, 5), [2]);
        // it closed while the app was not there
        let mut pc = Pc::new();
        pc.f.resume((1, 0), &r);
        assert_eq!(pc.wait(&r, 1), [2]);
    }
}
