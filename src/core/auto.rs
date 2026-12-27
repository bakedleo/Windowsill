//! Automations that somebody builds in Settings: triggers, conditions, and actions one after another, some of
//! which hold others. What can be chosen for each of them is in choose.rs, following what happens in follow.rs,
//! going through the actions in run.rs, and remembering how things were in keep.rs.

use crate::core::button::Step;
use crate::core::picture::{Levels, Way};
use serde::{Deserialize, Serialize};

pub const MOST_RULES: usize = 200;
/// In one automation, wherever they are.
pub const MOST_PARTS: usize = 200;
/// So many lists inside of each other.
pub const DEEPEST: usize = 6;
pub const MOST_OPTIONS: usize = 20;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "Stored")]
pub struct Rule {
    /// Never given out twice.
    pub id: u32,
    pub name: String,
    /// The name of its group. Empty: none.
    pub group: String,
    pub on: bool,
    /// What starts it, and how these belong together.
    pub when: Vec<Part>,
    #[serde(skip_serializing_if = "is_any")]
    pub join: Join,
    /// All of them have to be so when it starts.
    pub ifs: Vec<Part>,
    pub then: Vec<Part>,
    pub again: Again,
    /// Where its triggers meet on the Patch Bay, and where its splitter is, if somebody has moved them.
    #[serde(skip_serializing_if = "is_usual")]
    pub knots: [Option<(f32, f32)>; 2],
}

/// How several triggers belong together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Join {
    /// OR: each of them starts it.
    #[default]
    Any,
    /// AND: it starts at the moment all of them are so.
    All,
    /// NOR: it starts at the moment none of them is so any more.
    None,
}

impl Join {
    pub const ALL: [Join; 3] = [Join::Any, Join::All, Join::None];

    /// On the box where their cables meet.
    pub fn word(self) -> &'static str {
        match self {
            Join::Any => "OR",
            Join::All => "AND",
            Join::None => "NOR",
        }
    }
}

/// What happens when it is triggered while it still runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Again {
    #[default]
    StartOver,
    Ignore,
    Wait,
}

impl Again {
    pub const ALL: [Again; 3] = [Again::StartOver, Again::Ignore, Again::Wait];
}

/// A group in the list of automations.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Group {
    pub name: String,
    pub shut: bool,
}

/// A trigger, a condition or an action. What of it counts depends on the kind.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Part {
    /// Its number in the automation.
    pub no: u32,
    pub kind: String,
    /// It is left out.
    #[serde(skip_serializing_if = "is_false")]
    pub off: bool,
    /// The card it is on the Patch Bay: those with the same number are one. 0: not numbered yet.
    #[serde(skip_serializing_if = "is_zero")]
    pub card: u32,
    /// The name somebody gave that card. Empty: it says what it is.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub called: String,
    /// A device, a monitor (empty: all of them), a camera, a button. A program and a sound device by name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// What it was called when it was chosen.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// "running", "above", "brightness", ...
    #[serde(skip_serializing_if = "String::is_empty")]
    pub is: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<f64>,
    /// "22:30"
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
    /// 0: Monday.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<u8>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The number of a preset, so that it may be renamed; 0: Standard. None: `levels`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub levels: Option<Levels>,
    /// The number of the trigger that has to have started it. 0: not chosen.
    #[serde(skip_serializing_if = "is_zero")]
    pub by: u32,
    /// Of a wait: it ends, and with it what comes after it, once what the trigger waited for is no longer so.
    #[serde(skip_serializing_if = "is_false")]
    pub ends: bool,
    /// What is to be remembered.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub what: Vec<Thing>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub when: Vec<Part>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ifs: Vec<Part>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub then: Vec<Part>,
    #[serde(rename = "else", skip_serializing_if = "Vec::is_empty")]
    pub other: Vec<Part>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Opt>,
}

/// One of those to choose between: the first one whose conditions are met.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Opt {
    pub ifs: Vec<Part>,
    pub then: Vec<Part>,
}

/// Something whose state can be remembered.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Thing {
    /// "volume", "nvidia:MONITOR", "device:light.desk"
    pub key: String,
    pub name: String,
}

fn is_false(b: &bool) -> bool {
    !b
}

fn is_usual(k: &[Option<(f32, f32)>; 2]) -> bool {
    k.iter().all(Option::is_none)
}

fn is_any(j: &Join) -> bool {
    *j == Join::Any
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// What can be in a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    When,
    Ifs,
    Do,
}

