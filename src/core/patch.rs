//! The Patch Bay, a second view of the automations: what starts them on the left, what they do on the right, and a
//! cable for each. What of it is where, and the sentence that says what an automation does.

use crate::core::auto::{Part, Rule, Section};
use crate::core::choose::{icon, World};
use crate::core::protocol::{Cause, Device};
use serde::{Deserialize, Serialize};

/// Cables take the color of what starts them.
pub const COLORS: [u32; 5] = [0xffbd4a, 0xff8fa8, 0x54d1b8, 0xa3b0ff, 0xff9b70];

/// Of the board: the first jack, from one to the next, and the height of what they belong to.
pub const TOP: f32 = 66.0;
pub const EACH: f32 = 60.0;
pub const NODE: f32 = 50.0;
const EDGE: f32 = 14.0;
/// Between two connectors, one above the other.
const APART: f32 = 34.0;
/// So close to a cable a click is on it.
const NEAR: f32 = 10.0;

pub type Point = (f32, f32);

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
    pub fn add(&mut self, left: bool, at: usize, p: Part) -> Option<u32> {
        let all = self.list_mut(left);
        let no = all.iter().map(|p| p.no).max().unwrap_or(0) + 1;
        (all.len() < MOST_LOOSE).then(|| all.insert(at.min(all.len()), Part { no, off: false, ..p }))?;
        Some(no)
    }

    /// Returns where it was.
    pub fn take(&mut self, left: bool, no: u32) -> Option<(usize, Part)> {
        let all = self.list_mut(left);
        let i = all.iter().position(|p| p.no == no)?;
        Some((i, all.remove(i)))
    }
}

/// Something that starts automations, or that they do.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub title: String,
    pub icon: &'static str,
    /// The device it is about, for its own icon.
    pub device: String,
    /// For a new automation. (Without a kind: it cannot be used for one.)
    pub part: Part,
    /// Its number in `Loose`. 0: an automation has it.
    pub loose: u32,
}

/// What stands on a cable: a condition, a wait, a block.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mark {
    pub parts: Vec<u32>,
    pub icon: &'static str,
    pub device: String,
    pub label: String,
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
    /// It is one of Home Assistant.
    pub home: bool,
    pub whens: Vec<End>,
    pub thens: Vec<End>,
    /// Its conditions, and what is on the way to all it does.
    pub ifs: Option<Mark>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Board {
    pub whens: Vec<Node>,
    pub thens: Vec<Node>,
    pub wires: Vec<Wire>,
}

/// A piece of a cable, as a curve. `then`: it leads to this end of its automation (None: to where they part).
#[derive(Debug, Clone, PartialEq)]
pub struct Cable {
    pub wire: usize,
    pub when: Option<usize>,
    pub then: Option<usize>,
    pub at: [Point; 4],
}

/// A connector and where its middle is. Without a mark: where cables of one automation meet.
#[derive(Debug, Clone, PartialEq)]
pub struct Plug {
    pub wire: usize,
    pub then: Option<usize>,
    pub at: Point,
    pub mark: Option<Mark>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lay {
    pub height: f32,
    /// How wide the nodes are.
    pub node: f32,
    pub cables: Vec<Cable>,
    pub plugs: Vec<Plug>,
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
        Some((name, does)) if does.chars().any(|c| c.is_ascii_digit()) => format!("{name}: {}", small(does)),
        Some((name, does)) => format!("{} {}", does.to_lowercase(), if p.kind == "device" { name } else { "the monitors" }),
        None => small(title),
    }
}

fn condition(p: &Part, w: &World) -> Mark {
    Mark { parts: vec![p.no], icon: icon(Section::Ifs, p), device: device(p), label: short(&p.title(Section::Ifs, w)) }
}

/// A wait or a block, on the way to what comes after it or is in it.
fn step(p: &Part) -> Mark {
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
    Mark { parts: vec![p.no], icon: icon(Section::Do, p), device: String::new(), label }
}

