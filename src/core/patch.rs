//! The Patch Bay, a second view of the automations: what starts them on the left, what they do on the right, and a
//! cable for each. What of it is where, and the sentence that says what an automation does.

use crate::core::auto::{Join, Part, Place, Rule, Section, Slot};
use crate::core::choose::{icon, World};
pub use crate::core::rope::Point;
use serde::{Deserialize, Serialize};

/// Cables take the color of what starts them.
pub const COLORS: [u32; 5] = [0xffbd4a, 0xff6f91, 0x54d1b8, 0x8fa0ff, 0xff8a5c];

/// Of the board: the middle of the first card, from one to the next, and how high they are.
pub const TOP: f32 = 41.0;
pub const EACH: f32 = 74.0;
pub const CARD: f32 = 62.0;
const EDGE: f32 = 20.0;
/// From a card to the middle of its socket.
const BESIDE: f32 = 25.0;
/// So many boxes a cable has room for; more of them are put together.
pub const MOST_MARKS: usize = 3;

/// Triggers and actions that are on the board, but not in an automation yet.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Loose {
    pub when: Vec<Part>,
    pub then: Vec<Part>,
}

/// So many of each.
const MOST_LOOSE: usize = 60;

impl Loose {
    pub fn list(&self, left: bool) -> &Vec<Part> {
        if left {
            &self.when
        } else {
            &self.then
        }
    }

    pub fn list_mut(&mut self, left: bool) -> &mut Vec<Part> {
        if left {
            &mut self.when
        } else {
            &mut self.then
        }
    }

    /// Returns its number, which is only its own among these. None: there are too many.
    pub fn add(&mut self, left: bool, p: Part) -> Option<u32> {
        let all = self.list_mut(left);
        let no = all.iter().map(|p| p.no).max().unwrap_or(0) + 1;
        (all.len() < MOST_LOOSE).then(|| all.push(Part { no, off: false, ..p }))?;
        Some(no)
    }
}

/// Goes through all that is a card on the board. True: a trigger.
fn cards(rules: &mut [Rule], loose: &mut Loose, what: &mut dyn FnMut(bool, &mut Part)) {
    fn deeds(list: &mut [Part], what: &mut dyn FnMut(bool, &mut Part)) {
        for p in list {
            match p.kind.as_str() {
                "wait" | "await" | "stop" => {}
                "if" | "choose" | "repeat" => {
                    for s in p.slots().into_iter().filter(|s| s.section() == Section::Do) {
                        deeds(p.list_mut(s).map_or(&mut [], |l| l), what);
                    }
                }
                _ => what(false, p),
            }
        }
    }
    for r in rules {
        r.when.iter_mut().for_each(|p| what(true, p));
        deeds(&mut r.then, what);
    }
    loose.when.iter_mut().for_each(|p| what(true, p));
    deeds(&mut loose.then, what);
}

/// A number no card has yet.
pub fn next_card(rules: &mut [Rule], loose: &mut Loose) -> u32 {
    let mut most = 0;
    cards(rules, loose, &mut |_, p| most = most.max(p.card));
    most + 1
}

/// Gives this card a name.
pub fn call(rules: &mut [Rule], loose: &mut Loose, card: u32, name: &str) {
    cards(rules, loose, &mut |_, p| {
        if p.card == card {
            p.called = name.into();
        }
    });
}

/// Gives every card its number. Those that have none yet join one that is the same; one that was changed in the editor
/// is not the card any more that it was.
pub fn number_cards(rules: &mut [Rule], loose: &mut Loose) {
    let mut next = next_card(rules, loose);
    let bare = |p: &Part| Part { no: 0, off: false, card: 0, name: String::new(), ..p.clone() };
    let mut all: Vec<(bool, u32, Part)> = vec![];
    for new in [false, true] {
        cards(rules, loose, &mut |left, p| {
            if (p.card == 0) != new {
                return;
            }
            let me = bare(p);
            if new {
                p.card = all.iter().find(|a| a.0 == left && a.2 == me).map_or(0, |a| a.1);
            }
            if p.card == 0 || all.iter().any(|a| a.1 == p.card && (a.0 != left || a.2 != me)) {
                p.card = next;
                next += 1;
            }
            if !all.iter().any(|a| a.1 == p.card) {
                all.push((left, p.card, me));
            }
        });
    }
}