/// The lists of an automation and of the parts that hold others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    When,
    Ifs,
    Then,
    Other,
    OptIfs(usize),
    OptThen(usize),
}

impl Slot {
    pub fn section(self) -> Section {
        match self {
            Slot::When => Section::When,
            Slot::Ifs | Slot::OptIfs(_) => Section::Ifs,
            _ => Section::Do,
        }
    }

    pub fn number(self) -> i32 {
        match self {
            Slot::When => 0,
            Slot::Ifs => 1,
            Slot::Then => 2,
            Slot::Other => 3,
            Slot::OptIfs(i) => 10 + 2 * i as i32,
            Slot::OptThen(i) => 11 + 2 * i as i32,
        }
    }

    pub fn of(number: i32) -> Slot {
        match number {
            0 => Slot::When,
            1 => Slot::Ifs,
            3 => Slot::Other,
            n if n >= 10 && n % 2 == 0 => Slot::OptIfs((n as usize - 10) / 2),
            n if n >= 10 => Slot::OptThen((n as usize - 11) / 2),
            _ => Slot::Then,
        }
    }
}

/// A list: of the part with this number, or with 0 of the automation itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub of: u32,
    pub slot: Slot,
}

impl Part {
    pub fn way(&self) -> Option<Way> {
        Way::read(&self.kind)
    }

    /// Whether what this trigger waits for is so for a while. (A time of day is only a moment.)
    pub fn lasts(&self) -> bool {
        match self.kind.as_str() {
            "time" | "signin" => false,
            "device" => self.is != "rings",
            "defout" | "defin" => !self.id.is_empty(),
            _ => true,
        }
    }

    /// How long a wait is.
    pub fn ms(&self) -> u64 {
        let unit = match self.is.as_str() {
            "minutes" => 60_000.0,
            "hours" => 3_600_000.0,
            _ => 1000.0,
        };
        (self.number.unwrap_or(1.0).clamp(0.0, 999.0) * unit) as u64
    }

    /// What a home device is told, as a step of a button.
    pub fn step(&self) -> Step {
        Step { device: self.id.clone(), does: self.is.clone(), value: self.number, name: self.name.clone(), ..Default::default() }
    }

    /// The lists it has, in the order they are shown.
    pub fn slots(&self) -> Vec<Slot> {
        match self.kind.as_str() {
            "any" | "not" | "only" => vec![Slot::Ifs],
            // (it waits only if these are met)
            "wait" if !self.ifs.is_empty() => vec![Slot::Ifs],
            "same" => (0..self.options.len()).map(Slot::OptThen).collect(),
            "if" => vec![Slot::Ifs, Slot::Then, Slot::Other],
            "choose" => (0..self.options.len()).flat_map(|i| [Slot::OptIfs(i), Slot::OptThen(i)]).chain([Slot::Other]).collect(),
            "repeat" if self.is == "times" => vec![Slot::Then],
            "repeat" => vec![Slot::Ifs, Slot::Then],
            "await" => vec![Slot::When],
            _ => vec![],
        }
    }

    pub fn list(&self, slot: Slot) -> Option<&Vec<Part>> {
        Some(match slot {
            Slot::When => &self.when,
            Slot::Ifs => &self.ifs,
            Slot::Then => &self.then,
            Slot::Other => &self.other,
            Slot::OptIfs(i) => &self.options.get(i)?.ifs,
            Slot::OptThen(i) => &self.options.get(i)?.then,
        })
    }

    pub fn list_mut(&mut self, slot: Slot) -> Option<&mut Vec<Part>> {
        Some(match slot {
            Slot::When => &mut self.when,
            Slot::Ifs => &mut self.ifs,
            Slot::Then => &mut self.then,
            Slot::Other => &mut self.other,
            Slot::OptIfs(i) => &mut self.options.get_mut(i)?.ifs,
            Slot::OptThen(i) => &mut self.options.get_mut(i)?.then,
        })
    }

    /// It, and all in it.
    pub fn each<'a>(&'a self, what: &mut dyn FnMut(&'a Part)) {
        what(self);
        for s in self.slots() {
            self.list(s).into_iter().flatten().for_each(|p| p.each(what));
        }
    }

    fn each_mut(&mut self, what: &mut dyn FnMut(&mut Part)) {
        what(self);
        for s in self.slots() {
            self.list_mut(s).into_iter().flatten().for_each(|p| p.each_mut(what));
        }
    }

    pub fn holds(&self, no: u32) -> bool {
        let mut found = false;
        self.each(&mut |p| found |= p.no == no);
        found
    }