/// All of them as one.
fn together(mut all: Vec<Mark>, icon: &'static str, word: &str) -> Option<Mark> {
    match all.len() {
        0 => None,
        1 => all.pop(),
        n => Some(Mark { parts: all.into_iter().flat_map(|m| m.parts).collect(), icon, device: String::new(), label: format!("{n} {word}") }),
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
    let title = p.title(section, w);
    let icon = icon(section, p);
    all.iter().position(|n| n.title == title && n.icon == icon).unwrap_or_else(|| {
        all.push(Node { title, icon, device: device(p), part: Part { no: 0, ..p.clone() }, loose: 0 });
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
    /// `runs`: what is known of Home Assistant's own automations is what they did.
    pub fn of(rules: &[Rule], loose: &Loose, world: &World, runs: &[Run]) -> Board {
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
            let same = if all.len() < 2 { 0 } else { all.iter().map(|a| a.1.iter().zip(&first).take_while(|(a, b)| a == b).count()).min().unwrap_or(0) };
            for (p, mut way) in all {
                way.drain(..same);
                end(&mut thens, node(&mut b.thens, Section::Do, p, &w), p.no, together(way, "dots-horizontal", "Steps"));
            }
            let ifs: Vec<Mark> = r.ifs.iter().filter(|p| !p.off).map(|p| condition(p, &w)).collect();
            let word = if same == 0 { "Conditions" } else { "Steps" };
            let ifs = together(ifs.into_iter().chain(first.into_iter().take(same)).collect(), "filter-outline", word);
            b.wires.push(Wire { rule: r.id, on: r.on, home: false, whens, thens, ifs });
        }
        for (left, all, section) in [(true, &mut b.whens, Section::When), (false, &mut b.thens, Section::Do)] {
            for p in loose.list(left) {
                let (n, i) = (all.len(), node(all, section, p, world));
                if i == n {
                    all[i].loose = p.no;
                }
            }
        }
        let own = b.whens.len();
        for r in runs {
            b.add_home(r);
        }
        b.untangle(own);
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

    fn add_home(&mut self, r: &Run) {
        let Some(h) = &r.home else { return };
        let node = |all: &mut Vec<Node>, title: &str, icon: &'static str, device: &str| {
            all.iter().position(|n| n.title == title && (n.part.kind.is_empty() || n.device == device && !device.is_empty())).unwrap_or_else(|| {
                all.push(Node { title: title.into(), icon, device: device.into(), part: Part::default(), loose: 0 });
                all.len() - 1
            })
        };
        let when = node(&mut self.whens, &h.source, "home-assistant", "");
        let thens: Vec<(usize, u32)> = h.deeds.iter().map(|d| (node(&mut self.thens, &d.title, "home-outline", &d.device), d.no)).collect();
        let i = self.wires.iter().position(|w| w.rule == r.rule).unwrap_or_else(|| {
            self.wires.push(Wire { rule: r.rule, on: true, home: true, whens: vec![], thens: vec![], ifs: None });
            self.wires.len() - 1
        });
        let w = &mut self.wires[i];
        if !w.whens.iter().any(|e| e.node == when) {
            end(&mut w.whens, when, r.by, None);
        }
        for (n, no) in thens {
            if !w.thens.iter().any(|e| e.node == n) {
                end(&mut w.thens, n, no, None);
            }
        }
    }

    /// What is done goes beside what starts it, so that few cables cross.
    /// `own`: so many triggers are of this PC.
    fn untangle(&mut self, own: usize) {
        let mean = |i: usize| {
            let of = |home: bool| -> Vec<usize> {
                self.wires.iter().filter(|w| w.home == home).filter(|w| w.thens.iter().any(|e| e.node == i)).flat_map(|w| w.whens.iter().map(|e| e.node)).collect()
            };
            // (nothing of this PC moves because of what Home Assistant did)
            let from = Some(of(false)).filter(|f| !f.is_empty()).unwrap_or_else(|| of(true));
            if from.is_empty() {
                own as f32 - 0.5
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

    /// Where all of it is, on a board so wide.
    pub fn lay(&self, width: f32) -> Lay {
        let node = (width * 0.29).clamp(130.0, 250.0);
        let (x1, x2) = (EDGE + node, width - EDGE - node);
        let y = |i: usize| TOP + i as f32 * EACH;
        let (mut cables, mut plugs): (Vec<Cable>, Vec<Plug>) = (vec![], vec![]);
        for (i, w) in self.wires.iter().enumerate() {
            if let ([a], [b]) = (&w.whens[..], &w.thens[..]) {
                let at = hang((x1, y(a.node)), (x2, y(b.node)), 1.0);
                cables.push(Cable { wire: i, when: Some(0), then: Some(0), at });
                let marks: Vec<(Option<usize>, &Mark)> = w.ifs.iter().map(|m| (None, m)).chain(b.mark.iter().map(|m| (Some(0), m))).collect();
                let places: &[f32] = if marks.len() == 2 { &[0.3, 0.7] } else { &[0.5] };
                for ((then, m), k) in marks.into_iter().zip(places) {
                    put(&mut plugs, i, then, Some(m.clone()), |d| on(&at, (k + d).clamp(0.18, 0.82)));
                }
                continue;
            }
            if w.whens.is_empty() && w.thens.is_empty() {
                continue;
            }
            // several ends: they meet in one place
            let all: Vec<f32> = w.whens.iter().chain(&w.thens).map(|e| y(e.node)).collect();
            let mid = ((x1 + x2) / 2.0, all.iter().sum::<f32>() / all.len() as f32 + 12.0);
            put(&mut plugs, i, None, w.ifs.clone(), |d| (mid.0 - (x2 - x1) * 0.08, mid.1 + d * 340.0));
            let hub = plugs.last().map_or(mid, |p| p.at);
            for (n, e) in w.whens.iter().enumerate() {
                cables.push(Cable { wire: i, when: Some(n), then: None, at: hang((x1, y(e.node)), hub, 0.3) });
            }
            for (n, e) in w.thens.iter().enumerate() {
                let at = hang(hub, (x2, y(e.node)), 0.3);
                cables.push(Cable { wire: i, when: None, then: Some(n), at });
                if let Some(m) = &e.mark {
                    put(&mut plugs, i, Some(n), Some(m.clone()), |d| on(&at, (0.62 + d).clamp(0.3, 0.8)));
                }
            }
        }
        let low = cables.iter().flat_map(|c| (0..=10).map(|k| on(&c.at, k as f32 / 10.0).1)).chain(plugs.iter().map(|p| p.at.1 + 6.0)).fold(0.0, f32::max);
        let rows = self.whens.len().max(self.thens.len()).max(1);
        Lay { height: (TOP + (rows as f32 - 0.5) * EACH + 12.0).max(low + 22.0), node, cables, plugs }
    }
}

/// How a cable hangs between two places.
fn hang(a: Point, b: Point, slack: f32) -> [Point; 4] {
    let (w, sag) = (b.0 - a.0, (26.0 + (b.1 - a.1).abs() * 0.12) * slack);
    [a, (a.0 + 0.35 * w, a.1 + sag), (a.0 + 0.65 * w, b.1 + sag), b]
}

/// The place so far along a cable.
pub fn on(c: &[Point; 4], t: f32) -> Point {
    let u = 1.0 - t;
    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    (0..4).fold((0.0, 0.0), |s, i| (s.0 + k[i] * c[i].0, s.1 + k[i] * c[i].1))
}

/// The same curve in short pieces.
pub fn dotted(c: &[Point; 4]) -> String {
    let (dash, gap) = (7.0, 8.0);
    let (mut out, mut gone, mut last) = (format!("M {:.1} {:.1}", c[0].0, c[0].1), 0.0, c[0]);
    let mut draws = true;
    for k in 1..=600 {
        let p = on(c, k as f32 / 600.0);
        gone += (p.0 - last.0).hypot(p.1 - last.1);
        last = p;
        if gone >= if draws { dash } else { gap } {
            out += &format!(" {} {:.1} {:.1}", if draws { "L" } else { "M" }, p.0, p.1);
            (gone, draws) = (0.0, !draws);
        }
    }
    out
}

fn wide(m: &Option<Mark>) -> f32 {
    m.as_ref().map_or(16.0, |m| m.label.chars().count() as f32 * 6.8 + 42.0)
}

/// A connector goes where no other one is yet, close to where it belongs.
fn put(plugs: &mut Vec<Plug>, wire: usize, then: Option<usize>, mark: Option<Mark>, place: impl Fn(f32) -> Point) {
    let free = |at: &Point| plugs.iter().all(|p| (p.at.1 - at.1).abs() >= APART || (p.at.0 - at.0).abs() >= (wide(&p.mark) + wide(&mark)) / 2.0 + 4.0);
    let at = (0..=14).map(|i| (i + 1) / 2 * if i % 2 == 0 { -1 } else { 1 }).map(|i| place(i as f32 * 0.06)).find(free).unwrap_or_else(|| place(0.0));
    plugs.push(Plug { wire, then, at, mark });
}

impl Lay {
    /// The automation whose cable or connector is here.
    pub fn hit(&self, (x, y): Point) -> Option<usize> {
        let on_plug = |p: &&Plug| (p.at.0 - x).abs() <= wide(&p.mark) / 2.0 && (p.at.1 - y).abs() <= 14.0;
        if let Some(p) = self.plugs.iter().rev().find(on_plug) {
            return Some(p.wire);
        }
        let far = |c: &Cable| (0..=60).map(|k| on(&c.at, k as f32 / 60.0)).map(|p| (p.0 - x).hypot(p.1 - y)).fold(f32::MAX, f32::min);
        self.cables.iter().map(|c| (far(c), c.wire)).filter(|c| c.0 <= NEAR).min_by(|a, b| a.0.total_cmp(&b.0)).map(|c| c.1)
    }

    /// The way of a run: from what started it to each thing it did, or to the condition where it stopped.
    pub fn sparks(&self, b: &Board, run: &Run) -> Vec<Vec<Point>> {
        let Some((i, w)) = b.wires.iter().enumerate().find(|(_, w)| w.rule == run.rule) else { return vec![] };
        let when = w.whens.iter().position(|e| e.parts.contains(&run.by)).unwrap_or(0);
        let mine = |c: &&Cable| c.wire == i;
        let first = self.cables.iter().filter(mine).find(|c| c.when == Some(when));
        let Some(first) = first else { return vec![] };
        let along = |c: &Cable, to: f32| (0..=30).map(|k| on(&c.at, to * k as f32 / 30.0)).collect::<Vec<_>>();
        if run.stop.is_some() {
            // (one cable goes on behind the condition)
            let gate = self.plugs.iter().find(|p| p.wire == i && p.then.is_none()).map(|p| p.at.0);
            let part = |x: f32| (x - first.at[0].0) / (first.at[3].0 - first.at[0].0);
            // (a cable goes nearly evenly to the right)
            let to = gate.map_or(1.0, |x| (0..=100).map(|k| k as f32 / 100.0).find(|t| on(&first.at, *t).0 >= x - 0.5).unwrap_or(part(x))).clamp(0.05, 1.0);
            return vec![along(first, to)];
        }
        if first.then.is_some() {
            return if run.did.is_empty() { vec![along(first, 0.5)] } else { vec![along(first, 1.0)] };
        }
        let start = along(first, 1.0);
        let ends = self.cables.iter().filter(mine).filter(|c| c.then.is_some_and(|n| w.thens[n].parts.iter().any(|p| run.did.contains(p))));
        let all: Vec<Vec<Point>> = ends.map(|c| start.iter().copied().chain(along(c, 1.0)).collect()).collect();
        if all.is_empty() {
            vec![start]
        } else {
            all
        }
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
    /// It is one of Home Assistant. `rule`, `by` and `did` are then made of its names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home: Option<HomeRun>,
    #[serde(skip)]
    pub runs: bool,
    #[serde(skip)]
    pub no: u64,
}

/// What an automation of Home Assistant did with devices that this PC knows.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeRun {
    pub run: String,
    pub name: String,
    pub source: String,
    pub page: String,
    pub deeds: Vec<Deed>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Deed {
    pub no: u32,
    pub device: String,
    pub title: String,
}

/// So many are remembered.
pub const MOST_RUNS: usize = 40;
/// Of these so many of Home Assistant, and of each automation there. (Some of them run all the time.)
const MOST_HOME: usize = 20;
const MOST_OF_ONE: usize = 3;

/// A number for a name of Home Assistant. No automation of this PC has one so high.
fn number_of(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193)) | 0x8000_0000
}

/// What became of a device, named like the action that does it.
fn became(c: &Cause, name: &str, d: &Device) -> String {
    let state = d.state.as_deref().unwrap_or("");
    let does = match (d.kind.as_str(), state, d.on) {
        _ if !c.turned => "Changed",
        ("cover" | "valve", "open" | "opening", _) => "Open",
        ("cover" | "valve", "closed" | "closing", _) => "Close",
        ("lock", "locked" | "locking", _) => "Lock",
        ("lock", "unlocked" | "unlocking" | "open" | "opening", _) => "Unlock",
        ("media_player", "playing", _) => "Play",
        ("media_player", "paused", _) => "Pause",
        ("light" | "switch" | "input_boolean" | "fan" | "humidifier" | "media_player", _, Some(true)) => "Turn On",
        ("light" | "switch" | "input_boolean" | "fan" | "humidifier" | "media_player", _, Some(false)) => "Turn Off",
        ("scene" | "script" | "button" | "input_button", ..) => "Run",
        _ => "Changed",
    };
    format!("{name}: {does}")
}

/// Notes what an automation of Home Assistant did: `name` and `d` are the device now. What one run did is one entry.
pub fn note_home(all: &mut Vec<Run>, c: &Cause, name: &str, d: &Device, at: i64) {
    let title = became(c, name, d);
    let deed = Deed { no: number_of(&format!("{} {title}", c.id)), device: c.id.clone(), title };
    let i = all.iter().position(|r| r.home.as_ref().is_some_and(|h| h.run == c.run));
    let i = i.unwrap_or_else(|| {
        let home = HomeRun { run: c.run.clone(), name: c.name.clone(), source: c.source.clone(), page: c.page.clone(), deeds: vec![] };
        let no = all.iter().map(|r| r.no).max().unwrap_or(0) + 1;
        note(all, Run { at, rule: number_of(&c.by), by: number_of(&c.source), why: format!("By {} in Home Assistant", c.name), home: Some(home), no, ..Default::default() });
        0
    });
    let r = &mut all[i];
    let Some(h) = r.home.as_mut().filter(|h| h.deeds.iter().all(|o| o.no != deed.no)) else { return };
    // (that it changed says less than what became of it)
    if deed.title.ends_with(": Changed") && h.deeds.iter().any(|o| o.device == deed.device) {
        return;
    }
    h.deeds.push(deed);
    r.did = h.deeds.iter().map(|d| d.no).collect();
    r.what = what(&h.deeds.iter().map(|d| d.title.clone()).collect::<Vec<_>>());
}

/// Adds the newest one. The same that did nothing again and again is there once.
pub fn note(all: &mut Vec<Run>, r: Run) {
    if r.stop.is_some() {
        all.retain(|o| (o.rule, o.by, o.stop) != (r.rule, r.by, r.stop));
    }
    all.insert(0, r);
    let (mut home, mut of) = (0, std::collections::HashMap::new());
    all.retain(|r| {
        if r.home.is_none() {
            return true;
        }
        home += 1;
        let n = of.entry(r.rule).or_insert(0);
        *n += 1;
        home <= MOST_HOME && *n <= MOST_OF_ONE
    });
    all.truncate(MOST_RUNS);
}

/// "2 things were done": the names of the first ones, and how many more.
pub fn what(titles: &[String]) -> String {
    match titles {
        [] => String::new(),
        [a] => a.clone(),
        // (names stay as they are)
        [a, b] if b.contains(": ") => format!("{a}, {b}"),
        [a, b] => format!("{a}, {}", small(b)),
        [a, rest @ ..] => format!("{a} and {} more", rest.len()),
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
    format!("When {}{ifs}, {}.", list(&r.when, Section::When, "or"), list(&r.then, Section::Do, "and then"))
}

/// An automation of Home Assistant as a sentence: what it did here.
pub fn home_sentence(h: &HomeRun) -> String {
    let own = ["At a", "At r", "It i", "The "].iter().any(|w| h.source.starts_with(w));
    let source = if own { small(&h.source) } else { h.source.clone() };
    let all: Vec<String> = h
        .deeds
        .iter()
        .map(|d| match d.title.rsplit_once(": ") {
            Some((name, "Changed")) => format!("change {name}"),
            Some((name, does)) => format!("{} {name}", does.to_lowercase()),
            None => d.title.clone(),
        })
        .collect();
    let (last, rest) = all.split_last().map_or(("...", &[][..]), |(l, r)| (l.as_str(), r));
    let and = if rest.is_empty() { "" } else { " and " };
    format!("When {source}, {}{and}{last}.", rest.join(", "))
}

/// The triggers and the actions of an automation, each by itself. True: it is a trigger.
pub fn ends(r: &Rule) -> Vec<(bool, Part)> {
    let mut all = vec![];
    done(&r.then, &[], &mut all);
    r.when.iter().filter(|p| !p.off).map(|p| (true, p.clone())).chain(all.into_iter().map(|a| (false, a.0.clone()))).collect()
}

/// The name for one that was made with a cable.
pub fn name(when: &Node, then: &Node) -> String {
    capital(&format!("{}, {}", when.title, deed(&then.part, &then.title))).chars().take(60).collect()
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
        vec![a, b]
    }

    #[test]
    fn what_is_on_the_board() {
        let b = Board::of(&rules(), &Loose::default(), &World::default(), &[]);
        // the same trigger and the same action are there once
        assert_eq!((b.whens.len(), b.thens.len()), (2, 3));
        assert_eq!(b.wires[0].thens[0].mark.as_ref().unwrap().label, "10 Min");
        assert_eq!(b.wires[1].thens[0].mark.as_ref().unwrap().label, "3 Ways");
        assert_eq!(b.wires[1].thens[2].mark, None);
        assert_eq!(b.wires[1].ifs, None);
        assert_eq!(b.wires[1].whens[0].node, 1);
        let l = b.lay(760.0);
        assert_eq!((l.cables.len(), l.plugs.len()), (1 + 5, 2 + 3));
        for (i, a) in l.plugs.iter().enumerate() {
            assert!(l.plugs[..i].iter().all(|b| (a.at.0 - b.at.0).abs() > 40.0 || (a.at.1 - b.at.1).abs() >= APART), "{:?}", l.plugs);
            assert_eq!(l.hit(a.at), Some(a.wire));
        }
        assert_eq!(l.hit(on(&l.cables[0].at, 0.1)), Some(0));
        assert_eq!(l.hit((10.0, 10.0)), None);
        assert!(Board::of(&[], &Loose::default(), &World::default(), &[]).lay(400.0).cables.is_empty());
    }

    #[test]
    fn some_lie_there_without_a_cable() {
        let mut l = Loose::default();
        let a = l.add(true, 9, p(7, "idle", "for")).unwrap();
        let b = l.add(false, 9, p(7, "mute", "off")).unwrap();
        let c = l.add(false, 0, p(0, "monitors", "off")).unwrap();
        assert_eq!((a, b, c), (1, 1, 2));
        let board = Board::of(&rules(), &l, &World::default(), &[]);
        // one that an automation has too is there once
        assert_eq!((board.whens.len(), board.thens.len()), (3, 4));
        assert_eq!((board.whens[2].loose, board.thens[3].loose, board.wires.len()), (1, 1, 2));
        assert_eq!((board.at(true, 2).count(), board.at(true, 0).count()), (0, 2));
        assert_eq!(l.take(false, 1).map(|t| (t.0, t.1.kind)), Some((1, "mute".into())));
        assert_eq!((l.take(false, 1), l.then.len()), (None, 1));
        assert_eq!(ends(&rules()[1]).iter().map(|e| (e.0, e.1.no)).collect::<Vec<_>>(), [(true, 1), (true, 2), (false, 4), (false, 5), (false, 6)]);
        let again: Loose = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!((again, serde_json::from_str::<Loose>("{}").unwrap()), (l.clone(), Loose::default()));
        let only = Board::of(&[], &l, &World::default(), &[]).lay(700.0);
        assert!(only.cables.is_empty() && only.height > TOP);
    }

    #[test]
    fn where_a_run_went() {
        let b = Board::of(&rules(), &Loose::default(), &World::default(), &[]);
        let l = b.lay(760.0);
        let run = |rule, by, did: &[u32], stop| Run { rule, by, did: did.to_vec(), stop, ..Default::default() };
        // it stops at the condition
        let s = l.sparks(&b, &run(1, 1, &[], Some(2)));
        let (end, gate) = (s[0].last().unwrap(), l.plugs[0].at);
        assert!((end.0 - gate.0).abs() < 8.0 && (end.1 - gate.1).abs() < 8.0, "{end:?} {gate:?}");
        // one for each thing that was done, from the trigger that began it
        let s = l.sparks(&b, &run(2, 2, &[4, 6], None));
        assert_eq!((s.len(), s[0][0].1), (2, TOP));
        assert!(l.sparks(&b, &run(9, 1, &[], None)).is_empty());
    }

    #[test]
    fn automations_of_home_assistant() {
        let lamp = |on| Device { kind: "light".into(), on: Some(on), ..Default::default() };
        let cause = |run: &str, by: &str, id: &str, turned| Cause {
            id: id.into(),
            turned,
            run: run.into(),
            by: by.into(),
            name: by.into(),
            source: "Door changes".into(),
            page: "/x".into(),
        };
        let mut all = vec![];
        note_home(&mut all, &cause("1", "a", "l1", true), "Lamp", &lamp(true), 5);
        note_home(&mut all, &cause("1", "a", "l1", false), "Lamp", &lamp(true), 5);
        note_home(&mut all, &cause("1", "a", "l2", false), "Desk", &lamp(true), 6);
        assert_eq!((all.len(), all[0].what.as_str(), all[0].did.len()), (1, "Lamp: Turn On, Desk: Changed", 2));
        assert_eq!(home_sentence(all[0].home.as_ref().unwrap()), "When Door changes, turn on Lamp and change Desk.");
        let b = Board::of(&rules(), &Loose::default(), &World::default(), &all);
        let w = b.wires.last().unwrap();
        assert!(w.home && w.whens.len() == 1 && w.thens.len() == 2);
        assert_eq!(b.lay(760.0).sparks(&b, &all[0]).len(), 2);
        // one that runs all the time does not push out the others
        note(&mut all, Run { rule: 1, ..Default::default() });
        for i in 0..100 {
            note_home(&mut all, &cause(&format!("r{i}"), &format!("b{}", i % 9), "l1", true), "Lamp", &lamp(i % 2 == 0), 7);
        }
        assert_eq!((all.len(), all.iter().filter(|r| r.rule == 1).count()), (21, 1));
        assert!(all.iter().all(|r| all.iter().filter(|o| o.home.is_some() && o.rule == r.rule).count() <= 3));
        // it is kept
        let again: Vec<Run> = serde_json::from_str(&serde_json::to_string(&all).unwrap()).unwrap();
        assert_eq!(again[0].home, all[0].home);
    }

    #[test]
    fn in_words() {
        let r = rules();
        assert_eq!(sentence(&r[0], &World::default()), "When the PC is locked, if the PC is in use, wait 10 minutes and then turn off the monitors.");
        let mut all = vec![];
        let run = |at, stop| Run { at, rule: 1, by: 1, stop, ..Default::default() };
        for r in [run(1, Some(2)), run(2, None), run(3, Some(2)), run(4, None)] {
            note(&mut all, r);
        }
        assert_eq!(all.iter().map(|r| r.at).collect::<Vec<_>>(), [4, 3, 2]);
        assert_eq!(what(&["Lock the PC".into(), "Toggle mute".into()]), "Lock the PC, toggle mute");
    }
}