/// Something that starts automations, or that they do.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Its number.
    pub card: u32,
    pub title: String,
    pub icon: &'static str,
    /// The device it is about, for its own icon.
    pub device: String,
    /// For a new automation.
    pub part: Part,
    /// Its number in `Loose`. 0: an automation has it.
    pub loose: u32,
}

/// What a box on a cable is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Is {
    /// The cable goes on only if it is true.
    #[default]
    Condition,
    /// It takes a while.
    Wait,
    /// A block with more in it.
    Block,
}

/// A box on a cable: a condition, a wait, a block, or several of them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mark {
    pub is: Is,
    pub parts: Vec<u32>,
    pub icon: String,
    pub device: String,
    pub label: String,
    pub color: u32,
}

/// One end of a cable: the node, the parts that are it, and what is on the way to it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct End {
    pub node: usize,
    pub parts: Vec<u32>,
    pub mark: Option<Mark>,
}

/// An automation on the board.
#[derive(Debug, Clone, PartialEq)]
pub struct Wire {
    pub rule: u32,
    pub on: bool,
    pub whens: Vec<End>,
    pub thens: Vec<End>,
    pub join: Join,
    /// Its conditions, and what is on the way to all it does.
    pub marks: Vec<Mark>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Board {
    pub whens: Vec<Node>,
    pub thens: Vec<Node>,
    pub wires: Vec<Wire>,
}

/// Where all of it is, on a board so wide.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Lay {
    pub width: f32,
    /// How wide the cards are.
    pub card: f32,
}

/// Something on the board.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    /// A trigger (or an action), and which one.
    Card(bool, usize),
    Socket(bool, usize),
}

impl Lay {
    pub fn new(width: f32) -> Lay {
        Lay { width, card: (width * 0.19).clamp(108.0, 156.0) }
    }

    /// The upper left corner of a card.
    pub fn corner(&self, left: bool, i: usize) -> Point {
        (if left { EDGE } else { self.width - EDGE - self.card }, TOP + i as f32 * EACH - CARD / 2.0)
    }

    pub fn socket(&self, left: bool, i: usize) -> Point {
        let x = EDGE + self.card + BESIDE;
        (if left { x } else { self.width - x }, TOP + i as f32 * EACH)
    }

    /// The card or the socket here, among so many.
    pub fn spot(&self, at: Point, whens: usize, thens: usize) -> Option<Spot> {
        let i = ((at.1 - TOP) / EACH).round();
        let left = at.0 < self.width / 2.0;
        if i < 0.0 || i as usize >= if left { whens } else { thens } {
            return None;
        }
        let i = i as usize;
        let (s, c) = (self.socket(left, i), self.corner(left, i));
        if (s.0 - at.0).hypot(s.1 - at.1) <= 19.0 {
            return Some(Spot::Socket(left, i));
        }
        let on = (c.0..=c.0 + self.card).contains(&at.0) && (c.1..=c.1 + CARD).contains(&at.1);
        on.then_some(Spot::Card(left, i))
    }

    /// Where a cable would go that is let go here: it need not be exactly on it.
    pub fn goal(&self, at: Point, left: bool, n: usize) -> Option<usize> {
        let x = EDGE + self.card + BESIDE + 30.0;
        let there = if left { at.0 < x } else { at.0 > self.width - x };
        let i = ((at.1 - TOP) / EACH).round();
        (there && i >= 0.0 && (i as usize) < n && (at.1 - TOP - i * EACH).abs() < EACH / 2.0 - 2.0).then_some(i as usize)
    }

    pub fn height(&self, b: &Board) -> f32 {
        TOP + b.whens.len().max(b.thens.len()).max(2) as f32 * EACH - EACH / 2.0
    }
}

/// Where the boxes of a cable are.
pub fn places(n: usize) -> &'static [f32] {
    match n {
        0 | 1 => &[0.5],
        2 => &[0.3, 0.7],
        _ => &[0.2, 0.5, 0.8],
    }
}

/// How wide a box is.
pub fn wide(m: &Mark) -> f32 {
    match (m.is, m.parts.len()) {
        (Is::Condition, 1) => 56.0,
        _ => m.label.chars().count() as f32 * 6.8 + 38.0,
    }
}