    /// How many lists are inside of each other in it.
    fn depth(&self) -> usize {
        let slots = self.slots();
        slots.iter().filter_map(|s| self.list(*s)).map(|l| 1 + l.iter().map(Part::depth).max().unwrap_or(0)).max().unwrap_or(0)
    }
}

fn find_in(list: &mut [Part], no: u32) -> Option<&mut Part> {
    let p = list.iter_mut().find(|p| p.holds(no))?;
    if p.no == no {
        return Some(p);
    }
    let slot = p.slots().into_iter().find(|s| p.list(*s).is_some_and(|l| l.iter().any(|p| p.holds(no))))?;
    find_in(p.list_mut(slot)?, no)
}

const TOP: [Slot; 3] = [Slot::When, Slot::Ifs, Slot::Then];

impl Rule {
    pub fn title(&self) -> &str {
        match self.name.trim() {
            "" => "Automation",
            name => name,
        }
    }

    /// Whether its triggers can belong together like this. All of them can only be so at once if at most one is a
    /// moment, and with moments alone there is nothing to be over.
    pub fn can_join(&self, j: Join) -> bool {
        let all: Vec<&Part> = self.when.iter().filter(|p| !p.off).collect();
        let moments = all.iter().filter(|p| !p.lasts()).count();
        match j {
            Join::Any => true,
            Join::All => moments <= 1,
            Join::None => moments < all.len() || all.is_empty(),
        }
    }

    /// How they belong together. (With one there is nothing to join.)
    pub fn joined(&self) -> Join {
        if self.when.iter().filter(|p| !p.off).count() < 2 {
            Join::Any
        } else {
            self.join
        }
    }

    /// What of it matters when it runs: without any names.
    pub fn bare(&self) -> Rule {
        let mut r = Rule { name: String::new(), group: String::new(), knots: [None; 2], ..self.clone() };
        for p in r.when.iter_mut().chain(&mut r.ifs).chain(&mut r.then) {
            p.each_mut(&mut |p| (p.card, p.called) = (0, String::new()));
        }
        r
    }

    /// Makes its actions go at the same time, each in a branch of its own, and leaves what comes before the first where it
    /// is. Each is still done when it was before: the waits it came after are in its branch too.
    pub fn part_ways(&mut self) {
        if self.then.last().is_some_and(|p| p.kind == "same" && !p.off) {
            return;
        }
        let is_step = |p: &Part| matches!(p.kind.as_str(), "wait" | "await" | "only");
        let first = self.then.iter().position(|p| !is_step(p)).unwrap_or(self.then.len());
        let rest = self.then.split_off(first);
        let mut ways: Vec<Vec<Part>> = vec![];
        if rest.iter().any(|p| matches!(p.kind.as_str(), "if" | "choose" | "repeat" | "same" | "stop")) {
            // (when that is done is known only once it runs)
            ways.push(rest);
        } else {
            let mut before: Vec<Part> = vec![];
            for p in rest {
                if is_step(&p) {
                    before.push(p);
                    continue;
                }
                ways.push(before.iter().cloned().chain([p]).collect());
                // (there is each of them only once)
                before.iter_mut().for_each(|p| p.each_mut(&mut |p| p.no = 0));
            }
        }
        let options = ways.into_iter().map(|then| Opt { ifs: vec![], then }).collect();
        self.then.push(Part { kind: "same".into(), options, ..Default::default() });
        self.number();
    }

    /// Takes out what has nothing left in it: conditions without any, and branches in which nothing is done.
    pub fn tidy(&mut self) {
        fn does(p: &Part) -> bool {
            !matches!(p.kind.as_str(), "wait" | "await" | "only")
        }
        self.then.retain(|p| p.kind != "only" || !p.ifs.is_empty());
        for i in (0..self.then.len()).rev() {
            if self.then[i].kind != "same" {
                continue;
            }
            let all = &mut self.then[i].options;
            all.iter_mut().for_each(|o| o.then.retain(|p| p.kind != "only" || !p.ifs.is_empty()));
            all.retain(|o| o.then.iter().any(does));
            if all.len() < 2 {
                let rest: Vec<Part> = std::mem::take(all).into_iter().flat_map(|o| o.then).collect();
                self.then.splice(i..=i, rest);
            }
        }
    }

    /// For one that is new or was copied.
    pub fn is_empty(&self) -> bool {
        self.when.is_empty() && self.ifs.is_empty() && self.then.is_empty()
    }

