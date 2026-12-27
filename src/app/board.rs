//! Settings > Automations > Patch Bay (core/patch.rs): what is on the board, what the mouse does there, and what moves.

use crate::app::auto::TRY;
use crate::app::autoedit::{clock, AutoAct, Before};
use crate::app::boarddraw::{self as draw, Canvas, Card, Colors, Masks, Tag};
use crate::app::designer::{model, renew};
use crate::app::look;
use crate::app::state::App;
use crate::app::theme;
use crate::app::ui::{s, PAGE_AUTO};
use crate::{AutoField, AutoLine, BoardRun, BoardShelf, BoardView, MenuItem, PictureLevels, SettingsWindow};
use slint::{Color, ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::time::Instant;
use windowsill::core::appearance::mix;
use windowsill::core::auto::{Group, Join, Part, Place, Rule, Section, Slot, MOST_RULES};
use windowsill::core::choose::{Field, Key, What, World};
use windowsill::core::patch::{self, places, Board, Goal, Is, Lay, Loose, Mark, Point, Run, Spot, Wire, COLORS, EACH, TOP};
use windowsill::core::picture::Way;
use windowsill::core::rope::{meet, Net, USUAL};
use windowsill::core::settings::Settings;

/// So many of the last runs are shown.
const RUNS: usize = 12;
/// The group of the automations that are made here.
const GROUP: &str = "Patch Bay";
/// A step of the cables, in seconds.
const STEP: f32 = 1.0 / 60.0;
/// How fast a card gets to its new place: as fast as the cables that are plugged in there (core/rope.rs).
const GLIDE: f32 = 0.3;
/// So much of a cable a spark goes along each second.
const SPEED: f32 = 0.75;
/// So long a card stays lit once something reached it, and a message is shown.
const LIT_S: f32 = 0.9;
const SAID_S: f32 = 5.0;
/// This far the mouse moves before something is dragged, and this far from a cable it is still meant.
const DRAG: f32 = 5.0;
const NEAR: f32 = 12.0;
const REACH: f32 = 28.0;
/// So much of the board there is below the cards, for the last runs, and so long the name of a card may be.
const GROUND: f32 = 1600.0;
const MOST_NAME: usize = 60;
/// So much of the board there is below its lowest cable, at least.
const BELOW: f32 = 24.0;
/// So long the mouse stays on a card before the others step back, how long that takes, and how far they do.
const LOOKS_S: f32 = 0.12;
const VEIL_S: f32 = 0.14;
const VEIL: f32 = 0.69;
/// While only a wait counts down, it is drawn this often.
const COUNT_MS: u128 = 200;
/// So many changes can be undone. What is typed or slid within this time is one of them.
const MOST_PAST: usize = 50;
const ONE_EDIT_S: f32 = 1.5;
/// The board can be made as small as this.
const LEAST_SCALE: f32 = 0.5;

/// What is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Sel {
    #[default]
    Nothing,
    Wire(u32),
    /// A trigger (or an action), and its number.
    Card(bool, u32),
    /// A box on a cable: the automation, and the part.
    Box(u32, u32),
}

/// What is below the mouse.
#[derive(Debug, Clone, Copy, PartialEq)]
enum On {
    Play(bool, usize),
    Card(bool, usize),
    Socket(bool, usize),
    /// Of this cable, the box with this part. True: it can be taken off.
    Box(usize, u32, bool),
    Join(usize),
    /// The splitter of this cable.
    Splitter(usize),
    /// A cable, and the end of it that is near.
    Rope(usize, Option<(bool, usize)>),
}

/// What the mouse holds.
enum Grab {
    Pressed(Point, Option<On>),
    /// The other end of a new cable, which comes from this trigger (or action).
    New(bool, u32, Net),
    /// This end of a cable that was there.
    End(u32, bool, usize),
    /// A box from a cable.
    Box(u32, u32),
    /// One from the shelf: which.
    Shelf(usize),
    /// The middle of a cable.
    Swing(u32),
    /// The place where the triggers of a cable meet (or its splitter).
    Knot(u32, bool),
    /// A card, and how far from its middle it was taken.
    Card(bool, u32, f32),
}

/// How everything was before (or after) a change.
#[derive(Clone)]
struct Past {
    rules: Vec<Rule>,
    loose: Loose,
    cards: [Vec<u32>; 2],
}

impl Past {
    fn same(&self, o: &Past) -> bool {
        self.rules == o.rules && self.loose == o.loose
    }
}

/// How far along a cable its boxes are, those on the way to each action, and the word that it is off.
#[derive(Debug, Clone, Default)]
struct Along {
    main: Vec<f32>,
    ends: Vec<Vec<f32>>,
    off: Option<f32>,
}

/// Where something new goes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum To {
    Board,
    /// To the other end of a new cable from here.
    Plug(bool, u32),
    /// To what starts (or is done by) this automation too.
    Join(u32),
    /// Onto its cable, or into a box there.
    Box(u32, Goal),
}

/// What is being added.
struct Adds {
    section: Section,
    to: To,
    search: String,
}

/// Something that goes along a cable.
struct Spark {
    rule: u32,
    /// The number of the run. It goes on only as far as that has come.
    run: u64,
    /// The trigger it comes from, and how far it is on the way to where several meet.
    from: usize,
    way: f32,
    /// How far along the cable, past how many boxes, and for how long at the next one.
    at: f32,
    past: usize,
    waits: f32,
    /// It comes no further than this.
    stop: Option<f32>,
    /// It has split up, and goes to each of these.
    split: bool,
    sent: Vec<Sent>,
}

impl Spark {
    /// It stands at boxes, and goes on only once these are done.
    fn is_waiting(&self) -> bool {
        match self.split {
            true => self.sent.iter().all(|a| a.waits > 1.5),
            false => self.waits > 1.5,
        }
    }
}

/// What still moves on the board.
#[derive(Clone, Copy, PartialEq)]
enum Moves {
    No,
    /// Only the time that is left of a wait.
    Slowly,
    Fast,
}

/// A part of a spark, on its way to one of the actions: how far it is, past how many boxes, and for how long at the next.
struct Sent {
    end: usize,
    at: f32,
    past: usize,
    waits: f32,
}

/// A card as it is drawn.
#[derive(Debug, Clone, PartialEq)]
struct Face {
    title: String,
    icon: String,
    color: u32,
    on: bool,
    gap: bool,
    /// All its automations are off.
    off: bool,
}

/// A box, and what its lamp shows.
type Lamped = (Mark, Option<bool>);

/// A cable as it is drawn: its boxes with what their lamps show, those on the way to each action, and what is in it.
#[derive(Debug, Clone, PartialEq)]
struct Line {
    color: u32,
    boxes: Vec<Lamped>,
    ends: Vec<Vec<Lamped>>,
    tips: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
struct Skin {
    faces: [Vec<Face>; 2],
    lines: Vec<Line>,
}

/// A cable with all that is on it, where it is drawn.
#[derive(Default)]
struct Hung {
    rule: u32,
    rope: (Vec<Vec<Point>>, u32, bool),
    plugs: Vec<(Point, u32)>,
    splitter: Option<(Point, u32, bool)>,
    join: Option<(&'static str, Point, u32, bool)>,
    tags: Vec<Tag>,
    off: Option<Point>,
}

fn paint(to: &mut Canvas, all: &[&Hung], c: &Colors) {
    let ropes: Vec<_> = all.iter().map(|h| h.rope.clone()).collect();
    to.ropes(&ropes, c);
    all.iter().flat_map(|h| &h.plugs).for_each(|p| to.plug(p.0, p.1, c));
    for (at, color, over) in all.iter().filter_map(|h| h.splitter) {
        to.socket(at, c.dark, over);
        to.plug(at, color, c);
    }
    all.iter().filter_map(|h| h.off).for_each(|at| to.join("OFF", at, 0x8b979d, false, c));
    all.iter().flat_map(|h| &h.tags).for_each(|t| to.tag(t, c));
    all.iter().filter_map(|h| h.join).for_each(|(word, at, color, over)| to.join(word, at, color, over, c));
}

/// "4:05", or "22 Sec".
fn left(ms: u64) -> String {
    let s = ms.div_ceil(1000);
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, s) => format!("{s} Sec"),
        (0, m, s) => format!("{m}:{s:02}"),
        (h, m, s) => format!("{h}:{m:02}:{s:02}"),
    }
}

/// What the cards looked like when they were last drawn, to draw them only when that has changed.
#[derive(PartialEq, Clone, Default)]
struct Drawn {
    skin: Skin,
    size: (i32, i32),
    zoom: f32,
    dark: bool,
    chosen: Option<(bool, usize)>,
    goals: Vec<(bool, usize)>,
    over: Option<(bool, usize)>,
    down: Option<(bool, usize)>,
    lit: Vec<(bool, usize, u32)>,
    ys: [Vec<(u32, f32)>; 2],
    held: Option<u32>,
}

#[derive(Default)]
pub struct Bay {
    sel: Sel,
    /// Its settings are shown, and where it was clicked.
    open: bool,
    clicked: Point,
    /// Goes up when something else is chosen: what is typed in below belongs to that.
    serial: i32,
    /// Something was typed in for the one with this number.
    typed: i32,
    opened: bool,
    run: Option<u64>,
    /// It is new: it comes into view.
    seek: bool,
    board: Board,
    lay: Lay,
    /// How high the board is: at least as high as what is seen of it. And how far down there is something on it.
    tall: f32,
    low: f32,
    /// It was made smaller: 1 is as large as it is. 0: not looked at yet.
    scale: f32,
    /// How far down the cards are, by their number, while they move to their place.
    ys: [Vec<(u32, f32)>; 2],
    /// The order the cards are to be in, on both sides.
    order: Option<[Vec<u32>; 2]>,
    along: Vec<Along>,
    skin: Skin,
    nets: Vec<(u32, Net)>,
    /// Cables that fall off the board, with their color.
    falls: Vec<(Net, u32)>,
    grab: Option<Grab>,
    mouse: Point,
    over: Option<On>,
    /// For how long it is there.
    looks: f32,
    /// These automations are looked at, and how far the others have stepped back.
    focus: Vec<u32>,
    veil: f32,
    /// What can be undone, what can be done again, and how everything was after the last change.
    past: Vec<Past>,
    next: Vec<Past>,
    now: Option<Past>,
    /// How it was before the card the mouse holds was taken.
    before: Option<Past>,
    /// When something was typed in the last time, and for what; and the time before that.
    edit: Option<(i32, Instant)>,
    edited: Option<(i32, Instant)>,
    /// What can be done with what was clicked with the right button, where that is, and its number.
    menu: Vec<MenuItem>,
    menu_no: i32,
    adds: Option<Adds>,
    sparks: Vec<Spark>,
    dots: Vec<(Point, f32)>,
    /// Cards something has just reached, and for how long still.
    lit: Vec<(u32, f32)>,
    said: Option<(String, f32)>,
    /// The action that is tried out from its card.
    tried: u32,
    last: Option<Instant>,
    shown: Option<Instant>,
    rest: f32,
    masks: Masks,
    drawn: Drawn,
    back: Vec<u8>,
    /// How the empty board was last drawn.
    ground: (f32, bool),
}

#[derive(Debug, Clone)]
pub enum BayAct {
    /// The mouse on the board.
    Down(f32, f32),
    Move(f32, f32),
    Up(f32, f32),
    Leave,
    /// A box on the shelf: pressed, dragged, let go (0 to 2), and where on the board that is.
    Shelf(usize, i32, f32, f32),
    /// The right button.
    Menu(f32, f32),
    Pick(i32),
    Undo,
    Redo,
    /// Smaller (-1), larger (1), or as it was (0).
    Zoom(i32),
    /// A moment later.
    Frame,
    /// A new trigger, or a new action.
    Add(bool),
    Search(String),
    Kind(usize),
    CloseAdd,
    Run(usize),
    Try,
    Open,
    On(bool),
    /// How its triggers belong together.
    Join(usize),
    /// The wait ends once the trigger is over.
    Ends(bool),
    /// The wait gets a condition of its own, or loses it.
    Only(bool),
    /// The cable goes, what starts it and what it does stay on the board.
    Unplug,
    Delete,
    /// The settings of what is chosen.
    Close,
    /// The name of its card or its automation, while it is typed.
    Named(i32, String),
}