fn capital(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn small(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

fn short(t: &str) -> String {
    let t = t.strip_prefix("The ").unwrap_or(t);
    match t.chars().count() > 24 {
        true => format!("{}…", t.chars().take(23).collect::<String>().trim_end()),
        false => t.into(),
    }
}

/// How it reads in the middle of a sentence. (Names stay as they are.)
fn inside(p: &Part, section: Section, w: &World) -> String {
    let t = p.title(section, w);
    if !p.called.is_empty() {
        return t;
    }
    if section == Section::Do {
        return deed(p, &t);
    }
    match p.kind.as_str() {
        "program" | "device" | "days" => t,
        "outdev" | "indev" if !p.id.is_empty() => t,
        _ => small(&t),
    }
}

fn device(p: &Part) -> String {
    if p.kind == "device" {
        p.id.clone()
    } else {
        String::new()
    }
}

/// An action in the middle of a sentence: "turn on Desk lamp" for "Desk lamp: Turn On".
fn deed(p: &Part, title: &str) -> String {
    match title.split_once(": ").filter(|_| matches!(p.kind.as_str(), "device" | "monitors")) {
        _ if !p.called.is_empty() => title.into(),
        Some((name, does)) if does.chars().any(|c| c.is_ascii_digit()) => format!("{name}: {}", small(does)),
        Some((name, does)) => format!("{} {}", does.to_lowercase(), if p.kind == "device" { name } else { "the monitors" }),
        None => small(title),
    }
}

pub fn condition(p: &Part, w: &World) -> Mark {
    let color = if matches!(p.kind.as_str(), "time" | "days") { 0x8fa0ff } else { 0x5fd08a };
    Mark { color, is: Is::Condition, parts: vec![p.no], icon: icon(Section::Ifs, p).into(), device: device(p), label: short(&p.title(Section::Ifs, w)) }
}

/// A wait or a block, on the way to what comes after it or is in it.
pub fn step(p: &Part) -> Mark {
    let label = match p.kind.as_str() {
        "wait" => {
            let unit = match p.is.as_str() {
                "minutes" => "Min",
                "hours" => "Hr",
                _ => "Sec",
            };
            format!("{} {unit}", crate::core::home::number(p.number.unwrap_or(1.0)))
        }
        "await" => "Waits".into(),
        "choose" => format!("{} Ways", p.options.len() + !p.other.is_empty() as usize),
        "repeat" => "Repeats".into(),
        _ => "If".into(),
    };
    let is = if matches!(p.kind.as_str(), "wait" | "await") { Is::Wait } else { Is::Block };
    let color = if is == Is::Wait { 0xffbd4a } else { 0xff8fb4 };
    Mark { is, parts: vec![p.no], icon: icon(Section::Do, p).into(), device: String::new(), label, color }
}

/// All of them as one.
fn together(mut all: Vec<Mark>, word: &str) -> Option<Mark> {
    match all.len() {
        0 => None,
        1 => all.pop(),
        n => {
            let ifs = all.iter().all(|m| m.is == Is::Condition);
            let (is, icon) = if ifs { (Is::Condition, "filter-outline") } else { (Is::Block, "dots-horizontal") };
            let color = if ifs { 0x5fd08a } else { 0xff8fb4 };
            Some(Mark { is, color, parts: all.into_iter().flat_map(|m| m.parts).collect(), icon: icon.into(), device: String::new(), label: format!("{n} {word}") })
        }
    }
}

/// What is done, one after the other, and what is on the way to each.
fn done<'a>(list: &'a [Part], way: &[Mark], out: &mut Vec<(&'a Part, Vec<Mark>)>) {
    let mut way = way.to_vec();
    for p in list.iter().filter(|p| !p.off) {
        match p.kind.as_str() {
            "wait" | "await" => way.push(step(p)),
            "if" | "choose" | "repeat" => {
                let within: Vec<Mark> = way.iter().cloned().chain([step(p)]).collect();
                for s in p.slots().into_iter().filter(|s| s.section() == Section::Do) {
                    done(p.list(s).map_or(&[], |l| l), &within, out);
                }
            }
            "stop" => {}
            _ => out.push((p, way.clone())),
        }
    }
}

fn node(all: &mut Vec<Node>, section: Section, p: &Part, w: &World) -> usize {
    all.iter().position(|n| n.card == p.card).unwrap_or_else(|| {
        all.push(Node { card: p.card, title: p.title(section, w), icon: icon(section, p), device: device(p), part: Part { no: 0, ..p.clone() }, loose: 0 });
        all.len() - 1
    })
}

fn end(ends: &mut Vec<End>, node: usize, no: u32, mark: Option<Mark>) {
    match ends.iter_mut().find(|e| e.node == node) {
        Some(e) => e.parts.push(no),
        None => ends.push(End { node, parts: vec![no], mark }),
    }
}

impl Board {
    /// (The cards have their numbers.)
    pub fn of(rules: &[Rule], loose: &Loose, world: &World) -> Board {
        let mut b = Board::default();
        for r in rules {
            let w = world.clone().of(r);
            let (mut whens, mut thens) = (vec![], vec![]);
            for p in r.when.iter().filter(|p| !p.off) {
                end(&mut whens, node(&mut b.whens, Section::When, p, &w), p.no, None);
            }
            let mut all = vec![];
            done(&r.then, &[], &mut all);
            // what is on the way to all of them stands before they part
            let first = all.first().map(|a| a.1.clone()).unwrap_or_default();
            let same = all.iter().map(|a| a.1.iter().zip(&first).take_while(|(a, b)| a == b).count()).min().unwrap_or(0);
            for (p, mut way) in all {
                way.drain(..same);
                end(&mut thens, node(&mut b.thens, Section::Do, p, &w), p.no, together(way, "Steps"));
            }
            let ifs: Vec<Mark> = r.ifs.iter().filter(|p| !p.off).map(|p| condition(p, &w)).collect();
            let mut steps: Vec<Mark> = first.into_iter().take(same).collect();
            if steps.len() > 1 && ifs.len() + steps.len() > MOST_MARKS {
                steps = together(steps, "Steps").into_iter().collect();
            }
            let ifs = if ifs.len() + steps.len() > MOST_MARKS { together(ifs, "Conditions").into_iter().collect() } else { ifs };
            b.wires.push(Wire { rule: r.id, on: r.on, join: r.joined(), whens, thens, marks: ifs.into_iter().chain(steps).collect() });
        }
        for (left, all, section) in [(true, &mut b.whens, Section::When), (false, &mut b.thens, Section::Do)] {
            for p in loose.list(left) {
                let (n, i) = (all.len(), node(all, section, p, world));
                if i == n {
                    all[i].loose = p.no;
                }
            }
        }
        b.untangle();
        b
    }

    pub fn nodes(&self, left: bool) -> &[Node] {
        if left {
            &self.whens
        } else {
            &self.thens
        }
    }

    /// The automations that are plugged in at a node.
    pub fn at(&self, left: bool, node: usize) -> impl Iterator<Item = &Wire> {
        self.wires.iter().filter(move |w| if left { &w.whens } else { &w.thens }.iter().any(|e| e.node == node))
    }

    /// The cards stay where they were; new ones come below them. `was`: their numbers, on both sides.
    pub fn stay(&mut self, was: &[Vec<u32>; 2]) {
        for (side, was) in was.iter().enumerate() {
            let left = side == 0;
            let mut all: Vec<(usize, Node)> = std::mem::take(if left { &mut self.whens } else { &mut self.thens }).into_iter().enumerate().collect();
            all.sort_by_key(|(i, n)| was.iter().position(|w| *w == n.card).unwrap_or(was.len() + i));
            for e in self.wires.iter_mut().flat_map(|w| if left { &mut w.whens } else { &mut w.thens }) {
                e.node = all.iter().position(|n| n.0 == e.node).unwrap_or(0);
            }
            let all = all.into_iter().map(|n| n.1).collect();
            *if left { &mut self.whens } else { &mut self.thens } = all;
        }
    }

    pub fn cards(&self) -> [Vec<u32>; 2] {
        [true, false].map(|left| self.nodes(left).iter().map(|n| n.card).collect())
    }

    /// What is done goes beside what starts it, so that few cables cross.
    fn untangle(&mut self) {
        let mean = |i: usize| {
            let from: Vec<usize> = self.wires.iter().filter(|w| w.thens.iter().any(|e| e.node == i)).flat_map(|w| w.whens.iter().map(|e| e.node)).collect();
            if from.is_empty() {
                f32::MAX
            } else {
                from.iter().sum::<usize>() as f32 / from.len() as f32
            }
        };
        let means: Vec<f32> = (0..self.thens.len()).map(mean).collect();
        let mut order: Vec<usize> = (0..self.thens.len()).collect();
        order.sort_by(|a, b| means[*a].total_cmp(&means[*b]));
        self.thens = order.iter().map(|i| self.thens[*i].clone()).collect();
        for e in self.wires.iter_mut().flat_map(|w| &mut w.thens) {
            e.node = order.iter().position(|i| *i == e.node).unwrap_or(0);
        }
    }

    pub fn wire(&self, rule: u32) -> Option<&Wire> {
        self.wires.iter().find(|w| w.rule == rule)
    }
}

/// One time that an automation was triggered.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Run {
    /// Seconds of UTC.
    pub at: i64,
    pub rule: u32,
    /// The trigger.
    pub by: u32,
    /// The actions that were done.
    pub did: Vec<u32>,
    /// The condition that was not met; 0: it still ran from before.
    pub stop: Option<u32>,
    /// How it reads. (What was so then may be called or be something else now.)
    pub what: String,
    pub why: String,
    #[serde(skip)]
    pub runs: bool,
    #[serde(skip)]
    pub no: u64,
}

/// So many are remembered.
pub const MOST_RUNS: usize = 40;

/// Adds the newest one. The same that did nothing again and again is there once.
pub fn note(all: &mut Vec<Run>, r: Run) {
    if r.stop.is_some() {
        all.retain(|o| (o.rule, o.by, o.stop) != (r.rule, r.by, r.stop));
    }
    all.insert(0, r);
    all.truncate(MOST_RUNS);
}

/// "2 things were done": the names of the first ones, and how many more.
pub fn what(all: &[&Part], w: &World) -> String {
    let title = |p: &Part| p.title(Section::Do, w);
    match all {
        [] => String::new(),
        [a] => title(a),
        [a, b] if b.called.is_empty() => format!("{}, {}", title(a), small(&title(b))),
        [a, b] => format!("{}, {}", title(a), title(b)),
        [a, rest @ ..] => format!("{} and {} more", title(a), rest.len()),
    }
}

/// An automation as a sentence.
pub fn sentence(r: &Rule, world: &World) -> String {
    let w = world.clone().of(r);
    let list = |all: &[Part], s: Section, word: &str| {
        let all: Vec<String> = all.iter().filter(|p| !p.off).map(|p| inside(p, s, &w)).collect();
        match all.split_last() {
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} {word} {last}", rest.join(", ")),
            None => "...".into(),
        }
    };
    let ifs = if r.ifs.iter().all(|p| p.off) { String::new() } else { format!(", if {}", list(&r.ifs, Section::Ifs, "and")) };
    let when = match r.joined() {
        Join::Any => list(&r.when, Section::When, "or"),
        Join::All => list(&r.when, Section::When, "and"),
        Join::None => format!("none of these is so any more ({})", list(&r.when, Section::When, "or")),
    };
    format!("When {when}{ifs}, {}.", list(&r.then, Section::Do, "and then"))
}