    pub fn list(&self, place: Place) -> Option<&Vec<Part>> {
        match (place.of, place.slot) {
            (0, Slot::When) => Some(&self.when),
            (0, Slot::Ifs) => Some(&self.ifs),
            (0, Slot::Then) => Some(&self.then),
            (0, _) => None,
            (of, slot) => self.part(of)?.list(slot),
        }
    }

    pub fn list_mut(&mut self, place: Place) -> Option<&mut Vec<Part>> {
        match (place.of, place.slot) {
            (0, Slot::When) => Some(&mut self.when),
            (0, Slot::Ifs) => Some(&mut self.ifs),
            (0, Slot::Then) => Some(&mut self.then),
            (0, _) => None,
            (of, slot) => self.part_mut(of)?.list_mut(slot),
        }
    }

    pub fn each<'a>(&'a self, what: &mut dyn FnMut(&'a Part)) {
        self.when.iter().chain(&self.ifs).chain(&self.then).for_each(|p| p.each(what));
    }

    pub fn part(&self, no: u32) -> Option<&Part> {
        let mut found = None;
        self.each(&mut |p| {
            if p.no == no {
                found = Some(p);
            }
        });
        found
    }

    pub fn part_mut(&mut self, no: u32) -> Option<&mut Part> {
        let slot = TOP.into_iter().find(|s| self.list(Place { of: 0, slot: *s }).is_some_and(|l| l.iter().any(|p| p.holds(no))))?;
        find_in(self.list_mut(Place { of: 0, slot })?, no)
    }

    /// The list a part is in, and where there.
    pub fn place(&self, no: u32) -> Option<(Place, usize)> {
        let at = |place: Place| Some((place, self.list(place)?.iter().position(|p| p.no == no)?));
        if let Some(found) = TOP.into_iter().find_map(|slot| at(Place { of: 0, slot })) {
            return Some(found);
        }
        let mut found = None;
        self.each(&mut |p| found = found.or_else(|| p.slots().into_iter().find_map(|slot| at(Place { of: p.no, slot }))));
        found
    }

    /// The parts it is in, the innermost first.
    pub fn around(&self, no: u32) -> Vec<u32> {
        let mut out = vec![];
        let mut at = no;
        while let Some((place, _)) = self.place(at).filter(|p| p.0.of != 0) {
            out.push(place.of);
            at = place.of;
        }
        out
    }

    pub fn count(&self) -> usize {
        let mut n = 0;
        self.each(&mut |_| n += 1);
        n
    }

    /// Gives a number to those that have none.
    pub fn number(&mut self) {
        let mut last = 0;
        self.each(&mut |p| last = last.max(p.no));
        for p in self.when.iter_mut().chain(&mut self.ifs).chain(&mut self.then) {
            p.each_mut(&mut |p| {
                if p.no == 0 {
                    last += 1;
                    p.no = last;
                }
            });
        }
    }

    /// Whether something with `depth` lists in it may go into a list.
    fn fits(&self, place: Place, p: &Part) -> bool {
        let around = if place.of == 0 { 0 } else { self.around(place.of).len() + 1 };
        around + p.depth() <= DEEPEST
    }

    /// Returns its number. None: there is no room for it.
    pub fn add(&mut self, place: Place, at: usize, p: Part) -> Option<u32> {
        let mut n = 0;
        p.each(&mut |_| n += 1);
        if self.count() + n > MOST_PARTS || !self.fits(place, &p) {
            return None;
        }
        let list = self.list_mut(place)?;
        let at = at.min(list.len());
        list.insert(at, p);
        self.number();
        Some(self.list(place)?[at].no)
    }

    /// The same once more, below it.
    pub fn copy(&mut self, no: u32) -> Option<u32> {
        let (place, at) = self.place(no)?;
        let mut p = self.part(no)?.clone();
        p.each_mut(&mut |p| p.no = 0);
        self.add(place, at + 1, p)
    }

    pub fn remove(&mut self, no: u32) -> Option<Part> {
        let (place, at) = self.place(no)?;
        let p = self.list_mut(place)?.remove(at);
        self.forget_triggers();
        Some(p)
    }

    /// Conditions that ask for a trigger that is gone. (Its number may be given out again.)
    pub fn forget_triggers(&mut self) {
        let there: Vec<u32> = self.when.iter().map(|p| p.no).collect();
        for p in self.ifs.iter_mut().chain(&mut self.then) {
            p.each_mut(&mut |p| {
                if !there.contains(&p.by) {
                    p.by = 0;
                }
            });
        }
    }

