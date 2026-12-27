//! Settings > Automations > Patch Bay (core/patch.rs): the board, and what ran.

use crate::app::auto::TRY;
use crate::app::autoedit::clock;
use crate::app::designer::model;
use crate::app::state::App;
use crate::app::theme;
use crate::app::ui::s;
use crate::{BoardCable, BoardMark, BoardNode, BoardRun, BoardSpark, BoardSpot, BoardView, SettingsWindow};
use slint::{Color, Image};
use windowsill::core::appearance::mix;
use windowsill::core::auto::{Rule, Section, MOST_RULES};
use windowsill::core::choose::World;
use windowsill::core::notice;
use windowsill::core::patch::{self, Board, Lay, Node, Point, Run, COLORS, EACH, NODE, TOP};
use windowsill::core::protocol::Cause;

/// So many of the last runs are shown.
const RUNS: usize = 12;

#[derive(Default)]
pub struct Bay {
    /// The automation that is chosen, and the run.
    rule: Option<u32>,
    run: Option<u64>,
    /// A new spark goes along.
    spark: i32,
    lit: Vec<Vec<Point>>,
    red: bool,
    /// What is tried out from here.
    tried: Run,
    board: Board,
    lay: Lay,
    /// What the page shows now.
    shown: Option<Shown>,
}

#[derive(Debug, Clone, Copy)]
pub enum BayAct {
    /// Something on the board was clicked.
    Tap(f32, f32),
    /// A cable was pulled from this trigger to here.
    Pull(usize, f32, f32),
    Run(usize),
    Try,
    Open,
    On(bool),
    Unplug,
}

/// All that is seen of it.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    board: Board,
    width: f32,
    rule: Option<u32>,
    run: Option<u64>,
    runs: Vec<Run>,
    name: String,
    text: String,
    on: bool,
    /// It is one of Home Assistant.
    home: bool,
    trying: bool,
    said: String,
    spark: i32,
    dark: bool,
    accent: u32,
    day: String,
}