fn color(c: u32) -> Color {
    Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn section(left: bool) -> Section {
    if left {
        Section::When
    } else {
        Section::Do
    }
}

const WHENS: Place = Place { of: 0, slot: Slot::When };

fn far(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The boxes on the shelf.
const SHELF: [&str; 3] = ["Wait", "If...", "And / Or"];
const WAIT: usize = 0;
/// (these open the window with all there is)
const IF: usize = 1;

fn new_wait() -> Part {
    Part { kind: "wait".into(), is: "minutes".into(), number: Some(5.0), ..Default::default() }
}

/// Where a part of a cable belongs.
fn section_on_cable(p: &Part) -> Section {
    if matches!(p.kind.as_str(), "wait" | "await") {
        Section::Do
    } else {
        Section::Ifs
    }
}

impl Bay {
    fn node_of(&self, left: bool, card: u32) -> Option<usize> {
        self.board.nodes(left).iter().position(|n| n.card == card)
    }

    fn net(&self, rule: u32) -> Option<&Net> {
        self.nets.iter().find(|n| n.0 == rule).map(|n| &n.1)
    }

    fn net_mut(&mut self, rule: u32) -> Option<&mut Net> {
        self.nets.iter_mut().find(|n| n.0 == rule).map(|n| &mut n.1)
    }

    /// The automation that is chosen, or whose box is.
    fn chosen(&self) -> Option<u32> {
        match self.sel {
            Sel::Wire(r) | Sel::Box(r, _) => Some(r),
            _ => None,
        }
    }

    fn choose(&mut self, sel: Sel) {
        if self.sel != sel {
            self.serial += 1;
            self.sel = sel;
        }
        self.open = false;
        self.run = None;
        self.seek = false;
        self.said = None;
    }

    /// The same, and shows its settings.
    fn open(&mut self, sel: Sel) {
        self.choose(sel);
        self.open = sel != Sel::Nothing;
    }

    fn say(&mut self, t: &str) {
        self.said = Some((t.into(), SAID_S));
    }

    fn light(&mut self, card: u32) {
        self.lit.retain(|l| l.0 != card);
        self.lit.push((card, LIT_S));
    }

    /// The boxes of a cable, and where they are.
    fn boxes(&self, wire: usize) -> Vec<(&Mark, Point)> {
        let (Some(w), Some(l)) = (self.board.wires.get(wire), self.skin.lines.get(wire)) else { return vec![] };
        let Some(net) = self.net(w.rule) else { return vec![] };
        let Some(on) = self.along.get(wire) else { return vec![] };
        let main = l.boxes.iter().zip(&on.main).map(|(m, at)| (&m.0, net.on(0, *at)));
        let ends = l.ends.iter().zip(&on.ends).enumerate().flat_map(|(i, (all, on))| all.iter().zip(on).map(move |(m, at)| (&m.0, net.on(net.rope_of(false, i), *at))));
        main.chain(ends).collect()
    }

    fn scale(&self) -> f32 {
        if self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }

    /// How far down the middle of a card is drawn.
    fn y(&self, left: bool, i: usize) -> f32 {
        self.ys[!left as usize].get(i).map_or_else(|| self.lay.middle(left, i), |y| y.1)
    }

    /// The boxes keep clear of each other, of splitters and of the places where triggers meet: they go along their cables.
    fn spread(&mut self) {
        let mut taken: Vec<(Point, f32, f32)> = vec![];
        for w in &self.board.wires {
            let Some(n) = self.net(w.rule) else { continue };
            if w.whens.len() > 1 {
                taken.push((n.rest(0, 0.0), 46.0, 28.0));
            }
            if w.thens.len() > 1 {
                taken.push((n.rest(0, 1.0), 34.0, 34.0));
            }
        }
        let mut put = |n: &Net, rope: usize, wide: &[f32]| {
            let mut out: Vec<f32> = vec![];
            for (i, (w, want)) in wide.iter().zip(places(wide.len())).enumerate() {
                // (in their order, and with room for those after it)
                let least = out.last().map_or(0.1, |t| t + 0.04);
                let most = 0.9 - (wide.len() - 1 - i) as f32 * 0.1;
                let free = |t: &f32| {
                    let p = n.rest(rope, *t);
                    taken.iter().all(|(q, tw, th)| (q.0 - p.0).abs() > (tw + w) / 2.0 + 5.0 || (q.1 - p.1).abs() > (th + draw::BOX) / 2.0 + 5.0)
                };
                let near = (0..40).flat_map(|k| [want - k as f32 * 0.02, want + k as f32 * 0.02]).filter(|t| (least..=most).contains(t));
                let t = near.clone().find(free).or_else(|| near.clone().next()).unwrap_or(want.max(least));
                taken.push((n.rest(rope, t), *w, draw::BOX));
                out.push(t);
            }
            out
        };
        let mut all = vec![];
        for (w, l) in self.board.wires.iter().zip(&self.skin.lines) {
            let Some(n) = self.net(w.rule) else {
                all.push(Along::default());
                continue;
            };
            let wide = |all: &[Lamped]| all.iter().map(|m| patch::wide(&m.0)).collect::<Vec<_>>();
            let main = put(n, 0, &wide(&l.boxes));
            let ends = l.ends.iter().enumerate().map(|(i, all)| put(n, n.rope_of(false, i), &wide(all))).collect();
            all.push(Along { main, ends, off: None });
        }
        for (i, w) in self.board.wires.iter().enumerate().filter(|w| !w.1.on) {
            if let Some(n) = self.net(w.rule) {
                all[i].off = put(n, 0, &[46.0]).pop();
            }
        }
        self.along = all;
    }

    /// The automations that are looked at now: the others step back.
    fn looked_at(&self) -> Vec<u32> {
        if !matches!(self.grab, None | Some(Grab::Pressed(..))) {
            return vec![];
        }
        let at = |left: bool, i: usize| self.board.at(left, i).map(|w| w.rule).collect::<Vec<_>>();
        match (self.over, self.sel) {
            (Some(On::Card(left, i) | On::Play(left, i) | On::Socket(left, i)), _) if self.looks >= LOOKS_S => at(left, i),
            (_, Sel::Wire(r) | Sel::Box(r, _)) => vec![r],
            (_, Sel::Card(left, card)) => self.node_of(left, card).map(|i| at(left, i)).unwrap_or_default(),
            _ => vec![],
        }
    }

    /// The card the mouse holds is where that is, and the others make room for it.
    fn move_card(&mut self, left: bool, card: u32, y: f32) {
        let Some(i) = self.node_of(left, card) else { return };
        let last = self.board.nodes(left).len() - 1;
        let y = y.clamp(TOP - 14.0, TOP + last as f32 * EACH + 14.0);
        let to = (((y - TOP) / EACH).round().max(0.0) as usize).min(last);
        if to != i {
            let mut cards = self.board.cards();
            let side = &mut cards[!left as usize];
            let one = side.remove(i);
            side.insert(to, one);
            let faces = &mut self.skin.faces[!left as usize];
            let one = faces.remove(i);
            faces.insert(to, one);
            self.board.stay(&cards);
        }
        self.lay.held = Some((left, to, y));
        self.hang();
    }

    fn at(&self, p: Point) -> Option<On> {
        let (whens, thens) = (self.board.whens.len(), self.board.thens.len());
        for left in [true, false] {
            for i in 0..self.board.nodes(left).len() {
                if far(p, draw::play(self.lay.corner(left, i), self.lay.card, left)) <= draw::PLAY_R + 3.0 {
                    return Some(On::Play(left, i));
                }
            }
        }
        // (the chosen one lies above the others)
        let mut order: Vec<usize> = (0..self.board.wires.len()).collect();
        order.sort_by_key(|i| Some(self.board.wires[*i].rule) != self.chosen());
        for i in &order {
            let w = &self.board.wires[*i];
            let in_box = |m: &Mark, at: Point| (at.0 - p.0).abs() <= patch::wide(m) / 2.0 + 2.0 && (at.1 - p.1).abs() <= draw::BOX / 2.0 + 2.0;
            if let Some((m, _)) = self.boxes(*i).into_iter().find(|(m, at)| in_box(m, *at)) {
                return Some(On::Box(*i, m.parts.first().copied().unwrap_or(0), m.parts.len() == 1 && m.is != Is::Block));
            }
            if w.whens.len() > 1 {
                if let Some(at) = self.net(w.rule).map(|n| n.on(0, 0.0)) {
                    if (at.0 - p.0).abs() <= 25.0 && (at.1 - p.1).abs() <= 16.0 {
                        return Some(On::Join(*i));
                    }
                }
            }
            if self.net(w.rule).and_then(Net::splitter).is_some_and(|at| far(p, at) <= 18.0) {
                return Some(On::Splitter(*i));
            }
        }
        let spot = self.lay.spot(p, whens, thens);
        if let Some(Spot::Socket(left, i)) = spot {
            return Some(On::Socket(left, i));
        }
        let ropes = order.into_iter().filter_map(|i| Some((i, self.net(self.board.wires[i].rule)?.near(p)?)));
        let near = ropes.filter(|r| r.1 .0 <= NEAR).min_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
        if let Some((i, (_, rope, t))) = near {
            let w = &self.board.wires[i];
            let (whens, thens) = (w.whens.len(), w.thens.len());
            let end = match rope {
                0 if whens == 1 && t < 0.24 => Some((true, 0)),
                0 if thens == 1 && t > 0.76 => Some((false, 0)),
                0 => None,
                n if whens > 1 && n <= whens => Some((true, n - 1)),
                n => Some((false, n - 1 - if whens > 1 { whens } else { 0 })),
            };
            return Some(On::Rope(i, end));
        }
        match spot {
            Some(Spot::Card(left, i)) => Some(On::Card(left, i)),
            _ => None,
        }
    }

    /// Among the boxes that are at these places on a cable, where one goes that is let go so far along it.
    fn among(&self, wire: usize, end: Option<usize>, t: f32) -> f32 {
        let on = self.along.get(wire).and_then(|a| end.map_or(Some(&a.main), |e| a.ends.get(e)));
        let Some(on) = on.filter(|on| !on.is_empty()) else { return t };
        let (all, before) = (places(on.len()), on.iter().filter(|o| **o < t).count());
        let edge = |i: usize| if i == 0 { 0.0 } else { all.get(i - 1).copied().unwrap_or(1.0) };
        (edge(before) + if before < all.len() { all[before] } else { 1.0 }) / 2.0
    }

    /// The cable something is let go on: which one, the action whose part of it that is, how far along, and where.
    fn near(&self, p: Point, but: Option<u32>) -> Option<(usize, Option<usize>, f32, Point)> {
        let all = self.board.wires.iter().enumerate().filter(|(_, w)| Some(w.rule) != but);
        let (i, (_, rope, t)) = all.filter_map(|(i, w)| Some((i, self.net(w.rule)?.near(p)?))).filter(|r| r.1 .0 <= REACH).min_by(|a, b| a.1 .0.total_cmp(&b.1 .0))?;
        let (w, net) = (&self.board.wires[i], self.net(self.board.wires[i].rule)?);
        let end = (0..w.thens.len()).find(|e| w.thens.len() > 1 && net.rope_of(false, *e) == rope);
        let t = if rope == 0 || end.is_some() { t } else { 0.0 };
        Some((i, end, t, net.on(if end.is_some() { rope } else { 0 }, t)))
    }

    /// Where a box would go that is let go here: the cable, the place on it, and where that is on the board. A condition
    /// can go into the box of a wait.
    fn aim(&self, p: Point, section: Section) -> Option<(usize, Goal, Point)> {
        if let Some(On::Box(w, no, _)) = self.at(p).filter(|_| section == Section::Ifs) {
            if let Some((_, at)) = self.boxes(w).into_iter().find(|(m, _)| m.is == Is::Wait && m.parts == [no] && m.icon != "timer-sand") {
                return Some((w, Goal::Wait(no), at));
            }
        }
        self.near(p, None).map(|(w, end, t, at)| (w, Goal::Cable(end, self.among(w, end, t)), at))
    }

    /// The cards a cable can go to from here.
    fn goals(&self) -> Option<bool> {
        match &self.grab {
            Some(Grab::New(left, ..)) => Some(!left),
            Some(Grab::End(_, left, _)) => Some(*left),
            _ => None,
        }
    }

    fn goal(&self) -> Option<usize> {
        let side = self.goals()?;
        self.lay.goal(self.mouse, side, self.board.nodes(side).len())
    }

    /// Lets the cables be plugged in where the cards are now.
    fn hang(&mut self) {
        let first = self.nets.is_empty() && self.falls.is_empty();
        let ends = |lay: &Lay, w: &Wire| {
            let at = |left: bool, all: &[patch::End]| all.iter().map(|e| lay.socket(left, e.node)).collect::<Vec<_>>();
            (at(true, &w.whens), at(false, &w.thens))
        };
        let mut old = std::mem::take(&mut self.nets);
        let mut meets: Vec<Point> = vec![];
        for (i, w) in self.board.wires.iter().enumerate() {
            let (a, b) = ends(&self.lay, w);
            let same = self.board.wires[..i].iter().filter(|o| ends(&self.lay, o) == (a.clone(), b.clone())).count();
            // (several boxes on the way to one action need more room, if there is enough before it)
            let crowded = w.whens.len() > 1 && !w.marks.is_empty();
            let far_off = if !crowded && w.thens.iter().any(|e| e.marks.len() > 1) { 0.44 } else { USUAL[1].0 };
            // (the splitters of several between the same places do not lie on each other)
            let usual = [USUAL[0], (far_off, same as f32 * 26.0)];
            let mut knots = [0, 1].map(|i| w.knots[i].unwrap_or(usual[i]));
            if let Some(Grab::Knot(rule, left)) = self.grab {
                if let Some(n) = old.iter().find(|n| n.0 == rule && rule == w.rule) {
                    knots[!left as usize] = n.1.knot(left);
                }
            }
            // (and what nobody has put somewhere keeps clear of the others)
            for (k, _) in [w.whens.len() > 1, w.thens.len() > 1].into_iter().enumerate().filter(|m| m.1) {
                let at = meet(&a, &b, knots[k]);
                let free = |by: &f32| meets.iter().all(|m| (m.0 - at.0).abs() > 50.0 || (m.1 - at.1 - by).abs() > 38.0) && (30.0..self.tall - 30.0).contains(&(at.1 + by));
                let by = if w.knots[k].is_some() { None } else { [0.0, 42.0, -42.0, 84.0, -84.0].into_iter().find(free) };
                knots[k].1 += by.unwrap_or(0.0);
                meets.push((at.0, at.1 + by.unwrap_or(0.0)));
            }
            let kept = old.iter().position(|n| n.0 == w.rule).map(|at| old.remove(at).1);
            let net = kept.and_then(|mut n| n.plug(&a, &b, knots, self.tall).then_some(n)).unwrap_or_else(|| {
                let mut n = Net::new(&a, &b, same as f32 * 26.0, knots, self.tall);
                if first {
                    n.settle();
                }
                n
            });
            self.nets.push((w.rule, net));
        }
        for (_, mut n) in old {
            n.drop();
            self.falls.push((n, 0x8b979d));
        }
        for left in [true, false] {
            let was = std::mem::take(&mut self.ys[!left as usize]);
            let y = |(i, n): (usize, &patch::Node)| (n.card, was.iter().find(|y| y.0 == n.card).map_or(self.lay.middle(left, i), |y| y.1));
            self.ys[!left as usize] = self.board.nodes(left).iter().enumerate().map(y).collect();
        }
        self.spread();
    }

    // ---------------------------------------------------------------- what moves

    /// Some time has passed. Returns whether anything still moves, and whether what stands below has changed.
    fn step(&mut self, dt: f32, runs: &[Run], rules: &[Rule]) -> (Moves, bool) {
        self.rest = (self.rest + dt).min(3.5 * STEP);
        while self.rest >= STEP {
            self.rest -= STEP;
            let new = match &mut self.grab {
                Some(Grab::New(_, _, n)) => Some(n),
                _ => None,
            };
            for n in self.nets.iter_mut().map(|n| &mut n.1).chain(self.falls.iter_mut().map(|n| &mut n.0)).chain(new).filter(|n| n.moves()) {
                n.step();
            }
            // (the cards as fast as the cables that are plugged in there)
            for left in [true, false] {
                for (i, y) in self.ys[!left as usize].iter_mut().enumerate() {
                    let to = self.lay.middle(left, i);
                    y.1 = if (to - y.1).abs() < 0.4 { to } else { y.1 + (to - y.1) * GLIDE };
                }
            }
        }
        let slides = [true, false].into_iter().any(|left| self.ys[!left as usize].iter().enumerate().any(|(i, y)| y.1 != self.lay.middle(left, i)));
        self.looks += dt;
        let waits_to_look = matches!(self.over, Some(On::Card(..) | On::Play(..) | On::Socket(..))) && self.looks < LOOKS_S;
        let focus = self.looked_at();
        let to = if focus.is_empty() { 0.0 } else { 1.0 };
        if !focus.is_empty() {
            self.focus = focus;
        }
        let was = self.veil;
        self.veil = if to > was { (was + dt / VEIL_S).min(1.0) } else { (was - dt / VEIL_S).max(to) };
        let veils = waits_to_look || self.veil != to || was != to;
        let low = self.tall + 20.0;
        self.falls.retain(|f| f.0.high() < low);
        for (at, v) in &mut self.dots {
            *v += 900.0 * dt;
            at.1 += *v * dt;
        }
        self.dots.retain(|d| d.0 .1 < low);
        self.lit.iter_mut().for_each(|l| l.1 -= dt);
        self.lit.retain(|l| l.1 > 0.0);
        let mut sparks = std::mem::take(&mut self.sparks);
        let had = self.said.is_some();
        sparks.retain_mut(|x| self.fly(x, dt, runs, rules));
        self.sparks = sparks;
        let new = self.said.is_some() && !had;
        if let Some((_, left)) = &mut self.said {
            *left -= dt;
        }
        let over = self.said.as_ref().is_some_and(|x| x.1 <= 0.0);
        if over {
            self.said = None;
        }
        let new_net = matches!(&self.grab, Some(Grab::New(_, _, n)) if n.moves());
        let hangs = !new_net && !self.nets.iter().any(|n| n.1.moves()) && self.falls.is_empty() && self.dots.is_empty();
        let fast = !hangs || !self.lit.is_empty() || slides || veils || self.sparks.iter().any(|x| !x.is_waiting());
        let moves = match (fast, self.sparks.is_empty() && self.said.is_none()) {
            (true, _) => Moves::Fast,
            (_, false) => Moves::Slowly,
            _ => Moves::No,
        };
        (moves, new || over)
    }

    /// A spark goes on. False: it has arrived, or is stopped.
    fn fly(&mut self, x: &mut Spark, dt: f32, runs: &[Run], rules: &[Rule]) -> bool {
        let Some((wire, w)) = self.board.wires.iter().enumerate().find(|w| w.1.rule == x.rule) else { return false };
        let Some(net) = self.nets.iter().find(|n| n.0 == x.rule).map(|n| &n.1) else { return false };
        let run = runs.iter().find(|r| r.no == x.run);
        let over = run.is_none_or(|r| !r.runs);
        let did = |no: &u32| run.is_some_and(|r| r.did.contains(no));
        if w.whens.len() > 1 && x.way < 1.0 {
            x.way += dt * 2.4;
            return true;
        }
        // whether it goes on past a box, or falls down there. None: not yet
        let goes = |m: &Mark, waits: f32| match run {
            None => Some(true),
            Some(r) if m.parts.iter().any(|no| r.fell.contains(no)) => Some(false),
            Some(r) if m.parts.iter().all(|no| r.past.contains(no)) => Some(true),
            _ => (over && (m.is != Is::Wait || waits > 1.3)).then_some(true),
        };
        let many = w.thens.len() > 1;
        let (Some(line), Some(on)) = (self.skin.lines.get(wire), self.along.get(wire)) else { return false };
        if !x.split {
            let boxes = &line.boxes;
            let next = on.main.get(x.past).copied().unwrap_or(1.0);
            let end = x.stop.unwrap_or(1.0).min(next);
            if x.at < end {
                x.at = (x.at + dt * if many { SPEED * 1.6 } else { SPEED }).min(end);
                return true;
            }
            if x.stop.is_some_and(|s| s <= x.at) {
                let at = net.on(0, x.at);
                self.dots.push(((at.0, at.1 + 18.0), -90.0));
                if let Some(r) = run {
                    self.said = Some((format!("{}.", r.why.trim_end_matches('.')), SAID_S));
                }
                return false;
            }
            if let Some((m, _)) = boxes.get(x.past) {
                x.waits += dt;
                match goes(m, x.waits) {
                    Some(true) => (x.past, x.waits) = (x.past + 1, 0.0),
                    Some(false) => {
                        let at = net.on(0, x.at);
                        self.dots.push(((at.0, at.1 + 18.0), -90.0));
                        return false;
                    }
                    None => {}
                }
                return true;
            }
            x.split = true;
            x.sent = (0..w.thens.len()).map(|end| Sent { end, at: if many { 0.0 } else { 1.0 }, past: 0, waits: 0.0 }).collect();
        }
        let mut reached = vec![];
        let mut fallen = vec![];
        x.sent.retain_mut(|x| {
            let (e, rope) = (&w.thens[x.end], net.rope_of(false, x.end));
            // (those of a cable to a single action stand before it already)
            let boxes = if many { &line.ends[x.end][..] } else { &[] };
            let next = on.ends.get(x.end).filter(|_| many).and_then(|on| on.get(x.past)).copied().unwrap_or(1.0);
            if x.at < next {
                x.at = (x.at + dt * SPEED * 2.0).min(next);
                return true;
            }
            if let Some((m, _)) = boxes.get(x.past) {
                x.waits += dt;
                match goes(m, x.waits) {
                    Some(true) => (x.past, x.waits) = (x.past + 1, 0.0),
                    Some(false) => fallen.push(net.on(rope, x.at)),
                    None => {}
                }
                return goes(m, x.waits) != Some(false);
            }
            // (it waits there until it is done)
            if e.parts.iter().any(did) {
                reached.push(e.node);
                return false;
            }
            !over
        });
        self.dots.extend(fallen.into_iter().map(|at| ((at.0, at.1 + 18.0), -90.0)));
        let goes_on = !x.sent.is_empty() && rules.iter().any(|r| r.id == x.rule);
        for n in reached {
            if let Some(card) = self.board.thens.get(n).map(|n| n.card) {
                self.light(card);
            }
        }
        goes_on
    }
}

/// What an empty board could look like.
fn example(to: &mut Canvas, lay: &Lay, tall: f32, c: &Colors) {
    let card = |left, title, icon, stripe| Card {
        at: lay.corner(left, 0),
        width: lay.card,
        left,
        title,
        icon,
        stripe,
        full: 0.0,
        chosen: false,
        goal: false,
        play: false,
        down: false,
        gap: false,
        off: false,
    };
    let (a, b) = (lay.socket(true, 0), lay.socket(false, 0));
    let mut n = Net::new(&[a], &[b], 0.0, USUAL, tall);
    n.settle();
    [a, b].into_iter().for_each(|at| to.socket(at, c.dark, false));
    to.card(&card(true, "The PC is locked", "monitor-lock", COLORS[0]), c);
    to.card(&card(false, "Monitors: Turn Off", "monitor-off", 0x6db3ff), c);
    paint(to, &[&Hung { rope: (n.ropes().collect(), COLORS[0], false), plugs: vec![(a, COLORS[0]), (b, COLORS[0])], ..Default::default() }], c);
    to.veil(0.62, c);
    let at = n.on(0, 0.5);
    to.note("Example", (at.0, at.1 - 22.0), c);
}

/// What is changed in the settings beside it: the automations and their parts, or something that lies there.
struct Target {
    section: Section,
    rules: Vec<(u32, u32)>,
    loose: u32,
}

impl App {
    /// What there is, with the shortest names: the room only where two are called the same.
    fn bay_world(&self) -> World {
        let mut w = self.world();
        let bare = |label: &str| label.split(" (").next().unwrap_or(label).to_string();
        let all: Vec<String> = w.devices.iter().map(|d| bare(&d.1)).collect();
        for (d, name) in w.devices.iter_mut().zip(&all) {
            if all.iter().filter(|o| *o == name).count() == 1 {
                d.1 = name.clone();
            }
        }
        w
    }

    /// The icon of a device, or that of the kind.
    fn bay_icon(&self, icon: &str, device: &str) -> String {
        let own = Some(device).filter(|d| !d.is_empty()).and_then(|id| Some(self.icon_of(id, &self.home.device(id)?).to_string()));
        own.unwrap_or(icon.into())
    }

    fn bay_is_seen(&self) -> bool {
        self.settings.patch_bay && self.auto.editor.is_shut() && self.settings_open() && self.settings_win.as_ref().is_some_and(|w| w.get_page() == PAGE_AUTO)
    }

    /// Whether the picture of a monitor is being chosen here.
    pub(super) fn bay_pictures(&self) -> bool {
        self.bay_is_seen() && self.auto.bay.open && self.bay_part().is_some_and(|p| p.levels.is_some())
    }

    // ---------------------------------------------------------------- how it looks

    fn bay_skin(&mut self, board: &Board, world: &World) -> Skin {
        let pal = theme::palette();
        let tints = board.tints();
        let face = |left: bool, i: usize, n: &patch::Node, app: &mut App| {
            let d = Some(n.device.as_str()).filter(|d| !d.is_empty()).and_then(|id| app.home.device(id));
            let color = match (left, &d) {
                (true, _) => tints[i],
                (_, Some(d)) => look::hues(&pal, &n.device, d).0,
                _ => match n.part.kind.as_str() {
                    "nvidia" | "windows" | "normal" | "monitors" => 0x6db3ff,
                    "output" | "input" | "volume" | "mute" | "media" => 0xc79bff,
                    "power" | "lock" => 0xff8a5c,
                    "note" | "say" => 0x54d1b8,
                    _ => 0xff9cc0,
                },
            };
            // (that a device is on now does not mean that this is being done)
            let on = left && app.with_now(false, |f, _, now| f.so(&n.part, now)).flatten() == Some(true);
            let mut wires = board.at(left, i).peekable();
            let off = wires.peek().is_some() && wires.all(|w| !w.on);
            Face { title: n.title.clone(), icon: app.bay_icon(n.icon, &n.device), color, on, gap: n.part.trouble(section(left), world).is_some(), off }
        };
        let faces = [true, false].map(|left| board.nodes(left).iter().enumerate().map(|(i, n)| face(left, i, n, self)).collect());
        let dull = if pal.dark { 0x5a686f } else { 0xa9b4b9 };
        let mut lines = vec![];
        for w in &board.wires {
            let r = self.settings.rule(w.rule).cloned().unwrap_or_default();
            let of = world.clone().of(&r);
            let color = if w.on { w.whens.first().map_or(COLORS[0], |e| tints[e.node]) } else { dull };
            let own = |m: &Mark, app: &App| Mark { icon: app.bay_icon(&m.icon, &m.device), color: if w.on { m.color } else { mix(m.color, dull, 0.6) }, ..m.clone() };
            let own = |m: &Mark, app: &App| Mark { own: m.own.as_ref().map(|o| Box::new(own(o, app))), ..own(m, app) };
            let mut lamped = |m: &Mark| {
                let ifs = m.own.as_deref().or((m.is == Is::Condition).then_some(m));
                let ifs: Option<Vec<Part>> = ifs.map(|m| m.parts.iter().filter_map(|no| r.part(*no)).cloned().collect());
                let lamp = ifs.map(|p| self.with_now(false, |f, _, now| f.met(&p, 0, now)) == Some(true));
                (own(m, self), lamp)
            };
            let boxes: Vec<Lamped> = w.marks.iter().map(&mut lamped).collect();
            let ends: Vec<Vec<Lamped>> = w.thens.iter().map(|e| e.marks.iter().map(&mut lamped).collect()).collect();
            let tip = |m: &Mark| {
                let sec = if m.is == Is::Condition { Section::Ifs } else { Section::Do };
                let all: Vec<String> = m.parts.iter().filter_map(|no| r.part(*no)).map(|p| p.title(sec, &of)).collect();
                format!("{}{}", if sec == Section::Ifs { "If " } else { "" }, all.join(", "))
            };
            let tips = w.marks.iter().chain(w.thens.iter().flat_map(|e| &e.marks)).map(tip).collect();
            lines.push(Line { color, boxes, ends, tips });
        }
        Skin { faces, lines }
    }

    pub(super) fn fill_board(&mut self, w: &SettingsWindow) {
        let scale = self.auto.bay.scale();
        let width = w.get_a_board_width().floor() / scale;
        if width < 100.0 {
            return;
        }
        let world = self.bay_world();
        patch::number_cards(&mut self.settings.rules, &mut self.settings.loose);
        let mut board = Board::of(&self.settings.rules, &self.settings.loose, &world);
        let opened = self.auto.bay.opened.then(|| self.auto.bay.board.cards());
        if let Some(cards) = self.auto.bay.order.take().or(opened).or(self.settings.cards.clone()) {
            board.stay(&cards);
        }
        if self.settings.cards.is_some() {
            self.settings.cards = Some(board.cards());
        }
        let skin = self.bay_skin(&board, &world);
        let b = &mut self.auto.bay;
        b.opened = true;
        // (it may be gone)
        let there = match b.sel {
            Sel::Nothing => true,
            Sel::Wire(r) => board.wire(r).is_some(),
            Sel::Card(left, card) => board.nodes(left).iter().any(|n| n.card == card),
            Sel::Box(r, no) => self.settings.rule(r).is_some_and(|r| r.part(no).is_some()),
        };
        if !there {
            b.choose(Sel::Nothing);
        }
        let held = b.lay.held;
        (b.board, b.lay, b.skin) = (board, Lay::new(width), skin);
        if let (Some(Grab::Card(left, card, _)), Some((.., y))) = (&b.grab, held) {
            b.lay.held = b.node_of(*left, *card).map(|i| (*left, i, y));
        }
        // (what is moved there stays among the cards; a cable that hangs lower needs more room)
        let (cards, seen) = (b.lay.height(&b.board), w.get_a_board_tall() / scale);
        b.tall = cards.max(seen);
        b.hang();
        b.low = b.nets.iter().map(|n| n.1.lowest() + BELOW).fold(cards, f32::max);
        // (the lines on it go on where it ends: there is one every 4)
        b.tall = (b.low.max(seen) * scale / 4.0).ceil() * 4.0 / scale;
        self.fill_bay_panel(w, &world);
        self.fill_bay_adding(w, &world);
        self.bay_wake(w);
        self.draw_board(w);
    }

    /// Lets it move, until it hangs still.
    fn bay_wake(&mut self, w: &SettingsWindow) {
        if !w.get_a_bay_moves() {
            self.auto.bay.last = None;
            w.set_a_bay_moves(true);
        }
    }

    /// Where what is chosen is, how wide that is, and on which side.
    fn bay_place(&self) -> (Point, f32, i32) {
        let b = &self.auto.bay;
        let ((x, y), wide, side) = match b.sel {
            Sel::Card(left, card) => (b.lay.corner(left, b.node_of(left, card).unwrap_or(0)), b.lay.card, if left { 1 } else { 2 }),
            Sel::Box(rule, no) => {
                let wire = b.board.wires.iter().position(|w| w.rule == rule).unwrap_or(0);
                let at = b.boxes(wire).into_iter().find(|m| m.0.parts.contains(&no)).map(|m| m.1);
                (at.unwrap_or(b.clicked), 0.0, 0)
            }
            _ => (b.clicked, 0.0, 0),
        };
        let z = b.scale();
        ((x * z, y * z), wide * z, side)
    }

    /// Why the automation cannot run as it is.
    fn bay_trouble(&self, r: &Rule, world: &World) -> Option<String> {
        let w = world.clone().of(r);
        let all = [(Section::When, &r.when), (Section::Ifs, &r.ifs), (Section::Do, &r.then)];
        all.into_iter().find_map(|(s, l)| l.iter().find_map(|p| p.trouble(s, &w))).or_else(|| r.gap().map(|g| g.1.to_string()))
    }

    /// What is chosen, and its settings.
    fn fill_bay_panel(&mut self, w: &SettingsWindow, world: &World) {
        self.fill_shelf(w, world);
        if let Some(t) = self.auto.results.remove(&TRY) {
            self.auto.bay.say(&format!("It did not work. {t}"));
        }
        let (at, wide, side) = self.bay_place();
        let b = &self.auto.bay;
        let rule = b.chosen().and_then(|id| self.settings.rule(id)).cloned();
        let gap = match b.sel {
            Sel::Card(left, id) => b.node_of(left, id).and_then(|i| b.board.nodes(left)[i].part.trouble(section(left), world)),
            _ => rule.as_ref().and_then(|r| self.bay_trouble(r, world)),
        };
        let mut v = BoardView {
            height: b.low * b.scale(),
            seek: if b.seek { self.bay_seek() } else { -1.0 },
            drags: matches!(b.grab, Some(Grab::New(..) | Grab::End(..) | Grab::Box(..) | Grab::Card(..))),
            menu: w.get_a_bay().menu,
            menu_no: b.menu_no,
            join: -1,
            ends: -1,
            open: b.open,
            x: at.0,
            y: at.1,
            wide,
            side,
            trying: self.auto_tries().is_some(),
            ..Default::default()
        };
        let of = rule.as_ref().map_or_else(|| world.clone(), |r| world.clone().of(r));
        let mut tone = COLORS[0];
        match (b.sel, &rule) {
            (Sel::Wire(id), Some(r)) => {
                (v.kind, v.title, v.text, v.on) = (1, s(r.title()), s(&patch::sentence(r, world)), r.on);
                v.trying = self.auto_at_work(id);
                let i = b.board.wires.iter().position(|w| w.rule == id).unwrap_or(0);
                tone = b.skin.lines.get(i).map_or(tone, |l| l.color);
                if r.when.iter().filter(|p| !p.off).count() > 1 {
                    v.join = Join::ALL.iter().position(|j| *j == r.joined()).unwrap_or(0) as i32;
                }
                v.part.no = b.serial;
                (v.name, v.hint) = (s(&r.name), s(&patch::name(r, world)));
                if v.name == v.hint {
                    v.name = s("");
                }
            }
            (Sel::Box(_, no), Some(r)) => {
                if let Some(p) = r.part(no) {
                    let sec = r.place(no).map_or(Section::Ifs, |p| p.0.slot.section());
                    let t = p.title(sec, &of);
                    (v.kind, v.title) = (3, s(&t));
                    // (on the way to a single one, it counts only for that)
                    let of_one = b.board.wire(r.id).filter(|w| w.thens.len() > 1).and_then(|w| w.thens.iter().find(|e| e.marks.iter().any(|m| m.parts.contains(&no))));
                    let of_one = of_one.map(|e| b.board.thens[e.node].title.as_str());
                    v.text = s(&match (sec, p.kind.as_str(), of_one) {
                        (Section::Ifs, _, None) => "The cable goes on only if this is so.".into(),
                        (Section::Ifs, _, Some(one)) => format!("Only \"{one}\" is left out if this is not so."),
                        (_, "wait" | "await", None) => "All that comes after it waits.".into(),
                        (_, "wait" | "await", Some(one)) => format!("Only \"{one}\" waits."),
                        _ => "Edit shows what is in it.".into(),
                    });
                    v.block = !p.slots().is_empty() && p.kind != "wait";
                    if p.kind == "wait" {
                        v.title = s(&Part { ifs: vec![], ..p.clone() }.title(sec, &of));
                        v.waits = true;
                        v.only = s(&p.ifs.iter().map(|p| p.title(Section::Ifs, &of)).collect::<Vec<_>>().join(", "));
                        let lasting: Vec<String> = r.when.iter().filter(|p| !p.off && p.lasts()).map(|p| p.title(Section::When, &of)).collect();
                        if !lasting.is_empty() || p.ends {
                            v.ends = p.ends as i32;
                            v.ends_text = s(&match (&lasting[..], r.joined()) {
                                ([one], Join::Any | Join::All) => format!("Stop If \"{one}\" Is No Longer True"),
                                _ => "Stop If the Trigger Is No Longer True".into(),
                            });
                        }
                    }
                    v.part = self.bay_line(p, sec, &of);
                    tone = if sec == Section::Ifs { patch::condition(p, &of).color } else { patch::step(p, &of).color };
                }
            }
            (Sel::Card(left, id), _) => {
                if let Some(i) = b.node_of(left, id) {
                    let n = &b.board.nodes(left)[i];
                    (v.name, v.hint) = (s(&n.part.called), s("Optional"));
                    let names: Vec<&str> = b.board.at(left, i).filter_map(|w| self.settings.rule(w.rule)).map(|r| r.title()).collect();
                    (v.kind, v.title) = (2, s(&n.part.says(section(left), world)));
                    v.text = s(&match (names.len(), left) {
                        (0, true) => "It starts nothing yet. Pull a cable from its socket to a Then.".to_string(),
                        (0, false) => "Nothing starts it yet. Pull a cable from its socket to a When.".into(),
                        (1, true) => format!("It starts \"{}\".", names[0]),
                        (1, false) => format!("\"{}\" does it.", names[0]),
                        (n, true) => format!("It starts {n} automations. What you change here changes in all of them."),
                        (n, false) => format!("{n} automations do it. What you change here changes in all of them."),
                    });
                    v.part = self.bay_line(&n.part, section(left), world);
                    tone = b.skin.faces[!left as usize].get(i).map_or(tone, |f| f.color);
                }
            }
            _ => {
                if self.settings.rules.is_empty() {
                    v.text = s("Add a When and a Then, and pull a cable between their sockets.");
                }
            }
        }
        let wrong = self.bay_part().and_then(|p| self.auto.editor.wrong_here(p.no)).filter(|_| b.typed == b.serial);
        let failed = || Some(format!("Not all of it worked. {}", self.auto.results.get(&b.chosen()?)?));
        let lasting = || gap.map(|g| format!("{g}.")).or_else(failed).filter(|_| b.open);
        if let Some(t) = wrong.or(b.said.as_ref().map(|x| x.0.clone())).or_else(lasting) {
            (v.said, v.bad) = (s(&t), true);
        }
        v.color = color(tone);
        v.runs = model(
            self.auto
                .runs
                .iter()
                .take(RUNS)
                .map(|r| BoardRun { time: s(&clock(r.at)), what: s(&r.what), why: s(&r.why), stopped: r.stop.is_some(), chosen: b.run == Some(r.no), now: r.runs })
                .collect(),
        );
        // (what the mouse holds or is typed in stays as it is)
        let old = w.get_a_bay();
        if old.menu_no != v.menu_no {
            v.menu = model(b.menu.clone());
        }
        renew(old.runs.clone(), slint::Model::iter(&v.runs).collect(), |m| v.runs = m);
        if slint::Model::row_count(&old.runs) == slint::Model::row_count(&v.runs) {
            v.runs = old.runs.clone();
        }
        if old.part.no == v.part.no {
            v.part = super::autoedit::keep(&old.part, v.part);
        }
        if old != v {
            w.set_a_bay(v);
        }
    }

    /// A part with its fields.
    fn bay_line(&self, p: &Part, sec: Section, world: &World) -> AutoLine {
        // (whether a wait ends with its trigger has a switch of its own here)
        let ends = |f: &Field| matches!(f.what, What::Choice { key: Key::Ends, .. });
        let fields: Vec<AutoField> = p.fields(sec, world).into_iter().enumerate().filter(|f| !ends(&f.1)).map(|(i, f)| self.auto_field(p, i, f, world)).collect();
        let l = p.levels.unwrap_or_default();
        AutoLine {
            no: self.auto.bay.serial,
            fields: model(fields),
            levels: p.way().is_some() && p.preset.is_none(),
            nvidia: p.way() == Some(Way::Nvidia),
            now: PictureLevels {
                brightness: l.brightness as i32,
                contrast: l.contrast as i32,
                gamma: (l.gamma * 100.0).round() as i32,
                vibrance: l.vibrance as i32,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn shelf_mark(&self, i: usize, world: &World) -> Mark {
        match i {
            WAIT => patch::step(&new_wait(), world),
            IF => Mark { is: Is::Block, parts: vec![0], icon: "filter-outline".into(), label: "If...".into(), color: patch::IF_COLOR, ..Default::default() },
            _ => Mark { is: Is::Block, parts: vec![0], icon: "gate-or".into(), label: "And / Or".into(), color: 0xff8a5c, ..Default::default() },
        }
    }

    fn fill_shelf(&mut self, w: &SettingsWindow, world: &World) {
        if slint::Model::row_count(&w.get_a_shelf()) > 0 {
            return;
        }
        let mut all = vec![];
        for (i, label) in SHELF.iter().enumerate() {
            let m = self.shelf_mark(i, world);
            all.push(BoardShelf { icon: self.icon_image(&m.icon), label: s(label), color: color(m.color) });
        }
        w.set_a_shelf(model(all));
    }

    fn box_image(&mut self, m: &Mark, lamp: Option<bool>, zoom: f32, dark: bool) -> Image {
        let (pw, ph, px) = draw::alone(m, lamp, zoom, dark, &mut self.auto.bay.masks);
        Image::from_rgba8_premultiplied(SharedPixelBuffer::clone_from_slice(&px, pw as u32, ph as u32))
    }

    /// How far down on the board what is chosen is.
    fn bay_seek(&self) -> f32 {
        let b = &self.auto.bay;
        let row = match b.sel {
            Sel::Card(left, id) => b.node_of(left, id),
            _ => b.chosen().and_then(|r| b.board.wire(r)?.whens.first().map(|e| e.node)),
        };
        row.map_or(-1.0, |i| (TOP + i as f32 * EACH) * b.scale())
    }

    /// What the plate at a cable says: which automation it is, and when that ran.
    fn bay_ran(&self) -> Option<String> {
        let b = &self.auto.bay;
        let (Some(On::Rope(i, _) | On::Splitter(i)), None) = (b.over, &b.grab) else { return None };
        let r = self.settings.rule(b.board.wires.get(i)?.rule)?;
        let ran = match self.auto.last.get(&r.id) {
            _ if self.auto_at_work(r.id) => "Running now".into(),
            None => "Has not run yet".into(),
            at => format!("Last ran: {}", super::autoedit::last(at)),
        };
        Some(format!("{}.  {ran}", r.title()))
    }

    fn draw_board(&mut self, win: &SettingsWindow) {
        let real = win.window().scale_factor();
        let zoom = real * self.auto.bay.scale();
        let dark = theme::palette().dark;
        let c = draw::colors(dark);
        let ran = self.bay_ran();
        let waits = self.auto_waits();
        let b = &mut self.auto.bay;
        let size = ((b.lay.width * zoom).round() as i32, (b.tall * zoom).round() as i32);
        if size.0 < 10 || size.1 < 10 {
            return;
        }
        b.shown = Some(Instant::now());
        let mut masks = std::mem::take(&mut b.masks);
        if b.ground != (real, dark) {
            let mut strip = SharedPixelBuffer::<Rgba8Pixel>::new(1, (GROUND * real) as u32);
            let h = strip.height() as i32;
            Canvas { px: strip.make_mut_bytes(), w: 1, h, zoom: real, masks: &mut masks }.back(&c, real);
            win.set_a_board_ground(Image::from_rgba8_premultiplied(strip));
            b.ground = (real, dark);
        }
        let goal = b.goal();
        let lit = b.lit.iter().filter_map(|(card, t)| {
            let (left, i) = [true, false].into_iter().find_map(|left| Some((left, b.node_of(left, *card)?)))?;
            Some((left, i, ((t / 0.35).min(1.0) * 12.0) as u32))
        });
        let now = Drawn {
            size,
            zoom,
            dark,
            chosen: match b.sel {
                Sel::Card(left, id) => b.node_of(left, id).map(|i| (left, i)),
                _ => None,
            },
            goals: goal.zip(b.goals()).map(|(i, left)| (left, i)).into_iter().collect(),
            over: if let (None, Some(On::Play(left, i))) = (&b.grab, b.over) { Some((left, i)) } else { None },
            down: if let Some(Grab::Pressed(_, Some(On::Play(left, i) | On::Card(left, i)))) = b.grab { Some((left, i)) } else { None },
            lit: lit.collect(),
            skin: Skin { faces: b.skin.faces.clone(), lines: vec![] },
            ys: b.ys.clone(),
            held: if let Some(Grab::Card(_, card, _)) = b.grab { Some(card) } else { None },
        };
        let card = |left: bool, i: usize| {
            let (f, me) = (&now.skin.faces[!left as usize][i], Some((left, i)));
            let lit = now.lit.iter().find(|l| (l.0, l.1) == (left, i)).map_or(0.0, |l| l.2 as f32 / 12.0);
            Card {
                at: b.lay.corner_at(left, b.y(left, i)),
                width: b.lay.card,
                left,
                title: &f.title,
                icon: &f.icon,
                stripe: f.color,
                full: if f.on { 1.0 } else { lit },
                chosen: now.chosen == me || now.held.is_some_and(|h| b.node_of(left, h) == Some(i)),
                goal: now.goals.contains(&(left, i)),
                play: now.over == me,
                down: now.down == me,
                gap: f.gap,
                off: f.off,
            }
        };
        let every = || [true, false].into_iter().flat_map(|left| (0..now.skin.faces[!left as usize].len()).map(move |i| (left, i)));
        let bytes = (size.0 * size.1 * 4) as usize;
        let mut back = None;
        if now != b.drawn || b.back.len() != bytes {
            let mut px = vec![0; bytes];
            let mut to = Canvas { px: &mut px, w: size.0, h: size.1, zoom, masks: &mut masks };
            to.back(&c, real);
            every().for_each(|(left, i)| to.socket(b.lay.socket_at(left, b.y(left, i)), dark, now.goals.contains(&(left, i))));
            let mut cards: Vec<Card> = every().map(|(left, i)| card(left, i)).collect();
            // (the one the mouse holds lies above the others)
            cards.sort_by_key(|k| k.chosen);
            cards.iter().for_each(|k| to.glow(k));
            cards.iter().for_each(|k| to.card(k, &c));
            back = Some(px);
        }
        let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(size.0 as u32, size.1 as u32);
        out.make_mut_bytes().copy_from_slice(back.as_ref().unwrap_or(&b.back));
        // the cables, the chosen one above the others
        let chosen = b.chosen();
        let mut order: Vec<usize> = (0..b.board.wires.len()).collect();
        order.sort_by_key(|i| (Some(b.board.wires[*i].rule) == chosen, b.board.wires[*i].on));
        let mut hung: Vec<Hung> = vec![];
        let mut tip = ran.and_then(|t| Some((t, b.near(b.mouse, None)?.3)));
        for i in order {
            let (w, line, on) = (&b.board.wires[i], &b.skin.lines[i], &b.along[i]);
            let Some(n) = b.net(w.rule) else { continue };
            let mut h = Hung { rule: w.rule, rope: (n.ropes().collect(), line.color, Some(w.rule) == chosen), ..Default::default() };
            // (a trigger that starts several has a plug in its own color)
            let own = |e: &patch::End| if w.on { now.skin.faces[0][e.node].color } else { line.color };
            h.plugs.extend(w.whens.iter().enumerate().filter_map(|(e, end)| Some((*n.points(n.rope_of(true, e)).first()?, own(end)))));
            h.plugs.extend((0..w.thens.len()).filter_map(|e| Some((*n.points(n.rope_of(false, e)).last()?, line.color))));
            let lamps = line.boxes.iter().chain(line.ends.iter().flatten()).map(|x| x.1);
            for (k, ((m, at), lamp)) in b.boxes(i).into_iter().zip(lamps).enumerate() {
                let no = m.parts.first().copied().unwrap_or(0);
                if matches!(b.grab, Some(Grab::Box(r, held)) if (r, held) == (w.rule, no)) {
                    continue;
                }
                let count = waits.iter().find(|x| (x.0, m.is) == (w.rule, Is::Wait) && m.parts.contains(&x.1));
                let count = count.map(|x| (if m.label == "Waits" { m.label.clone() } else { left(x.2) }, 1.0 - x.2 as f32 / x.3.max(1) as f32));
                h.tags.push(Tag { mark: m.clone(), at, lamp, chosen: b.sel == Sel::Box(w.rule, no), count });
                if b.grab.is_none() && matches!(b.over, Some(On::Box(o, over, _)) if (o, over) == (i, no)) {
                    tip = line.tips.get(k).map(|t| (t.clone(), at));
                }
            }
            h.off = on.off.map(|t| n.on(0, t));
            h.splitter = n.splitter().map(|at| (at, line.color, b.over == Some(On::Splitter(i))));
            h.join = (w.whens.len() > 1).then(|| (w.join.word(), n.on(0, 0.0), line.color, b.over == Some(On::Join(i))));
            hung.push(h);
        }
        let falls: Vec<_> = b.falls.iter().map(|f| Hung { rope: (f.0.ropes().collect(), f.1, false), ..Default::default() }).collect();
        // the one the mouse holds
        let new = match &b.grab {
            Some(Grab::New(left, id, n)) => {
                let color = b.node_of(*left, *id).map_or(COLORS[0], |i| now.skin.faces[!*left as usize][i].color);
                let all = n.points(0);
                let plugs = all.first().into_iter().chain(all.last()).map(|p| (*p, color)).collect();
                Some(Hung { rope: (n.ropes().collect(), color, true), plugs, ..Default::default() })
            }
            _ => None,
        };
        let goal = match &b.grab {
            Some(Grab::Shelf(IF)) => b.aim(b.mouse, Section::Ifs).map(|g| g.2),
            Some(Grab::Box(rule, no)) => {
                let part = self.settings.rules.iter().find(|r| r.id == *rule).and_then(|r| r.part(*no));
                b.aim(b.mouse, part.map_or(Section::Do, section_on_cable)).map(|g| g.2)
            }
            Some(Grab::Shelf(_)) => b.near(b.mouse, None).map(|g| g.3),
            Some(Grab::New(..)) if goal.is_none() => b.near(b.mouse, None).map(|g| g.3),
            _ => None,
        };
        let mut sparks = vec![];
        for x in &b.sparks {
            let Some((i, w)) = b.board.wires.iter().enumerate().find(|w| w.1.rule == x.rule) else { continue };
            let Some(n) = b.net(x.rule) else { continue };
            // (at a wait it does not stand over the time that is left)
            let waits = |m: Option<&Lamped>, waits: f32| {
                waits > 0.0
                    && m.is_some_and(|m| {
                        m.0.is == Is::Wait && hung.iter().filter(|h| h.rule == x.rule).flat_map(|h| &h.tags).any(|t| t.count.is_some() && t.mark.parts == m.0.parts)
                    })
            };
            let line = &b.skin.lines[i];
            if w.whens.len() > 1 && x.way < 1.0 {
                sparks.push(n.on(n.rope_of(true, x.from), x.way));
            } else if !x.split && !waits(line.boxes.get(x.past), x.waits) {
                sparks.push(n.on(0, x.at));
            }
            let sent = x.sent.iter().filter(|a| !waits(line.ends[a.end].get(a.past).filter(|_| w.thens.len() > 1), a.waits));
            sparks.extend(sent.map(|a| n.on(n.rope_of(false, a.end), a.at)));
        }
        let mut to = Canvas { px: out.make_mut_bytes(), w: size.0, h: size.1, zoom, masks: &mut masks };
        paint(&mut to, &falls.iter().chain(&hung).collect::<Vec<_>>(), &c);
        if b.veil > 0.0 && hung.iter().any(|h| b.focus.contains(&h.rule)) {
            to.veil(b.veil * VEIL, &c);
            let mut there: Vec<(bool, usize)> = vec![];
            for w in b.board.wires.iter().filter(|w| b.focus.contains(&w.rule)) {
                there.extend(w.whens.iter().map(|e| (true, e.node)).chain(w.thens.iter().map(|e| (false, e.node))));
            }
            for (left, i) in every().filter(|k| there.contains(k)) {
                to.socket(b.lay.socket_at(left, b.y(left, i)), dark, false);
                to.card(&card(left, i), &c);
            }
            paint(&mut to, &hung.iter().filter(|h| b.focus.contains(&h.rule)).collect::<Vec<_>>(), &c);
        }
        if let Some(h) = &new {
            paint(&mut to, &[h], &c);
        }
        if b.board.whens.is_empty() && b.board.thens.is_empty() {
            example(&mut to, &b.lay, b.tall, &c);
        }
        sparks.iter().for_each(|p| to.spark(*p));
        b.dots.iter().for_each(|d| to.dot(d.0));
        if let Some(g) = goal {
            to.goal(g, &c);
        }
        if let Some((t, at)) = tip {
            to.tip(&t, at, &c);
        }
        if let Some(px) = back {
            (b.back, b.drawn) = (px, now);
        }
        b.masks = masks;
        win.set_a_board_image(Image::from_rgba8_premultiplied(out));
        win.set_a_bay_cursor(match (&b.grab, b.over) {
            (Some(Grab::Pressed(..)), _) | (None, Some(On::Play(..) | On::Card(..) | On::Join(_))) => 1,
            (Some(_), _) => 3,
            (None, Some(_)) => 2,
            _ => 0,
        });
    }

    fn bay_frame(&mut self) -> bool {
        let Some(w) = self.settings_win.as_ref().map(|w| w.clone_strong()) else { return false };
        if !self.bay_is_seen() {
            w.set_a_bay_moves(false);
            self.auto.bay.sparks.clear();
            return false;
        }
        let b = &mut self.auto.bay;
        let now = Instant::now();
        let dt = b.last.replace(now).map_or(STEP, |l| (now - l).as_secs_f32().min(0.1));
        let (mut moves, news) = b.step(dt, &self.auto.runs, &self.settings.rules);
        if moves == Moves::No && self.auto.jobs_wait() {
            moves = Moves::Slowly;
        }
        // (seconds that are counted down need no more than a few pictures)
        if moves != Moves::Slowly || self.auto.bay.shown.is_none_or(|t| t.elapsed().as_millis() >= COUNT_MS) {
            self.draw_board(&w);
        }
        if moves == Moves::No {
            w.set_a_bay_moves(false);
        }
        news
    }

    // ---------------------------------------------------------------- what the mouse does

    /// Something is done there. True: more than the board itself has to be looked at again.
    pub(super) fn set_bay(&mut self, a: BayAct) -> bool {
        let Some(win) = self.settings_win.as_ref().map(|w| w.clone_strong()) else { return false };
        let z = self.auto.bay.scale();
        let a = match a {
            BayAct::Down(x, y) => BayAct::Down(x / z, y / z),
            BayAct::Move(x, y) => BayAct::Move(x / z, y / z),
            BayAct::Up(x, y) => BayAct::Up(x / z, y / z),
            BayAct::Menu(x, y) => BayAct::Menu(x / z, y / z),
            BayAct::Shelf(i, what, x, y) => BayAct::Shelf(i, what, x / z, y / z),
            a => a,
        };
        match a {
            BayAct::Frame => return self.bay_frame(),
            BayAct::Down(x, y) => {
                let b = &mut self.auto.bay;
                b.mouse = (x, y);
                b.grab = Some(Grab::Pressed((x, y), b.at((x, y))));
                self.draw_board(&win);
                return false;
            }
            BayAct::Move(x, y) => {
                self.auto.bay.mouse = (x, y);
                if self.auto.bay.grab.is_some() {
                    self.bay_wake(&win);
                }
                self.bay_drag(&win);
                self.draw_board(&win);
                return false;
            }
            BayAct::Leave => {
                (self.auto.bay.over, self.auto.bay.looks) = (None, 0.0);
                // (whatever was held goes back to where it was; a card stays)
                if matches!(self.auto.bay.grab, Some(Grab::Card(..))) {
                    self.bay_drop();
                } else if self.auto.bay.grab.take().is_some() {
                    self.bay_let_go();
                }
                self.draw_board(&win);
                self.bay_wake(&win);
                return true;
            }
            BayAct::Up(x, y) => {
                self.auto.bay.mouse = (x, y);
                self.bay_drop();
                win.set_a_ghost_on(false);
                let b = &mut self.auto.bay;
                b.over = b.at((x, y));
            }
            BayAct::Shelf(i, 0, x, y) => {
                self.auto.bay.mouse = (x, y);
                self.auto.bay.grab = Some(Grab::Shelf(i));
                let m = self.shelf_mark(i, &self.bay_world());
                let image = self.box_image(&m, None, win.window().scale_factor() * z, theme::palette().dark);
                win.set_a_ghost(image);
                win.set_a_ghost_on(true);
                return false;
            }
            BayAct::Shelf(_, 1, x, y) => {
                self.auto.bay.mouse = (x, y);
                self.draw_board(&win);
                return false;
            }
            // (it was only clicked)
            BayAct::Shelf(i, 3, ..) => {
                win.set_a_ghost_on(false);
                self.auto.bay.grab = None;
                match self.auto.bay.chosen().and_then(|r| self.auto.bay.board.wires.iter().position(|w| w.rule == r)) {
                    Some(wire) => self.bay_put(i, wire, Goal::Cable(None, 0.99)),
                    None => self.auto.bay.say("Click a cable first, or drag the box onto one."),
                }
            }
            BayAct::Shelf(i, _, x, y) => {
                self.auto.bay.mouse = (x, y);
                win.set_a_ghost_on(false);
                self.auto.bay.grab = None;
                match self.auto.bay.aim((x, y), if i == IF { Section::Ifs } else { Section::Do }) {
                    Some((wire, goal, _)) => self.bay_put(i, wire, goal),
                    None => self.auto.bay.say("Drag the box onto a cable."),
                }
            }
            BayAct::Add(left) => {
                self.auto.bay.open = false;
                self.auto.bay.adds = Some(Adds { section: section(left), to: To::Board, search: String::new() });
            }
            BayAct::Search(t) => {
                if let Some(a) = &mut self.auto.bay.adds {
                    a.search = t;
                }
            }
            BayAct::CloseAdd => self.auto.bay.adds = None,
            BayAct::Kind(i) => {
                if let Some(a) = self.auto.bay.adds.take() {
                    if let Some(p) = super::autoedit::new_part(a.section, i, &self.world()) {
                        self.bay_added(a, p);
                    }
                }
            }
            BayAct::Run(i) => {
                if let Some(r) = self.auto.runs.get(i).cloned() {
                    self.auto.bay.choose(self.settings.rule(r.rule).map_or(Sel::Nothing, |r| Sel::Wire(r.id)));
                    self.auto.bay.run = Some(r.no);
                    self.auto.bay.seek = true;
                    self.bay_spark(&r);
                }
            }
            BayAct::Try => {
                if let Some(id) = self.auto.bay.chosen() {
                    if self.auto_at_work(id) {
                        self.auto_stop(id);
                    } else if let Some(by) = self.settings.rule(id).and_then(|r| r.when.iter().find(|p| !p.off)).map(|p| p.no) {
                        self.bay_trigger(&[(id, by)], true);
                    }
                } else if self.auto_tries().is_some() {
                    self.auto_try_stop();
                } else if let Sel::Card(left, id) = self.auto.bay.sel {
                    if let Some(i) = self.auto.bay.node_of(left, id) {
                        self.bay_play(left, i);
                    }
                }
            }
            BayAct::Open => {
                if let Some(r) = self.auto.bay.chosen().and_then(|id| self.settings.rule(id)).cloned() {
                    self.open_rule(r.clone(), r);
                }
            }
            BayAct::On(on) => {
                if let Some(i) = self.auto.bay.chosen().and_then(|id| self.settings.rules.iter().position(|r| r.id == id)) {
                    let was = self.bay_now();
                    self.turn_rule(i, on);
                    self.bay_past(was, None);
                }
            }
            BayAct::Join(j) => {
                if let Some(id) = self.auto.bay.chosen() {
                    self.bay_join(id, Join::ALL.get(j).copied());
                }
            }
            BayAct::Ends(on) => {
                if let Sel::Box(rule, no) = self.auto.bay.sel {
                    self.bay_change(None, None, true, |s, _| {
                        if let Some(p) = s.rules.iter_mut().find(|r| r.id == rule).and_then(|r| r.part_mut(no)) {
                            p.ends = on;
                        }
                    });
                }
            }
            BayAct::Only(true) => {
                if let Sel::Box(rule, no) = self.auto.bay.sel {
                    self.auto.bay.adds = Some(Adds { section: Section::Ifs, to: To::Box(rule, Goal::Wait(no)), search: String::new() });
                }
            }
            BayAct::Only(false) => {
                if let Sel::Box(rule, no) = self.auto.bay.sel {
                    self.bay_change(Some("The condition of the wait was taken off.".into()), None, true, |s, _| {
                        if let Some(p) = s.rules.iter_mut().find(|r| r.id == rule).and_then(|r| r.part_mut(no)) {
                            p.ifs.clear();
                        }
                    });
                }
            }
            BayAct::Unplug => {
                if let Some(r) = self.auto.bay.chosen().and_then(|id| self.settings.rule(id)).cloned() {
                    self.bay_change(Some(format!("\"{}\" was unplugged.", r.title())), None, true, |s, _| s.rules.retain(|o| o.id != r.id));
                }
            }
            BayAct::Delete => self.bay_delete(),
            BayAct::Close => self.auto.bay.open = false,
            BayAct::Menu(x, y) => self.bay_menu((x, y)),
            BayAct::Pick(what) => match what {
                0 => return self.set_bay(BayAct::Try),
                1 => {
                    let on = self.auto.bay.chosen().and_then(|id| self.settings.rule(id)).is_some_and(|r| r.on);
                    return self.set_bay(BayAct::On(!on));
                }
                2 => self.bay_copy(),
                3 => self.bay_delete(),
                _ => return self.set_bay(BayAct::Open),
            },
            BayAct::Undo => self.bay_undo(false),
            BayAct::Redo => self.bay_undo(true),
            BayAct::Zoom(by) => {
                let b = &mut self.auto.bay;
                let now = if by == 0 { 1.0 } else { (b.scale() * 10.0 + by as f32).round() / 10.0 };
                b.scale = now.clamp(LEAST_SCALE, 1.0);
                // (all of it hangs still at once)
                b.nets.clear();
                b.falls.clear();
                b.ys = Default::default();
            }
            BayAct::Named(no, name) => {
                if no == self.auto.bay.serial {
                    self.bay_name(name.trim());
                }
            }
        }
        true
    }

    /// The mouse has moved, maybe with something in it.
    fn bay_drag(&mut self, win: &SettingsWindow) {
        let b = &mut self.auto.bay;
        let at = b.mouse;
        let from = match &mut b.grab {
            None => {
                let over = b.at(at);
                if over != b.over {
                    (b.over, b.looks) = (over, 0.0);
                    self.bay_wake(win);
                }
                return;
            }
            Some(Grab::Card(left, card, off)) => {
                let (left, card, y) = (*left, *card, at.1 - *off);
                b.move_card(left, card, y);
                return self.bay_wake(win);
            }
            Some(Grab::New(left, _, n)) => return n.hold_end(!*left, 0, at),
            Some(Grab::Pressed(from, _)) if far(*from, at) < DRAG => return,
            Some(Grab::Pressed(from, on)) => (*from, *on),
            Some(Grab::End(rule, left, end)) => {
                let (rule, left, end) = (*rule, *left, *end);
                if let Some(n) = b.net_mut(rule) {
                    n.hold_end(left, end, at);
                }
                return self.bay_wake(win);
            }
            Some(Grab::Swing(rule)) => {
                let rule = *rule;
                if let Some(n) = b.net_mut(rule) {
                    n.hold(Some(at));
                }
                return self.bay_wake(win);
            }
            Some(Grab::Knot(rule, left)) => {
                let (rule, left) = (*rule, *left);
                if let Some(n) = b.net_mut(rule) {
                    n.move_knot(left, at);
                }
                return self.bay_wake(win);
            }
            Some(Grab::Box(..) | Grab::Shelf(_)) => return,
        };
        // it begins to be dragged
        let end = |w: usize, left: bool, i: usize, b: &Bay| if left { &b.board.wires[w].whens } else { &b.board.wires[w].thens }.iter().position(|e| e.node == i);
        let new = |left: bool, i: usize, b: &Bay| {
            let s = b.lay.socket(left, i);
            let (whens, thens) = if left { ([s], [at]) } else { ([at], [s]) };
            Grab::New(left, b.board.nodes(left)[i].card, Net::new(&whens, &thens, 0.0, USUAL, b.tall))
        };
        let mut ghost = None;
        let was = Past { rules: self.settings.rules.clone(), loose: self.settings.loose.clone(), cards: b.board.cards() };
        b.grab = match from.1 {
            Some(On::Socket(false, i)) if b.board.at(false, i).next().is_some() => {
                // (the chosen one, or the one that was plugged in last)
                let all: Vec<usize> = (0..b.board.wires.len()).filter(|w| end(*w, false, i, b).is_some()).collect();
                let w = all.iter().find(|w| Some(b.board.wires[**w].rule) == b.chosen()).or(all.last()).copied().unwrap_or(0);
                end(w, false, i, b).map(|e| Grab::End(b.board.wires[w].rule, false, e))
            }
            Some(On::Socket(left, i)) => Some(new(left, i, b)),
            Some(On::Card(left, i) | On::Play(left, i)) => {
                b.before = Some(was);
                let off = from.0 .1 - b.lay.middle(left, i);
                Some(Grab::Card(left, b.board.nodes(left)[i].card, off))
            }
            Some(On::Rope(w, Some((left, e)))) => Some(Grab::End(b.board.wires[w].rule, left, e)),
            Some(On::Rope(w, None)) => Some(Grab::Swing(b.board.wires[w].rule)),
            Some(On::Join(w)) => Some(Grab::Knot(b.board.wires[w].rule, true)),
            Some(On::Splitter(w)) => Some(Grab::Knot(b.board.wires[w].rule, false)),
            Some(On::Box(w, no, true)) => {
                ghost = b.skin.lines[w].boxes.iter().chain(b.skin.lines[w].ends.iter().flatten()).find(|m| m.0.parts == [no]).cloned();
                Some(Grab::Box(b.board.wires[w].rule, no))
            }
            Some(On::Box(w, ..)) => Some(Grab::Swing(b.board.wires[w].rule)),
            None => None,
        };
        let cable = matches!(b.grab, Some(Grab::New(..) | Grab::End(..) | Grab::Box(..) | Grab::Knot(..) | Grab::Card(..)));
        if let Some(Grab::End(rule, ..) | Grab::Swing(rule) | Grab::Knot(rule, _) | Grab::Box(rule, _)) = b.grab {
            b.choose(Sel::Wire(rule));
        }
        if let Some((m, lamp)) = ghost {
            let image = self.box_image(&m, lamp, win.window().scale_factor() * self.auto.bay.scale(), theme::palette().dark);
            win.set_a_ghost(image);
            win.set_a_ghost_on(true);
        }
        self.auto.bay.open = false;
        self.bay_wake(win);
        // (the page moves along at its edges, and nothing is in the way)
        let mut v = win.get_a_bay();
        (v.drags, v.open) = (cable, false);
        win.set_a_bay(v);
    }

    /// Everything that was held is where it belongs again.
    fn bay_let_go(&mut self) {
        let b = &mut self.auto.bay;
        b.nets.iter_mut().for_each(|n| n.1.hold(None));
        b.hang();
        if let Some(w) = &self.settings_win {
            w.set_a_ghost_on(false);
        }
    }

    /// The mouse lets go.
    fn bay_drop(&mut self) {
        let Some(grab) = self.auto.bay.grab.take() else { return };
        let at = self.auto.bay.mouse;
        let goal = |b: &Bay, side: bool| b.lay.goal(at, side, b.board.nodes(side).len());
        match grab {
            Grab::Pressed(_, on) => self.bay_tap(on),
            Grab::Swing(_) | Grab::Shelf(_) => self.bay_let_go(),
            Grab::Card(..) => {
                let b = &mut self.auto.bay;
                b.lay.held = None;
                b.hang();
                let cards = b.board.cards();
                if let Some(was) = b.before.take().filter(|w| w.cards != cards) {
                    self.settings.cards = Some(cards);
                    self.bay_past(was, None);
                    self.save();
                }
            }
            Grab::Knot(rule, left) => {
                let to = self.auto.bay.net(rule).map(|n| n.knot(left));
                self.bay_change(None, None, true, |s, _| {
                    if let Some(r) = s.rules.iter_mut().find(|r| r.id == rule) {
                        r.knots[!left as usize] = to;
                    }
                });
            }
            Grab::New(left, id, net) => {
                let b = &mut self.auto.bay;
                let Some(from) = b.node_of(left, id) else { return };
                if let Some(to) = goal(b, !left) {
                    let (w, t) = if left { (from, to) } else { (to, from) };
                    let (when, then) = (b.board.whens[w].part.clone(), b.board.thens[t].part.clone());
                    // (there is this very cable already)
                    let same = |o: &&Wire| matches!(&o.whens[..], [a] if a.node == w) && o.thens.iter().any(|e| e.node == t);
                    if let Some(rule) = b.board.wires.iter().find(same).map(|w| w.rule) {
                        return b.choose(Sel::Wire(rule));
                    }
                    // (another cable from the same trigger is a branch of the one that is there)
                    if let Some(rule) = b.board.one_of(w, b.chosen()) {
                        return self.bay_join_part(rule, false, then);
                    }
                    self.bay_plug(when, then, Some(net));
                } else if let Some((wire, ..)) = b.near(at, None) {
                    let part = b.board.nodes(left)[from].part.clone();
                    let rule = b.board.wires[wire].rule;
                    self.bay_join_part(rule, left, part);
                } else if far(at, b.lay.socket(left, from)) > 70.0 && at.0 > 0.0 && at.1 > 0.0 && at.0 < b.lay.width && at.1 < b.tall {
                    b.adds = Some(Adds { section: section(!left), to: To::Plug(left, id), search: String::new() });
                } else {
                    let mut net = net;
                    net.drop();
                    b.falls.push((net, 0x8b979d));
                }
            }
            Grab::End(rule, left, end) => {
                let b = &self.auto.bay;
                let Some(w) = b.board.wire(rule) else { return };
                let ends = if left { &w.whens } else { &w.thens };
                let Some(was) = ends.get(end).cloned() else { return };
                let to = goal(b, left);
                if to == Some(was.node) {
                    return self.bay_let_go();
                }
                let there = to.is_some_and(|to| ends.iter().any(|e| e.node == to));
                let new = to.map(|to| b.board.nodes(left)[to].part.clone());
                let last = ends.len() == 1;
                let card = b.board.nodes(left)[was.node].title.clone();
                let title = if last { self.settings.rule(rule).map(|r| r.title().to_string()).unwrap_or_default() } else { card };
                let said = if to.is_some() { None } else { Some(format!("\"{title}\" was unplugged.")) };
                self.bay_change(said, None, true, |s, _| {
                    let Some(i) = s.rules.iter().position(|r| r.id == rule) else { return };
                    let r = &mut s.rules[i];
                    match new.filter(|_| !there) {
                        Some(new) => {
                            for no in &was.parts[1..] {
                                patch::take(r, *no);
                            }
                            if let Some(p) = r.part_mut(was.parts[0]) {
                                *p = Part { no: p.no, off: false, ..new };
                            }
                        }
                        None if last => drop(s.rules.remove(i)),
                        None => was.parts.iter().for_each(|no| drop(patch::take(r, *no))),
                    }
                });
                self.bay_let_go();
            }
            Grab::Box(rule, no) => {
                let Some(part) = self.settings.rule(rule).and_then(|r| r.part(no)).cloned() else { return };
                let sec = section_on_cable(&part);
                let to = self.auto.bay.aim(at, sec).map(|(w, goal, _)| (self.auto.bay.board.wires[w].rule, goal));
                let title = part.title(sec, &self.bay_world());
                let said = to.is_none().then(|| format!("\"{title}\" was taken off."));
                let new = self.bay_change(said, None, true, |s, world| {
                    let r = s.rules.iter_mut().find(|r| r.id == rule)?;
                    let part = patch::take(r, no)?;
                    let (to, goal) = to?;
                    patch::insert(s.rules.iter_mut().find(|r| r.id == to)?, sec, part, goal, world)
                });
                self.auto.bay.choose(match (to, new) {
                    (Some((to, Goal::Wait(wait))), Some(_)) => Sel::Box(to, wait),
                    (Some((to, _)), Some(no)) => Sel::Box(to, no),
                    _ => Sel::Wire(rule),
                });
            }
        }
    }

    fn bay_tap(&mut self, on: Option<On>) {
        let b = &mut self.auto.bay;
        let rule = |b: &Bay, w: usize| b.board.wires[w].rule;
        let was = b.open.then_some(b.sel);
        b.clicked = b.mouse;
        match on {
            Some(On::Play(left, i)) => return self.bay_play(left, i),
            Some(On::Card(left, i) | On::Socket(left, i)) => {
                let card = b.board.nodes(left)[i].card;
                b.open(Sel::Card(left, card));
            }
            Some(On::Box(w, no, _)) => {
                let one = b.boxes(w).iter().any(|m| m.0.parts == [no]);
                let rule = rule(b, w);
                b.open(if one { Sel::Box(rule, no) } else { Sel::Wire(rule) });
            }
            Some(On::Join(w)) => {
                let rule = rule(b, w);
                b.choose(Sel::Wire(rule));
                return self.bay_join(rule, None);
            }
            Some(On::Rope(w, _) | On::Splitter(w)) => {
                let rule = rule(b, w);
                b.open(Sel::Wire(rule));
            }
            None => b.choose(Sel::Nothing),
        }
        // (another click closes it)
        if was == Some(b.sel) {
            b.open = false;
        }
    }

    // ---------------------------------------------------------------- trying it out

    /// The button on a card: as if the trigger had gone off, or the action is done.
    fn bay_play(&mut self, left: bool, i: usize) {
        let b = &mut self.auto.bay;
        let Some(n) = b.board.nodes(left).get(i).cloned() else { return };
        let world = self.bay_world();
        let b = &mut self.auto.bay;
        if let Some(gap) = n.part.trouble(section(left), &world) {
            return b.say(&format!("{gap}."));
        }
        if !left && b.tried == n.card && self.auto_tries().is_some() {
            return self.auto_try_stop();
        }
        let b = &mut self.auto.bay;
        if left {
            b.light(n.card);
            let all: Vec<(u32, u32)> = b.board.at(true, i).filter_map(|w| Some((w.rule, *w.whens.iter().find(|e| e.node == i)?.parts.first()?))).collect();
            if all.is_empty() {
                return b.say("No cable here yet. Pull one from the socket.");
            }
            return self.bay_trigger(&all, false);
        }
        b.tried = n.card;
        let r = Rule { name: n.title, then: vec![Part { no: 1, ..n.part }], ..Default::default() };
        self.auto_try(&r, 0, vec![]);
    }

    /// As if these triggers of these automations had gone off. `off`: also if they are turned off.
    fn bay_trigger(&mut self, all: &[(u32, u32)], off: bool) {
        let mut why = None;
        for (id, by) in all {
            let Some(r) = self.settings.rule(*id) else { continue };
            match r.gap() {
                Some((_, gap)) => why = Some(format!("{gap}.")),
                None if !r.on && !off => why = why.or(Some(format!("\"{}\" is off.", r.title()))),
                None => self.auto_triggered(*id, *by, true),
            }
        }
        if let Some(why) = why {
            self.auto.bay.say(&why);
        }
    }

    /// The action that is tried out from its card was done.
    pub(super) fn try_did(&mut self) {
        self.auto.bay.light(self.auto.bay.tried);
    }

    /// A spark goes along the cable as far as it came.
    fn bay_spark(&mut self, r: &Run) {
        let b = &mut self.auto.bay;
        let Some((i, w)) = b.board.wires.iter().enumerate().find(|w| w.1.rule == r.rule) else { return };
        let from = w.whens.iter().position(|e| e.parts.contains(&r.by)).unwrap_or(0);
        let boxes = &b.skin.lines[i].boxes;
        let at = |no: u32| boxes.iter().position(|m| m.0.parts.contains(&no)).and_then(|k| b.along.get(i)?.main.get(k).copied());
        let stop = r.stop.map(|no| at(no).unwrap_or(0.3));
        if let Some(card) = w.whens.get(from).and_then(|e| b.board.whens.get(e.node)).map(|n| n.card) {
            b.light(card);
        }
        b.sparks.retain(|x| x.rule != r.rule);
        b.sparks.push(Spark { rule: r.rule, run: r.no, from, way: 0.0, at: 0.0, past: 0, waits: 0.0, stop, split: false, sent: vec![] });
    }

    // ---------------------------------------------------------------- what is changed

    /// Changes automations and what lies on the board, at once and in one piece. `said`: this can be undone, and is
    /// said. `gone`: this card is to go. `keep`: other cards stay, also without a cable.
    fn bay_change<T>(&mut self, said: Option<String>, gone: Option<u32>, keep: bool, what: impl FnOnce(&mut Settings, &World) -> T) -> T {
        let world = self.bay_world();
        patch::number_cards(&mut self.settings.rules, &mut self.settings.loose);
        let rules = self.settings.rules.clone();
        let loose = self.settings.loose.clone();
        let past = Past { rules: rules.clone(), loose: loose.clone(), cards: self.auto.bay.board.cards() };
        let was = Board::of(&rules, &loose, &world);
        let out = what(&mut self.settings, &world);
        patch::number_cards(&mut self.settings.rules, &mut self.settings.loose);
        for r in &mut self.settings.rules {
            // (a name that was never typed says what it is now)
            if rules.iter().any(|o| o.id == r.id && o != r && o.name == r.name && o.name == patch::name(o, &world)) {
                r.name = patch::name(r, &world);
            }
        }
        // without a trigger, or without anything to do, it is none any more
        let b = Board::of(&self.settings.rules, &self.settings.loose, &world);
        let whole = |b: &Board, id: u32| b.wire(id).is_none_or(|w| !w.whens.is_empty() && !w.thens.is_empty());
        self.settings.rules.retain(|r| whole(&b, r.id) || !whole(&was, r.id));
        let b = Board::of(&self.settings.rules, &self.settings.loose, &world);
        for left in [true, false] {
            for n in was.nodes(left).iter().filter(|_| keep) {
                if !b.nodes(left).iter().any(|o| o.card == n.card) && gone != Some(n.card) {
                    self.settings.loose.add(left, n.part.clone());
                }
            }
        }
        // (one that has a cable now does not lie there any more)
        let b = Board::of(&self.settings.rules, &self.settings.loose, &world);
        for left in [true, false] {
            self.settings.loose.list_mut(left).retain(|p| b.nodes(left).iter().any(|n| n.loose == p.no));
        }
        self.bay_changed(&rules);
        self.bay_past(past, said);
        out
    }

    // ---------------------------------------------------------------- back, and on again

    fn bay_now(&self) -> Past {
        Past { rules: self.settings.rules.clone(), loose: self.settings.loose.clone(), cards: self.auto.bay.board.cards() }
    }

    /// Something was changed: this is how it was. `said`: what is said about it, with a button to undo it.
    fn bay_past(&mut self, was: Past, said: Option<String>) {
        let now = self.bay_now();
        if was.same(&now) && was.cards == now.cards {
            return;
        }
        let b = &mut self.auto.bay;
        // (somebody has changed something elsewhere meanwhile)
        if b.now.as_ref().is_some_and(|n| !n.same(&was)) {
            b.past.clear();
        }
        // (all that is typed into one field at once is one change)
        let one = b.edited.is_some_and(|(serial, at)| serial == b.serial && at.elapsed().as_secs_f32() < ONE_EDIT_S);
        if !(one && !b.past.is_empty() && said.is_none()) {
            b.past.push(was);
            if b.past.len() > MOST_PAST {
                b.past.remove(0);
            }
        }
        b.edited = None;
        b.next.clear();
        b.now = Some(now);
        match said {
            Some(said) => self.gone(said, Before::Board),
            None => self.auto.editor.gone_is_old(),
        }
    }

    /// The last change is taken back, or done again.
    pub(super) fn bay_undo(&mut self, again: bool) {
        let now = self.bay_now();
        let b = &mut self.auto.bay;
        if b.now.as_ref().is_some_and(|n| !n.same(&now)) {
            b.past.clear();
            b.next.clear();
        }
        let Some(to) = (if again { b.next.pop() } else { b.past.pop() }) else { return };
        let was = now.rules.clone();
        if again { &mut b.past } else { &mut b.next }.push(now);
        (b.open, b.adds, b.edited) = (false, None, None);
        b.serial += 1;
        b.order = Some(to.cards.clone());
        if self.settings.cards.is_some() {
            self.settings.cards = Some(to.cards.clone());
        }
        (self.settings.rules, self.settings.loose) = (to.rules.clone(), to.loose.clone());
        self.auto.bay.now = Some(to);
        self.auto.editor.gone_is_old();
        self.bay_changed(&was);
    }

    // ---------------------------------------------------------------- the right button

    fn bay_menu(&mut self, at: Point) {
        let b = &mut self.auto.bay;
        b.mouse = at;
        let on = b.at(at);
        let rule = |b: &Bay, w: usize| b.board.wires[w].rule;
        let sel = match on {
            Some(On::Card(left, i) | On::Play(left, i) | On::Socket(left, i)) => Sel::Card(left, b.board.nodes(left)[i].card),
            Some(On::Box(w, no, _)) if b.boxes(w).iter().any(|m| m.0.parts == [no]) => Sel::Box(rule(b, w), no),
            Some(On::Box(w, ..) | On::Join(w) | On::Splitter(w) | On::Rope(w, _)) => Sel::Wire(rule(b, w)),
            None => return b.choose(Sel::Nothing),
        };
        b.choose(sel);
        let item = |id, icon: &str, label: &str| MenuItem { id, icon: s(icon), label: s(label), red: id == 3 };
        let tries = |on: bool| if on { item(0, "\u{E71A}", "Stop") } else { item(0, "\u{E768}", "Try It") };
        let copy = item(2, "\u{E8C8}", "Duplicate");
        let menu = match sel {
            Sel::Wire(id) => {
                let on = self.settings.rule(id).is_some_and(|r| r.on);
                vec![tries(self.auto_at_work(id)), item(1, "\u{E7E8}", if on { "Turn Off" } else { "Turn On" }), copy, item(3, "\u{E74D}", "Delete")]
            }
            Sel::Box(..) => vec![item(3, "\u{E74D}", "Take Off")],
            _ => vec![tries(self.auto_tries().is_some()), copy, item(3, "\u{E74D}", "Delete")],
        };
        let b = &mut self.auto.bay;
        b.menu = menu;
        b.menu_no += 1;
    }

    /// One more like what is chosen: the card, or the automation with cards of its own.
    fn bay_copy(&mut self) {
        let new = patch::next_card(&mut self.settings.rules, &mut self.settings.loose);
        match self.auto.bay.sel {
            Sel::Card(left, card) => {
                let b = &self.auto.bay;
                let Some(p) = b.node_of(left, card).map(|i| b.board.nodes(left)[i].part.clone()) else { return };
                if self.bay_change(None, None, true, |s, _| s.loose.add(left, Part { card: new, ..p })).is_none() {
                    return self.auto.bay.say("There is no room for more cards.");
                }
                self.auto.bay.open(Sel::Card(left, new));
            }
            Sel::Wire(id) => {
                if self.settings.rules.len() >= MOST_RULES {
                    return self.auto.bay.say("There is no room for more automations.");
                }
                let copy = self.bay_change(None, None, true, |s, world| {
                    let mut r = s.rules.iter().find(|r| r.id == id)?.clone();
                    if r.name != patch::name(&r, world) {
                        r.name = format!("{} (Copy)", r.title());
                    }
                    patch::own_cards(&mut r, new);
                    Some(s.add_rule(r))
                });
                if let Some(id) = copy {
                    self.auto.last.remove(&id);
                    self.auto.bay.choose(Sel::Wire(id));
                }
            }
            _ => return,
        }
        self.auto.bay.seek = true;
    }

    /// What was changed starts anew.
    pub(super) fn bay_changed(&mut self, was: &[Rule]) {
        for o in was {
            let now = self.settings.rule(o.id);
            let there = now.is_some();
            // (one that only has another name goes on)
            if now.map(Rule::bare) != Some(o.bare()) {
                self.auto_leave(o.id);
                self.auto.results.remove(&o.id);
                if !there {
                    self.auto_forget(o.id);
                }
            }
        }
        self.save();
    }

    /// A new automation: this starts that.
    fn bay_plug(&mut self, when: Part, then: Part, net: Option<Net>) {
        if self.settings.rules.len() >= MOST_RULES {
            return self.auto.bay.say("There is no room for more automations.");
        }
        let id = self.bay_change(None, None, true, |s, world| {
            if !s.groups.iter().any(|g| g.name == GROUP) {
                s.groups.push(Group { name: GROUP.into(), shut: false });
            }
            let mut r = Rule { on: true, group: GROUP.into(), when: vec![Part { no: 0, ..when }], then: vec![Part { no: 0, ..then }], ..Default::default() };
            r.number();
            r.name = patch::name(&r, world);
            s.add_rule(r)
        });
        self.auto.last.remove(&id);
        if let Some(n) = net {
            self.auto.bay.nets.push((id, n));
        }
        self.auto.bay.choose(Sel::Wire(id));
    }

    /// One more trigger, or one more action, for this automation.
    fn bay_join_part(&mut self, rule: u32, left: bool, part: Part) {
        let b = &self.auto.bay;
        let has = b.board.wire(rule).is_some_and(|w| if left { &w.whens } else { &w.thens }.iter().any(|e| b.board.nodes(left)[e.node].card == part.card));
        let mut fits = true;
        if !has {
            fits = self
                .bay_change(None, None, true, |s, _| {
                    let r = s.rules.iter_mut().find(|r| r.id == rule)?;
                    if left {
                        r.add(WHENS, usize::MAX, Part { no: 0, ..part })
                    } else {
                        patch::join(r, part)
                    }
                })
                .is_some();
        }
        self.auto.bay.choose(Sel::Wire(rule));
        if !fits {
            self.auto.bay.say("There is no room for more in this automation.");
        }
    }

    /// How the triggers of an automation belong together. None: the next way.
    fn bay_join(&mut self, rule: u32, to: Option<Join>) {
        let Some(r) = self.settings.rule(rule) else { return };
        let now = Join::ALL.iter().position(|j| *j == r.joined()).unwrap_or(0);
        let next = to.or_else(|| (1..=Join::ALL.len()).map(|i| Join::ALL[(now + i) % Join::ALL.len()]).find(|j| r.can_join(*j)));
        match next {
            Some(j) if !r.can_join(j) || j == r.joined() && to.is_none() => {
                let t = if to == Some(Join::All) || to.is_none() {
                    "AND needs triggers that last: only one of them can be a moment, such as a time."
                } else {
                    "NOR needs a trigger that lasts. These are only moments."
                };
                self.auto.bay.say(t);
            }
            Some(j) => {
                self.bay_change(None, None, true, |s, _| {
                    if let Some(r) = s.rules.iter_mut().find(|r| r.id == rule) {
                        r.join = j;
                    }
                });
            }
            None => {}
        }
    }

    /// The box `i` from the shelf goes onto this cable.
    fn bay_put(&mut self, i: usize, wire: usize, goal: Goal) {
        let Some(rule) = self.auto.bay.board.wires.get(wire).map(|w| w.rule) else { return };
        self.auto.bay.choose(Sel::Wire(rule));
        match i {
            WAIT => {
                let ends = self.settings.rule(rule).is_some_and(|r| r.when.iter().any(|p| !p.off && p.lasts()));
                self.bay_box(rule, Section::Do, Part { ends, ..new_wait() }, goal);
            }
            IF => self.auto.bay.adds = Some(Adds { section: Section::Ifs, to: To::Box(rule, goal), search: String::new() }),
            _ => self.auto.bay.adds = Some(Adds { section: Section::When, to: To::Join(rule), search: String::new() }),
        }
    }

    fn bay_box(&mut self, rule: u32, section: Section, p: Part, goal: Goal) {
        let no = self.bay_change(None, None, true, |s, world| patch::insert(s.rules.iter_mut().find(|r| r.id == rule)?, section, p, goal, world));
        match (no, goal) {
            (Some(_), Goal::Wait(no)) | (Some(no), _) => self.auto.bay.open(Sel::Box(rule, no)),
            _ => self.auto.bay.say("There is no room for more in this automation."),
        }
    }

    /// Something was chosen in the window with all that can be added.
    fn bay_added(&mut self, a: Adds, p: Part) {
        let left = a.section == Section::When;
        // (a card of its own, also if there is one like it)
        let card = if a.section == Section::Ifs { 0 } else { patch::next_card(&mut self.settings.rules, &mut self.settings.loose) };
        let p = Part { card, ..p };
        match a.to {
            To::Board => drop(self.bay_change(None, None, true, |s, _| s.loose.add(left, p))),
            To::Plug(from, id) => {
                let b = &self.auto.bay;
                let Some(i) = b.node_of(from, id) else { return };
                let other = b.board.nodes(from)[i].part.clone();
                if let Some(rule) = b.board.one_of(i, b.chosen()).filter(|_| from) {
                    self.bay_join_part(rule, false, p);
                } else if from {
                    self.bay_plug(other, p, None);
                } else {
                    self.bay_plug(p, other, None);
                }
            }
            To::Join(rule) => self.bay_join_part(rule, left, p),
            To::Box(rule, goal) => return self.bay_box(rule, a.section, p, goal),
        }
        // it can be filled in at once
        self.auto.bay.open(Sel::Card(left, card));
        self.auto.bay.seek = true;
    }

    fn bay_delete(&mut self) {
        match self.auto.bay.sel {
            Sel::Nothing => {}
            Sel::Wire(id) => {
                let title = self.settings.rule(id).map(|r| r.title().to_string()).unwrap_or_default();
                self.bay_change(Some(format!("\"{title}\" was deleted.")), None, false, |s, _| s.rules.retain(|r| r.id != id));
            }
            Sel::Box(id, no) => {
                let world = self.bay_world();
                let Some(r) = self.settings.rule(id) else { return };
                let title = r.place(no).zip(r.part(no)).map(|(at, p)| p.title(at.0.slot.section(), &world)).unwrap_or_default();
                self.bay_change(Some(format!("\"{title}\" was taken off.")), None, true, |s, _| s.rules.iter_mut().find(|r| r.id == id).and_then(|r| patch::take(r, no)));
                self.auto.bay.choose(Sel::Wire(id));
            }
            Sel::Card(left, card) => {
                let b = &self.auto.bay;
                let Some(i) = b.node_of(left, card) else { return };
                let title = b.board.nodes(left)[i].title.clone();
                let of = |w: &Wire| if left { &w.whens } else { &w.thens }.iter().find(|e| e.node == i).map(|e| (w.rule, e.parts.clone()));
                let all: Vec<(u32, Vec<u32>)> = b.board.wires.iter().filter_map(of).collect();
                self.bay_change(Some(format!("\"{title}\" was deleted.")), Some(card), true, |s, _| {
                    s.loose.list_mut(left).retain(|p| p.card != card);
                    for r in &mut s.rules {
                        if let Some((_, parts)) = all.iter().find(|a| a.0 == r.id) {
                            parts.iter().for_each(|no| drop(patch::take(r, *no)));
                        }
                    }
                });
            }
        }
    }

    // ---------------------------------------------------------------- what is filled in beside it

    fn bay_target(&self) -> Option<Target> {
        let b = &self.auto.bay;
        match b.sel {
            Sel::Nothing | Sel::Wire(_) => None,
            Sel::Box(id, no) => Some(Target { section: self.settings.rule(id)?.place(no)?.0.slot.section(), rules: vec![(id, no)], loose: 0 }),
            Sel::Card(left, id) => {
                let i = b.node_of(left, id)?;
                let ends = |w: &Wire| {
                    let e = if left { &w.whens } else { &w.thens }.iter().find(|e| e.node == i);
                    e.map(|e| e.parts.iter().map(|no| (w.rule, *no)).collect::<Vec<_>>()).unwrap_or_default()
                };
                Some(Target { section: section(left), rules: b.board.wires.iter().flat_map(ends).collect(), loose: b.board.nodes(left)[i].loose })
            }
        }
    }

    fn bay_part(&self) -> Option<Part> {
        let t = self.bay_target()?;
        match t.rules.first() {
            Some((id, no)) => self.settings.rule(*id)?.part(*no).cloned(),
            None => self.settings.loose.list(t.section == Section::When).iter().find(|p| p.no == t.loose).cloned(),
        }
    }

    /// A field of what is chosen was changed: the same as in the editor, but it counts at once.
    pub(super) fn bay_edit(&mut self, a: AutoAct) {
        // (it was meant for what was chosen before)
        if a.part().is_some_and(|no| no as i32 != self.auto.bay.serial) && !matches!(a, AutoAct::Program(..)) {
            return;
        }
        let (Some(t), Some(part)) = (self.bay_target(), self.bay_part()) else { return };
        let rule = match t.rules.first() {
            Some((id, _)) => self.settings.rule(*id).cloned().unwrap_or_default(),
            None if t.section == Section::When => Rule { when: vec![part.clone()], ..Default::default() },
            None => Rule { then: vec![part.clone()], ..Default::default() },
        };
        let typed = matches!(a, AutoAct::Typed(..));
        if self.auto.bay.typed != self.auto.bay.serial {
            self.auto.bay.typed = self.auto.bay.serial;
            self.auto.editor.is_right();
        }
        let Some(new) = self.edit_part(rule, part.no, a) else { return };
        if new == part {
            return;
        }
        if let Some(gap) = new.gap(t.section).filter(|_| typed && part.gap(t.section).is_none()) {
            return self.auto.editor.is_wrong(part.no, gap);
        }
        let was = self.auto.bay.edit.replace((self.auto.bay.serial, Instant::now()));
        self.auto.bay.edited = was;
        self.bay_change(None, None, false, |s, _| {
            for r in &mut s.rules {
                let id = r.id;
                for (_, no) in t.rules.iter().filter(|x| x.0 == id) {
                    if let Some(p) = r.part_mut(*no) {
                        *p = Part { no: p.no, off: p.off, ..new.clone() };
                    }
                }
            }
            if let Some(p) = s.loose.list_mut(t.section == Section::When).iter_mut().find(|p| p.no == t.loose) {
                *p = Part { no: p.no, ..new };
            }
        });
    }

    /// The card or the automation that is chosen gets another name. Empty: what it is.
    fn bay_name(&mut self, name: &str) {
        if let Sel::Wire(id) = self.auto.bay.sel {
            let name: String = name.chars().take(MOST_NAME).collect();
            let was = self.auto.bay.edit.replace((self.auto.bay.serial, Instant::now()));
            self.auto.bay.edited = was;
            return self.bay_change(None, None, true, |s, world| {
                if let Some(r) = s.rules.iter_mut().find(|r| r.id == id) {
                    r.name = if name.is_empty() { patch::name(r, world) } else { name };
                }
            });
        }
        let Sel::Card(left, card) = self.auto.bay.sel else { return };
        let Some(i) = self.auto.bay.node_of(left, card) else { return };
        let name: String = name.chars().take(MOST_NAME).collect();
        if self.auto.bay.board.nodes(left)[i].part.called != name {
            self.bay_change(None, None, false, |s, _| patch::call(&mut s.rules, &mut s.loose, card, &name));
        }
    }

    fn fill_bay_adding(&mut self, w: &SettingsWindow, world: &World) {
        match &self.auto.bay.adds {
            Some(a) => {
                let title = match (a.section, a.to) {
                    (Section::When, To::Join(_)) => "Join Another When",
                    (Section::When, _) => "Add When",
                    (Section::Ifs, To::Box(_, Goal::Wait(_))) => "Wait Only If",
                    (Section::Ifs, _) => "Add Condition",
                    (Section::Do, _) => "Add Then",
                };
                let triggers = matches!(a.to, To::Box(r, _) if self.settings.rule(r).is_some_and(|r| r.when.len() > 1));
                self.fill_kinds(w, a.section, &a.search, title, true, triggers, world);
            }
            None => w.set_a_adding(s("")),
        }
    }

    // ---------------------------------------------------------------- what ran

    /// It was triggered. `stop`: but this condition was not met (0: it still ran). Returns the number of the run.
    pub(super) fn note_run(&mut self, r: &Rule, by: u32, stop: Option<u32>) -> u64 {
        let w = self.bay_world().of(r);
        let title = |s, no: u32| r.part(no).map(|p| p.title(s, &w)).unwrap_or_default();
        let (what, why) = match stop {
            Some(0) => (format!("{} did nothing", r.title()), "It was still running from before".into()),
            Some(no) => (format!("{} did nothing", r.title()), format!("Stopped. Not true at the time: {}", title(Section::Ifs, no))),
            None => (format!("{} started", r.title()), title(Section::When, by)),
        };
        let no = self.auto.runs.iter().map(|r| r.no).max().unwrap_or(0) + 1;
        let run = Run {
            at: chrono::Utc::now().timestamp(),
            rule: r.id,
            by,
            did: vec![],
            stop,
            what,
            why,
            runs: stop.is_none(),
            no,
            past: r.ifs.iter().map(|p| p.no).collect(),
            ..Default::default()
        };
        if self.bay_is_seen() {
            self.bay_spark(&run);
        }
        patch::note(&mut self.auto.runs, run);
        self.save_runs();
        no
    }

    /// It has come past these boxes.
    pub(super) fn run_past(&mut self, no: u64, past: impl Iterator<Item = u32>) {
        if let Some(r) = self.auto.runs.iter_mut().find(|r| r.no == no && no != 0) {
            r.past.extend(past);
        }
    }

    /// Why it, or one of its branches, goes no further, and at which box that is.
    pub(super) fn run_note(&mut self, no: u64, why: &str, at: Option<u32>) {
        if let Some(r) = self.auto.runs.iter_mut().find(|r| r.no == no && no != 0) {
            r.fell.extend(at);
            if !r.note.contains(why) {
                r.note = if r.note.is_empty() { why.into() } else { format!("{}. {why}", r.note) };
            }
        }
    }

    /// What it has done until now, and whether it is over. `failed`: what did not work.
    pub(super) fn run_did(&mut self, no: u64, did: Option<u32>, over: bool, failed: &str) {
        let Some(i) = self.auto.runs.iter().position(|r| r.no == no && no != 0) else { return };
        let r = &mut self.auto.runs[i];
        if let Some(d) = did.filter(|d| !r.did.contains(d)) {
            r.did.push(d);
        }
        r.runs = !over;
        let (id, did) = (r.rule, r.did.clone());
        if let Some(rule) = self.settings.rule(id) {
            let w = self.bay_world().of(rule);
            let did: Vec<&Part> = did.iter().filter_map(|no| rule.part(*no)).filter(|p| !matches!(p.kind.as_str(), "wait" | "await")).collect();
            let (what, title) = (patch::what(&did, &w), rule.title().to_string());
            let r = &mut self.auto.runs[i];
            r.what = if what.is_empty() { format!("{title} {}", if over { "did nothing" } else { "started" }) } else { what.clone() };
            let note = r.note.clone();
            r.why = match (what.is_empty(), failed.is_empty()) {
                (true, true) if over && !note.is_empty() => note,
                (false, true) if !note.is_empty() => format!("By {title}. {note}"),
                (_, false) => format!("By {title}. Not all of it worked: {failed}"),
                (true, _) if over => "Nothing in it was to be done".into(),
                (true, _) => r.why.clone(),
                _ => format!("By {title}"),
            };
        }
        if over {
            self.save_runs();
        }
    }
}