    pub fn can_move(&self, no: u32, to: Place) -> bool {
        let Some((from, _)) = self.place(no) else { return false };
        let Some(p) = self.part(no) else { return false };
        from.slot.section() == to.slot.section() && !p.holds(to.of) && self.list(to).is_some() && self.fits(to, p)
    }

    /// `at`: the place in the list as it is now.
    pub fn shift(&mut self, no: u32, to: Place, at: usize) {
        if !self.can_move(no, to) {
            return;
        }
        let Some((from, was)) = self.place(no) else { return };
        let Some(p) = self.list_mut(from).map(|l| l.remove(was)) else { return };
        let at = if from == to && was < at { at - 1 } else { at };
        if let Some(l) = self.list_mut(to) {
            l.insert(at.min(l.len()), p);
        }
        self.forget_triggers();
    }

    pub fn needs_programs(&self) -> bool {
        let mut needs = false;
        self.each(&mut |p| needs |= p.kind == "program");
        needs
    }
}

// ---------------------------------------------------------------- as it was up to 0.20

/// An automation in the file. Up to 0.20 its conditions could be "one of these", and there were actions for when it
/// was over.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Stored {
    id: u32,
    name: String,
    group: String,
    on: bool,
    when: Vec<Part>,
    join: Join,
    ifs: Vec<Part>,
    then: Vec<Part>,
    again: Again,
    knots: [Option<(f32, f32)>; 2],
    any: bool,
    end: String,
    after: Vec<Part>,
}

impl From<Stored> for Rule {
    fn from(s: Stored) -> Rule {
        let mut r = Rule { id: s.id, name: s.name, group: s.group, on: s.on, when: s.when, join: s.join, ifs: s.ifs, then: s.then, again: s.again, knots: s.knots };
        for p in r.when.iter_mut().chain(&mut r.ifs).filter(|p| p.kind == "sound") {
            // (it was not kept which of the two it is; Windows puts it in the name)
            let name = p.id.to_lowercase();
            p.kind = if ["microphone", "mic ", "line in"].iter().any(|m| name.contains(m)) { "indev" } else { "outdev" }.into();
        }
        if s.any && r.ifs.len() > 1 {
            r.ifs = vec![Part { kind: "any".into(), ifs: std::mem::take(&mut r.ifs), ..Default::default() }];
        }
        let ends: Vec<Part> = r.when.iter().filter_map(opposite).collect();
        if s.end == "then" && !s.after.is_empty() && !ends.is_empty() {
            r.number();
            let by = |all: &[Part]| {
                let mut all: Vec<Part> = all.iter().map(|p| Part { kind: "trigger".into(), by: p.no, ..Default::default() }).collect();
                if all.len() == 1 {
                    all.remove(0)
                } else {
                    Part { kind: "any".into(), ifs: all, ..Default::default() }
                }
            };
            let starts = by(&r.when);
            let n = r.when.len();
            r.when.extend(ends);
            r.number();
            let over = Opt { ifs: vec![by(&r.when[n..])], then: s.after };
            // (its conditions were for the beginning)
            let begins = Opt { ifs: std::iter::once(starts).chain(std::mem::take(&mut r.ifs)).collect(), then: std::mem::take(&mut r.then) };
            r.then = vec![Part { kind: "choose".into(), options: vec![begins, over], ..Default::default() }];
        }
        r.number();
        r
    }
}