fn color(c: u32) -> Color {
    Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn curve(c: &[Point; 4]) -> String {
    format!("M {:.1} {:.1} C {:.1} {:.1} {:.1} {:.1} {:.1} {:.1}", c[0].0, c[0].1, c[1].0, c[1].1, c[2].0, c[2].1, c[3].0, c[3].1)
}

fn node_at(y: f32, n: usize) -> Option<usize> {
    let i = ((y - TOP + EACH / 2.0) / EACH).floor();
    (i >= 0.0 && (i as usize) < n && (y - TOP - i * EACH).abs() <= NODE / 2.0).then_some(i as usize)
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
    fn bay_icon(&self, icon: &str, device: &str) -> Image {
        let own = Some(device).filter(|d| !d.is_empty()).and_then(|id| Some(self.icon_of(id, &self.home.device(id)?).to_string()));
        self.icon_image(own.as_deref().unwrap_or(icon))
    }

    pub(super) fn fill_board(&mut self, w: &SettingsWindow) {
        let width = w.get_a_board_width();
        if width < 100.0 {
            return;
        }
        let world = self.bay_world();
        let b = &self.auto.bay;
        let rule = b.rule.and_then(|id| self.settings.rule(id));
        let pal = theme::palette();
        let runs: Vec<Run> = self.auto.runs.iter().take(RUNS).cloned().collect();
        let board = Board::of(&self.settings.rules, &world, &runs);
        let there = self.home_run().filter(|r| board.wire(r.rule).is_some());
        let home = there.and_then(|r| r.home.as_ref());
        let shown = Shown {
            board,
            width,
            rule: rule.map(|r| r.id).or(there.map(|r| r.rule)),
            run: b.run,
            runs,
            name: rule.map(|r| r.title().to_string()).or(home.map(|h| h.name.clone())).unwrap_or_default(),
            text: rule.map(|r| patch::sentence(r, &world)).or(home.map(patch::home_sentence)).unwrap_or_default(),
            home: home.is_some(),
            on: rule.is_some_and(|r| r.on),
            trying: self.auto_tries().is_some(),
            said: self.auto.results.get(&TRY).map(|t| format!("Not all of it worked. {t}")).unwrap_or_default(),
            spark: b.spark,
            dark: pal.dark,
            accent: pal.accent,
            day: chrono::Local::now().date_naive().to_string(),
        };
        if b.shown.as_ref() == Some(&shown) {
            return;
        }
        let lay = shown.board.lay(width);
        w.set_a_bay(self.board_view(&shown, &lay));
        let b = &mut self.auto.bay;
        (b.board, b.lay, b.shown) = (shown.board.clone(), lay, Some(shown));
    }

    fn board_view(&self, v: &Shown, lay: &Lay) -> BoardView {
        // (two lines)
        let most = ((lay.node - 60.0) / 6.6 * 2.0) as usize - 4;
        let title = |t: &str| if t.chars().count() > most { format!("{}…", t.chars().take(most - 1).collect::<String>().trim_end()) } else { t.into() };
        let nodes = |all: &[Node]| {
            model(all.iter().map(|n| BoardNode { title: s(&title(&n.title)), icon: self.bay_icon(n.icon, &n.device), fixed: n.part.kind.is_empty() }).collect::<Vec<_>>())
        };
        let wire = |i: usize| &v.board.wires[i];
        let chosen = |i: usize| v.rule == Some(wire(i).rule);
        // (with many of them the chosen one stands out)
        let faint = |i: usize| !wire(i).on || v.rule.is_some() && !chosen(i) && v.board.wires.len() > 4;
        let of = |i: usize| color(COLORS[wire(i).whens.first().map_or(0, |e| e.node) % COLORS.len()]);
        let run = v.run.and_then(|no| v.runs.iter().find(|r| r.no == no));
        let stop = run.and_then(|r| r.stop);
        // (the chosen one is in front)
        let mut cables: Vec<_> = lay.cables.iter().collect();
        cables.sort_by_key(|c| (chosen(c.wire), wire(c.wire).on));
        let mut plugs: Vec<_> = lay.plugs.iter().collect();
        plugs.sort_by_key(|p| chosen(p.wire));
        BoardView {
            whens: nodes(&v.board.whens),
            thens: nodes(&v.board.thens),
            cables: model(
                cables
                    .into_iter()
                    .map(|c| BoardCable {
                        d: s(&if wire(c.wire).home { patch::dotted(&c.at) } else { curve(&c.at) }),
                        color: of(c.wire),
                        faint: faint(c.wire),
                        chosen: chosen(c.wire),
                    })
                    .collect(),
            ),
            marks: model(
                plugs
                    .into_iter()
                    .map(|p| {
                        let m = p.mark.clone().unwrap_or_default();
                        let red = chosen(p.wire) && stop.is_some_and(|no| m.parts.contains(&no));
                        BoardMark {
                            x: p.at.0,
                            y: p.at.1,
                            icon: self.bay_icon(m.icon, &m.device),
                            label: s(&m.label),
                            color: of(p.wire),
                            faint: faint(p.wire),
                            chosen: chosen(p.wire),
                            red,
                        }
                    })
                    .collect(),
            ),
            runs: model(
                v.runs
                    .iter()
                    .map(|r| BoardRun { time: s(&clock(r.at)), what: s(&r.what), why: s(&r.why), stopped: r.stop.is_some(), chosen: v.run == Some(r.no), now: r.runs })
                    .collect(),
            ),
            sparks: model(
                self.auto.bay.lit.iter().map(|l| BoardSpark { points: model(l.iter().map(|p| BoardSpot { x: p.0, y: p.1 }).collect()), red: self.auto.bay.red }).collect(),
            ),
            spark: v.spark,
            height: lay.height,
            node: lay.node,
            chosen: v.rule.is_some(),
            name: s(&v.name),
            text: s(&v.text),
            on: v.on,
            home: v.home,
            trying: v.trying,
            said: s(&v.said),
            wire_ink: color(if v.dark { 0xffffff } else { 0x10181c }),
            jack: color(mix(theme::palette().text_faint, theme::palette().bg, 0.2)),
        }
    }

    fn choose_wire(&mut self, rule: Option<u32>, run: Option<Run>) {
        self.auto_forget_try();
        let b = &mut self.auto.bay;
        b.lit = run.as_ref().map(|r| b.lay.sparks(&b.board, r)).unwrap_or_default();
        b.red = run.as_ref().is_some_and(|r| r.stop.is_some());
        b.spark += !b.lit.is_empty() as i32;
        (b.rule, b.run) = (rule, run.map(|r| r.no).filter(|no| *no != 0));
    }

    /// What is tried out has done this: a spark goes to all it did until now.
    pub(super) fn try_did(&mut self, no: u32) {
        let b = &mut self.auto.bay;
        if b.rule == Some(b.tried.rule) {
            b.tried.did.push(no);
            b.lit = b.lay.sparks(&b.board, &b.tried);
            b.red = false;
            b.spark += 1;
        }
    }

    /// Nothing of the last try is shown any more.
    fn auto_forget_try(&mut self) {
        if self.auto_tries().is_some() {
            self.auto_try_stop();
        }
        self.auto_forget(TRY);
        self.auto.results.remove(&TRY);
    }

    pub(super) fn set_bay(&mut self, a: BayAct) {
        let chosen = self.auto.bay.rule.and_then(|id| self.settings.rules.iter().position(|r| r.id == id));
        match a {
            BayAct::Tap(x, y) => {
                let b = &self.auto.bay;
                let width = b.shown.as_ref().map_or(0.0, |v| v.width);
                let on_node = match x {
                    x if x < b.lay.node + 26.0 => node_at(y, b.board.whens.len()).map(|i| (true, i)),
                    x if x > width - b.lay.node - 26.0 => node_at(y, b.board.thens.len()).map(|i| (false, i)),
                    _ => None,
                };
                let next = match on_node {
                    // (one after the other of those that are plugged in there)
                    Some((left, i)) => {
                        let all: Vec<u32> = b.board.wires.iter().filter(|w| if left { &w.whens } else { &w.thens }.iter().any(|e| e.node == i)).map(|w| w.rule).collect();
                        let at = all.iter().position(|r| Some(*r) == b.rule).map_or(0, |p| p + 1);
                        all.get(at % all.len().max(1)).copied()
                    }
                    None => b.lay.hit((x, y)).map(|i| b.board.wires[i].rule),
                };
                self.choose_wire(next, None);
            }
            BayAct::Pull(i, x, y) => {
                let b = &self.auto.bay;
                let width = b.shown.as_ref().map_or(0.0, |v| v.width);
                let Some(when) = b.board.whens.get(i).filter(|n| !n.part.kind.is_empty()).cloned() else { return };
                let then = node_at(y, b.board.thens.len()).filter(|_| x > width - b.lay.node - 40.0).map(|i| b.board.thens[i].clone()).filter(|n| !n.part.kind.is_empty());
                if self.settings.rules.len() >= MOST_RULES {
                    return;
                }
                let mut r = Rule { on: true, when: vec![when.part.clone()], ..Default::default() };
                if let Some(t) = &then {
                    (r.then, r.name) = (vec![t.part.clone()], patch::name(&when, t));
                }
                r.number();
                if then.is_none() || r.gap().is_some() {
                    // (into the open: what it does is chosen in the builder)
                    return self.build(r, then.is_none());
                }
                let id = self.settings.add_rule(r);
                self.auto.last.remove(&id);
                self.save();
                self.choose_wire(Some(id), None);
            }
            BayAct::Run(i) => {
                if let Some(r) = self.auto.runs.get(i).cloned() {
                    let rule = self.settings.rule(r.rule).map(|r| r.id).or(r.home.is_some().then_some(r.rule));
                    self.choose_wire(rule, Some(r));
                }
            }
            BayAct::Try if self.auto_tries().is_some() => self.auto_try_stop(),
            BayAct::Try => {
                let Some(r) = chosen.map(|i| self.settings.rules[i].clone()) else { return };
                let by = r.when.iter().find(|p| !p.off).map_or(0, |p| p.no);
                self.choose_wire(Some(r.id), None);
                self.auto.bay.tried = Run { rule: r.id, by, ..Default::default() };
                self.auto_try(&r, by, vec![]);
            }
            BayAct::Open if self.home_run().is_some() => {
                let page = self.home_run().and_then(|r| r.home.as_ref()).and_then(|h| notice::page(&h.page, &self.settings.connection.address));
                if let Some(p) = page {
                    crate::app::sys::open_url(&p);
                }
            }
            BayAct::Open => {
                if let Some(r) = chosen.map(|i| self.settings.rules[i].clone()) {
                    self.auto_forget_try();
                    self.open_rule(r.clone(), r);
                }
            }
            BayAct::On(on) => {
                if let Some(i) = chosen {
                    self.turn_rule(i, on);
                }
            }
            BayAct::Unplug => {
                if let Some(i) = chosen {
                    self.choose_wire(None, None);
                    self.remove_rule(i);
                }
            }
        }
    }

    // ---------------------------------------------------------------- what ran

    /// The last run of the automation that is chosen, if it is one of Home Assistant.
    fn home_run(&self) -> Option<&Run> {
        let b = &self.auto.bay;
        let of = |r: &&Run| r.home.is_some() && Some(r.rule) == b.rule;
        self.auto.runs.iter().find(|r| Some(r.no) == b.run && of(r)).or_else(|| self.auto.runs.iter().find(of))
    }

    /// An automation of Home Assistant has changed a device.
    pub(super) fn home_did(&mut self, c: &Cause) {
        let Some(d) = self.home.device(&c.id) else { return };
        let world = self.bay_world();
        let name = world.devices.iter().find(|w| w.0 == c.id).map_or_else(|| d.name.clone(), |w| w.1.clone());
        patch::note_home(&mut self.auto.runs, c, &name, &d, chrono::Utc::now().timestamp());
        self.save_runs();
    }

    pub(super) fn forget_home_runs(&mut self) {
        self.auto.runs.retain(|r| r.home.is_none());
        self.save_runs();
    }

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
        let run = Run { at: chrono::Utc::now().timestamp(), rule: r.id, by, did: vec![], stop, what, why, home: None, runs: stop.is_none(), no };
        patch::note(&mut self.auto.runs, run);
        self.save_runs();
        no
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
            let titles: Vec<String> =
                did.iter().filter_map(|no| rule.part(*no)).filter(|p| !matches!(p.kind.as_str(), "wait" | "await")).map(|p| p.title(Section::Do, &w)).collect();
            let title = rule.title().to_string();
            let r = &mut self.auto.runs[i];
            r.what = if titles.is_empty() { format!("{title} {}", if over { "did nothing" } else { "started" }) } else { patch::what(&titles) };
            r.why = match (titles.is_empty(), failed.is_empty()) {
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