/// Puts a box on the cable of an automation, so far along it (or along its way to this action). Returns its number.
pub fn insert(r: &mut Rule, section: Section, p: Part, end: Option<usize>, t: f32, world: &World) -> Option<u32> {
    let p = Part { no: 0, off: false, ..p };
    let mut one = [r.clone()];
    number_cards(&mut one, &mut Loose::default());
    let b = Board::of(&one, &Default::default(), world);
    let w = b.wires.first()?;
    let on = places(w.marks.len());
    let before = |m: &(usize, &Mark)| on[m.0.min(on.len() - 1)] < t;
    if section == Section::Ifs {
        let n = w.marks.iter().enumerate().filter(|m| m.1.is == Is::Condition).filter(before).flat_map(|m| &m.1.parts).count();
        return r.add(Place { of: 0, slot: Slot::Ifs }, n, p);
    }
    if let Some(no) = end.and_then(|e| w.thens.get(e)).and_then(|e| e.parts.first()) {
        let (place, at) = r.place(*no)?;
        return r.add(place, at, p);
    }
    let steps: Vec<(usize, &Mark)> = w.marks.iter().enumerate().filter(|m| m.1.is != Is::Condition).collect();
    let next = steps.iter().find(|m| !before(m)).and_then(|m| m.1.parts.first());
    let last = steps.iter().rfind(|m| before(m)).and_then(|m| m.1.parts.last());
    let at = |no: &u32| r.then.iter().position(|p| p.no == *no);
    let at = next.and_then(at).or_else(|| last.and_then(at).map(|i| i + 1)).unwrap_or(0);
    r.add(Place { of: 0, slot: Slot::Then }, at, p)
}