/// The trigger for when what another one begins with is over.
fn opposite(p: &Part) -> Option<Part> {
    let is = match (p.kind.as_str(), p.is.as_str()) {
        ("program", "running") => "closes".into(),
        ("program", "front") => "leaves".into(),
        ("full" | "locked", "on") => "off".into(),
        ("idle", _) => "back".into(),
        ("outdev" | "indev", "in") => "out".into(),
        ("device", "on") => "off".into(),
        ("device", "off") => "on".into(),
        ("device", "locked") => "unlocked".into(),
        ("device", "unlocked") => "locked".into(),
        ("device", "open") => "closed".into(),
        ("device", "closed") => "open".into(),
        ("device", "above") => "below".into(),
        ("device", "below") => "above".into(),
        ("device", "not:playing") => "playing".into(),
        ("device", is) if is != "rings" => format!("not:{}", is.strip_prefix("mode:").unwrap_or(is)),
        _ => return None,
    };
    Some(Part { no: 0, is, ..p.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(kind: &str) -> Part {
        Part { kind: kind.into(), ..Default::default() }
    }

    const THEN: Place = Place { of: 0, slot: Slot::Then };

    #[test]
    fn parts_in_parts() {
        let mut r = Rule { when: vec![p("signin")], ..Default::default() };
        r.number();
        let block = r.add(THEN, 9, p("if")).unwrap();
        let yes = Place { of: block, slot: Slot::Then };
        let lock = r.add(yes, 0, p("lock")).unwrap();
        let by = r.add(Place { of: block, slot: Slot::Ifs }, 0, Part { by: 1, ..p("trigger") }).unwrap();
        assert_eq!((r.place(lock), r.around(lock)), (Some((yes, 0)), vec![block]));
        // it goes out of the block, and the block not into itself
        r.shift(lock, THEN, 0);
        assert_eq!(r.then.iter().map(|p| p.no).collect::<Vec<_>>(), [lock, block]);
        r.shift(block, yes, 0);
        r.shift(lock, Place { of: block, slot: Slot::Ifs }, 0);
        assert_eq!(r.then.len(), 2);
        r.shift(lock, THEN, 2);
        assert_eq!(r.then.iter().map(|p| p.no).collect::<Vec<_>>(), [block, lock]);
        let again = r.copy(block).unwrap();
        assert_eq!((r.then.len(), r.then[1].no, r.then[1].ifs.len()), (3, again, 1));
        assert_ne!(r.then[1].ifs[0].no, by);
        // a trigger that is gone is not asked for any more
        r.remove(1);
        assert_eq!(r.part(by).unwrap().by, 0);
        // not deeper and deeper
        let mut at = THEN;
        let mut n = 0;
        while let Some(no) = r.add(at, 0, p("if")) {
            at = Place { of: no, slot: Slot::Then };
            n += 1;
        }
        assert_eq!(n, DEEPEST);
        let text = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Rule>(&text).unwrap(), r);
    }

    #[test]
    fn the_numbers_of_the_lists() {
        for s in [Slot::When, Slot::Ifs, Slot::Then, Slot::Other, Slot::OptIfs(0), Slot::OptThen(0), Slot::OptIfs(7), Slot::OptThen(7)] {
            assert_eq!(Slot::of(s.number()), s);
        }
    }

    #[test]
    fn from_before() {
        let old = r#"{"id":3,"name":"Night","on":true,"when":[{"kind":"program","id":"Game","is":"running"},{"kind":"sound","id":"Microphone (X)","is":"in"}],
            "ifs":[{"kind":"pc","is":"used"},{"kind":"days","days":[1]}],"any":true,"then":[{"kind":"lock"}],"end":"then","after":[{"kind":"mute","is":"on"}]}"#;
        let r: Rule = serde_json::from_str(old).unwrap();
        assert_eq!(r.when.iter().map(|p| (p.kind.as_str(), p.is.as_str())).collect::<Vec<_>>(), [("program", "running"), ("indev", "in"), ("program", "closes"), ("indev", "out")]);
        let o = &r.then[0].options;
        assert_eq!((r.then.len(), r.ifs.len(), o.len(), o[0].then[0].kind.as_str(), o[1].then[0].kind.as_str()), (1, 0, 2, "lock", "mute"));
        assert_eq!((o[0].ifs[0].kind.as_str(), o[0].ifs[1].kind.as_str(), o[0].ifs[1].ifs.len()), ("any", "any", 2));
        assert_eq!(o[1].ifs[0].ifs.iter().map(|p| p.by).collect::<Vec<_>>(), [r.when[2].no, r.when[3].no]);
        let now = serde_json::to_string(&r).unwrap();
        assert!(!now.contains("after") && !now.contains("\"end\""));
        assert_eq!(serde_json::from_str::<Rule>(&now).unwrap(), r);
        let r: Rule = serde_json::from_str(r#"{"when":[{"kind":"locked","is":"on"}],"then":[{"kind":"lock"}],"end":"back"}"#).unwrap();
        assert_eq!((r.when.len(), r.then.len(), r.then[0].kind.as_str()), (1, 1, "lock"));
    }
}

#[cfg(test)]
mod knots {
    use super::*;

    #[test]
    fn a_moved_splitter_is_kept() {
        let r = Rule { id: 1, knots: [None, Some((0.25, 40.5))], ..Default::default() };
        let text = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Rule>(&text).unwrap().knots, r.knots);
        // nothing is written about one that was never moved, and to move it changes nothing it does
        assert!(!serde_json::to_string(&Rule::default()).unwrap().contains("knots"));
        assert_eq!(r.bare(), Rule { id: 1, ..Default::default() });
    }
}