/// The name of one that was given none: what starts it, and what it does.
pub fn name(r: &Rule, world: &World) -> String {
    let w = world.clone().of(r);
    let mut all = vec![];
    done(&r.then, &[], &mut all);
    let when = r.when.iter().find(|p| !p.off).map(|p| p.title(Section::When, &w));
    let then = all.first().map(|a| deed(a.0, &a.0.title(Section::Do, &w)));
    let both: Vec<String> = when.into_iter().chain(then).collect();
    let name = capital(&both.join(", "));
    if name.chars().count() <= 60 {
        return name;
    }
    let cut: String = name.chars().take(57).collect();
    format!("{}...", cut.rsplit_once(' ').map_or(cut.as_str(), |c| c.0).trim_end_matches(','))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::auto::Opt;

    fn p(no: u32, kind: &str, is: &str) -> Part {
        Part { no, kind: kind.into(), is: is.into(), ..Default::default() }
    }

    fn rules() -> Vec<Rule> {
        let wait = Part { number: Some(10.0), ..p(4, "wait", "minutes") };
        let a = Rule { id: 1, on: true, when: vec![p(1, "locked", "on")], ifs: vec![p(2, "pc", "used")], then: vec![wait, p(5, "monitors", "off")], ..Default::default() };
        let ways = Part { options: vec![Opt { ifs: vec![], then: vec![p(4, "mute", "on")] }, Opt::default()], other: vec![p(5, "lock", "")], ..p(3, "choose", "") };
        let b = Rule { id: 2, on: true, when: vec![p(1, "signin", ""), p(2, "locked", "on")], then: vec![ways, p(6, "monitors", "off")], ..Default::default() };
        let mut all = vec![a, b];
        number_cards(&mut all, &mut Loose::default());
        all
    }

    #[test]
    fn what_is_on_the_board() {
        let b = Board::of(&rules(), &Loose::default(), &World::default());
        // the same trigger and the same action are there once
        assert_eq!((b.whens.len(), b.thens.len()), (2, 3));
        assert_eq!(b.wires[0].marks.iter().map(|m| (m.is, m.label.as_str())).collect::<Vec<_>>(), [(Is::Condition, "PC is in use"), (Is::Wait, "10 Min")]);
        assert_eq!(b.wires[0].thens[0].mark, None);
        assert_eq!(b.wires[1].thens[0].mark.as_ref().unwrap().label, "3 Ways");
        assert_eq!(b.wires[1].thens[2].mark, None);
        assert!(b.wires[1].marks.is_empty());
        assert_eq!(b.wires[1].whens[0].node, 1);
        let l = Lay::new(760.0);
        let s = l.socket(false, 1);
        assert_eq!(l.spot(s, 2, 3), Some(Spot::Socket(false, 1)));
        assert_eq!(l.spot((30.0, TOP + EACH), 2, 3), Some(Spot::Card(true, 1)));
        assert_eq!(l.spot((30.0, TOP + 2.0 * EACH), 2, 3), None);
        assert_eq!((l.spot((380.0, TOP), 2, 3), l.goal((s.0 - 25.0, s.1 + 20.0), false, 3), l.goal(s, true, 3)), (None, Some(1), None));
        // more than there is room for
        let mut many = rules().remove(0);
        many.ifs = (10..15).map(|no| p(no, "pc", if no % 2 == 0 { "used" } else { "locked" })).collect();
        let b = Board::of(&[many], &Loose::default(), &World::default());
        assert_eq!(b.wires[0].marks.iter().map(|m| (m.is, m.label.as_str(), m.parts.len())).collect::<Vec<_>>(), [(Is::Condition, "5 Conditions", 5), (Is::Wait, "10 Min", 1)]);
    }

    #[test]
    fn some_lie_there_without_a_cable() {
        let mut l = Loose::default();
        let a = l.add(true, p(7, "idle", "for")).unwrap();
        let b = l.add(false, p(7, "mute", "off")).unwrap();
        let c = l.add(false, p(0, "monitors", "off")).unwrap();
        assert_eq!((a, b, c), (1, 1, 2));
        let mut rules = rules();
        number_cards(&mut rules, &mut l);
        let board = Board::of(&rules, &l, &World::default());
        // one that an automation has too is there once
        assert_eq!((board.whens.len(), board.thens.len()), (3, 4));
        assert_eq!((board.whens[2].loose, board.thens[3].loose, board.wires.len()), (1, 1, 2));
        assert_eq!((board.at(true, 2).count(), board.at(true, 0).count()), (0, 2));
        // the cards do not jump about
        let mut b = board.clone();
        let mut was = b.cards();
        was[1].reverse();
        b.stay(&was);
        assert_eq!((b.cards(), b.wires[0].thens[0].node + board.wires[0].thens[0].node), (was, 3));
        let again: Loose = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!((again, serde_json::from_str::<Loose>("{}").unwrap()), (l.clone(), Loose::default()));
        assert!(Lay::new(700.0).height(&Board::of(&[], &l, &World::default())) > TOP);
    }

    #[test]
    fn two_of_the_same_are_two_cards() {
        let w = World::default();
        let (mut all, mut l) = (rules(), Loose::default());
        let card = next_card(&mut all, &mut l);
        l.add(false, Part { card, ..p(0, "monitors", "off") });
        number_cards(&mut all, &mut l);
        let off = |b: &Board| b.thens.iter().filter(|n| n.title == "Monitors: Turn Off").map(|n| n.card).collect::<Vec<_>>();
        let two = off(&Board::of(&all, &l, &w));
        assert_eq!((two.len(), two[1]), (2, card));
        // one in the editor that was changed there is another card now, and one that was given a name keeps it
        all[1].part_mut(6).unwrap().is = "on".into();
        l.then[0].called = "Dark Room".into();
        number_cards(&mut all, &mut l);
        let b = Board::of(&all, &l, &w);
        assert_eq!((off(&b), b.thens.last().map(|n| (n.card, n.title.as_str()))), (vec![two[0]], Some((card, "Dark Room"))));
        assert!(all[1].part(6).unwrap().card > card);
        assert_eq!(l.then[0].says(Section::Do, &w), "Monitors: Turn Off");
        all[0].then[1].called = "Dark Room".into();
        assert!(sentence(&all[0], &w).ends_with("wait 10 minutes and then Dark Room."));
        // nothing changes any more
        let was = (all.clone(), l.clone());
        number_cards(&mut all, &mut l);
        assert_eq!((all, l), was);
    }

    #[test]
    fn boxes_go_where_they_are_dropped() {
        let w = World::default();
        let mut r = rules().remove(0);
        let wait = |n| Part { number: Some(n), ..p(9, "wait", "minutes") };
        assert!(insert(&mut r, Section::Do, wait(1.0), None, 0.99, &w).is_some());
        assert!(insert(&mut r, Section::Do, wait(2.0), None, 0.0, &w).is_some());
        assert_eq!(r.then.iter().map(|p| p.number).collect::<Vec<_>>(), [Some(2.0), Some(10.0), Some(1.0), None]);
        let new = insert(&mut r, Section::Ifs, p(9, "locked", "off"), None, 0.0, &w);
        let last = insert(&mut r, Section::Ifs, p(9, "locked", "on"), None, 0.99, &w);
        assert_eq!(r.ifs.iter().map(|p| Some(p.no)).collect::<Vec<_>>(), [new, Some(2), last]);
        assert_eq!(name(&r, &w), "The PC is locked, turn off the monitors");
    }

    #[test]
    fn in_words() {
        let r = rules();
        assert_eq!(sentence(&r[0], &World::default()), "When the PC is locked, if the PC is in use, wait 10 minutes and then turn off the monitors.");
        let joined = |join| sentence(&Rule { join, ..r[1].clone() }, &World::default());
        assert!(joined(Join::All).starts_with("When you sign in to Windows and the PC is locked, "), "{}", joined(Join::All));
        assert!(joined(Join::None).starts_with("When none of these is so any more (you sign in to Windows or the PC is locked), "), "{}", joined(Join::None));
        let mut all = vec![];
        let run = |at, stop| Run { at, rule: 1, by: 1, stop, ..Default::default() };
        for r in [run(1, Some(2)), run(2, None), run(3, Some(2)), run(4, None)] {
            note(&mut all, r);
        }
        assert_eq!(all.iter().map(|r| r.at).collect::<Vec<_>>(), [4, 3, 2]);
        let w = World::default();
        let (lock, mute) = (p(1, "lock", ""), p(2, "mute", "over"));
        assert_eq!(what(&[&lock, &mute], &w), "Lock the PC, toggle mute");
        assert_eq!(what(&[&lock, &Part { called: "Quiet Now".into(), ..mute }], &w), "Lock the PC, Quiet Now");
    }
}
