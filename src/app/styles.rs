//! The styles of a tile beside the classic one.
//!
//! `What` is what a tile shows and does, whatever its style. `plan` says where the parts of it go in each style and
//! size, `Skin` has the colors, and the parts are drawn further down. For one more style: a name in `core::tiles`,
//! its colors in `skin`, its places in `plan`, and what is special about its parts.

use crate::app::cards;
use crate::app::graph::Graph;
use crate::app::lists::List;
use crate::app::look::{hues, look, tone, ICON, INK};
use crate::app::paint::{Corners, ALL};
use crate::app::panel::{Act, Draw, Maker};
use crate::app::pctiles::chosen;
use crate::app::pictures::Art;
use crate::app::sheet::{cell_count, cells, Bar, Face};
use crate::app::text::{font, measure, Align, Font};
use crate::app::theme::Palette;
use crate::app::tiles::{brief, can, click, is_active, more, song, More, Now, TileView};
use crate::app::weather::degrees;
use apart::{is_apart, turns};
use std::sync::Arc;

mod apart;
mod keys;
mod pc;

use windows::Win32::Foundation::RECT;
use windowsill::core::appearance::{clear, mix};
use windowsill::core::glyph;
use windowsill::core::home::{amount, cover_word, from_level, number, speeds, with_unit, word};
use windowsill::core::pc::is_own;
use windowsill::core::protocol::Action;
use windowsill::core::tiles::{self, Size, Style};

const WHITE: u32 = 0xffffff;
/// Behind the picture of a camera.
const DARK: u32 = 0x10181c;

/// x, y, width, height
pub type Area = (f32, f32, f32, f32);

// -------------------------------------------------------------------- where the parts go

#[derive(Clone, Copy, PartialEq)]
enum Len {
    /// As much as what is in it needs.
    Auto,
    Fixed(f32),
    /// A share of what is left.
    Share(f32),
}

fn len(s: &str) -> Len {
    match (s.trim(), s.trim().strip_suffix("fr")) {
        (_, Some(n)) => Len::Share(n.parse().unwrap_or(1.0)),
        (s, _) => s.parse().map_or(Len::Auto, Len::Fixed),
    }
}

/// Where the parts named in `plan` are. It has rows with a height each, and after "|" the widths of the columns:
/// "ic tx: 38 / pr pr: 1fr | auto 1fr". A part that is named more than once covers all of these cells, and "." is
/// free. `want`: the size a part needs, None: it is not there. A row or column with nothing in it takes no room.
fn lay<'a>(plan: &'a str, (x, y, w, h): Area, gap: (f32, f32), want: &dyn Fn(&str) -> Option<(f32, f32)>) -> Vec<(&'a str, Area)> {
    let (rows, cols) = plan.split_once('|').unwrap_or((plan, "1fr"));
    let rows: Vec<(Vec<&str>, Len)> = rows.split('/').filter_map(|r| r.split_once(':')).map(|(names, h)| (names.split_whitespace().collect(), len(h))).collect();
    let cols: Vec<Len> = cols.split_whitespace().map(len).collect();
    // each part once: its columns and rows from and to
    let mut parts: Vec<(&str, [usize; 4], (f32, f32))> = vec![];
    for (r, (names, _)) in rows.iter().enumerate() {
        for (c, name) in names.iter().enumerate() {
            if let Some(p) = parts.iter_mut().find(|p| p.0 == *name) {
                p.1 = [p.1[0].min(c), p.1[1].max(c), p.1[2].min(r), p.1[3].max(r)];
            } else if let Some(size) = want(name) {
                parts.push((name, [c, c, r, r], size));
            }
        }
    }
    // the tracks one way: where each begins, and how long it is
    let tracks = |all: &[Len], at: usize, from: f32, room: f32, gap: f32| -> Vec<(f32, f32)> {
        let alone = |i: usize| parts.iter().filter(move |p| p.1[at] == i && p.1[at + 1] == i);
        let size = |p: &(&str, [usize; 4], (f32, f32))| if at == 0 { p.2 .0 } else { p.2 .1 };
        let there: Vec<bool> = all
            .iter()
            .enumerate()
            .map(|(i, l)| match l {
                Len::Share(_) => parts.iter().any(|p| (p.1[at]..=p.1[at + 1]).contains(&i)) || at == 2 && rows[i].0.iter().all(|n| *n == "."),
                _ => alone(i).next().is_some(),
            })
            .collect();
        let mut long: Vec<f32> = all
            .iter()
            .enumerate()
            .map(|(i, l)| match l {
                _ if !there[i] => 0.0,
                Len::Fixed(v) => *v,
                Len::Auto => alone(i).map(size).fold(0.0, f32::max),
                Len::Share(_) => 0.0,
            })
            .collect();
        let gaps = gap * (there.iter().filter(|t| **t).count().max(1) - 1) as f32;
        let left = room - gaps - long.iter().sum::<f32>();
        let shares: f32 = all.iter().zip(&there).map(|(l, t)| if let (Len::Share(n), true) = (l, t) { *n } else { 0.0 }).sum();
        for (i, l) in all.iter().enumerate() {
            if let (Len::Share(n), true) = (l, there[i]) {
                long[i] = (left * n / shares).max(0.0);
            }
        }
        // (with nothing to take what is left, all of it is in the middle)
        let mut at = from + if shares == 0.0 { (left / 2.0).max(0.0) } else { 0.0 };
        let mut out = vec![];
        for (l, t) in long.iter().zip(&there) {
            out.push((at, *l));
            at += if *t { l + gap } else { 0.0 };
        }
        out
    };
    let across = tracks(&cols, 0, x, w, gap.1);
    let heights: Vec<Len> = rows.iter().map(|r| r.1).collect();
    let down = tracks(&heights, 2, y, h, gap.0);
    let reach = |t: &[(f32, f32)], a: usize, b: usize| {
        let there: Vec<_> = t[a..=b.min(t.len() - 1)].iter().filter(|t| t.1 > 0.0).collect();
        there.first().zip(there.last()).map_or((t[a].0, 0.0), |(a, b)| (a.0, b.0 + b.1 - a.0))
    };
    parts
        .iter()
        .map(|p| {
            let ((x, w), (y, h)) = (reach(&across, p.1[0], p.1[1]), reach(&down, p.1[2], p.1[3]));
            (p.0, (x, y, w, h))
        })
        .collect()
}

/// `h` high in the middle of `r`, or all of it if it is not as high.
fn middle(r: Area, h: f32) -> Area {
    let h = h.min(r.3);
    (r.0, r.1 + (r.3 - h) / 2.0, r.2, h)
}

fn square(r: Area, side: f32) -> Area {
    let side = side.min(r.3).min(r.2);
    (r.0 + (r.2 - side) / 2.0, r.1 + (r.3 - side) / 2.0, side, side)
}

// -------------------------------------------------------------------- what is on a tile

/// A button.
#[derive(Clone)]
struct Key {
    label: String,
    icon: &'static str,
    chosen: bool,
    /// None: it cannot be pressed now.
    act: Option<Act>,
}

fn key(label: &str, icon: &'static str, chosen: bool, act: Option<Act>) -> Key {
    Key { label: label.into(), icon, chosen, act }
}

struct Slide {
    level: u8,
    low: u8,
    middle: Option<u8>,
    steps: u32,
}

struct What<'a> {
    t: &'a TileView,
    id: &'a str,
    kind: &'a str,
    icon: String,
    /// As it is, and without its room.
    name: Option<(String, String)>,
    state: String,
    /// What a large tile says below the name.
    more_words: String,
    /// The state as a number and its unit, or as a word alone.
    value: (String, String),
    on: bool,
    usable: bool,
    tap: Option<Act>,
    more: Option<More>,
    slide: Option<Slide>,
    /// A little less, and a little more.
    nudges: [Option<Act>; 2],
    /// Between minus and plus. False: they cannot be used.
    step: Option<(String, bool)>,
    keys: Vec<Key>,
    /// The large buttons of the style that has no sliders.
    pads: Vec<Key>,
    dots: Vec<(u32, Action, bool)>,
    options: Vec<Key>,
    /// The mode of a thermostat.
    mode: Option<String>,
    play: Vec<Key>,
    art: Option<Arc<Art>>,
    /// Percent of a song, or of the steps of a button.
    song: Option<u8>,
    place: String,
}

/// "70%" as a number and what comes after it. A degree sign stays with the number.
fn split(v: &str) -> (String, String) {
    let end = v.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))).unwrap_or(v.len());
    if end == 0 || v[..end].trim_matches('-').is_empty() || v[end..].starts_with('°') {
        return (v.into(), String::new());
    }
    (v[..end].into(), v[end..].into())
}

impl What<'_> {
    /// The choices of a list as far as there is room for six, the one that is chosen among them.
    fn few_options(&self) -> Vec<Key> {
        const MOST: usize = 6;
        let mut all = self.options.clone();
        if all.len() > MOST {
            if let Some(i) = all.iter().position(|o| o.chosen).filter(|i| *i > MOST - 2) {
                all.swap(MOST - 2, i);
            }
            all.truncate(MOST - 1);
            all.push(key("More", "", false, Some(self.lists())));
        }
        all
    }

    fn is(&self, kinds: &[&str]) -> bool {
        kinds.contains(&self.kind)
    }
    fn media(&self) -> bool {
        self.kind == "media_player"
    }
    fn list(&self) -> bool {
        self.is(&["select", "input_select"])
    }
    fn act(&self, action: Action) -> Act {
        Act::Do { device: self.id.into(), action }
    }
    fn lists(&self) -> Act {
        Act::List(List::Device(self.id.into()))
    }
}

fn what<'a>(now: &Now, t: &'a TileView) -> What<'a> {
    let id = t.id.as_str();
    let mut w = What {
        t,
        id,
        kind: "",
        icon: glyph::known(Some(&t.icon), "help-circle-outline").into(),
        name: t.show_name.then(|| (t.name.clone(), t.short.clone())),
        state: if now.online { "Not shared".into() } else { "Waiting".into() },
        more_words: String::new(),
        value: Default::default(),
        on: false,
        usable: false,
        tap: None,
        more: None,
        slide: None,
        nudges: [None, None],
        step: None,
        keys: vec![],
        pads: vec![],
        dots: vec![],
        options: vec![],
        mode: None,
        play: vec![],
        art: None,
        song: None,
        place: String::new(),
    };
    let Some(d) = &t.device else { return w };
    let usable = d.available && now.reaches(id);
    let ran = now.ran == Some(id);
    let own = d.kind == cards::MACRO;
    (w.kind, w.usable) = (d.kind.as_str(), usable);
    w.tap = click(id, d).filter(|a| usable || matches!(a, Act::Open { .. }));
    if !usable {
        w.state = if d.available { String::new() } else { "Not available".into() };
        return w;
    }
    let act = |action: Action| Act::Do { device: id.into(), action };
    let lists = || Act::List(List::Device(id.into()));
    let run = |ok: bool, name: &'static str| ok.then(|| act(Action::Press(name)));
    let state = d.state.as_deref().unwrap_or("");
    let on = d.on == Some(true);
    let level = tiles::level(d);
    let muted = d.muted == Some(true);
    let large = matches!(t.size, Size::Large | Size::Banner);
    let nudge = |up: bool| match level {
        // (a number goes by its own steps)
        _ if d.target.is_some() => Some(Act::Step { device: id.into(), up }),
        Some((level, _)) => Some(Act::Nudge { device: id.into(), level, up }),
        None => None,
    };
    let to = |level: u8| match d.target.and(from_level(d, level)) {
        Some(v) => Action::Target(v),
        None => Action::Level(level),
    };
    w.nudges = [nudge(false), nudge(true)];
    w.on = is_active(d) || ran || own || matches!(d.kind.as_str(), "volume" | "number" | "input_number") && !muted && level.is_some_and(|l| l.0 > 0) || w.list() && !is_own(id);
    w.more = more(id, d, now).filter(|_| !matches!(d.kind.as_str(), "cover" | "valve") || !large);
    w.art = now.art.iter().find(|a| a.0 == id).map(|a| a.1.clone());
    w.slide = level.map(|(level, low)| Slide { level, low, middle: tiles::middle(d), steps: d.steps.filter(|n| d.kind == "fan" && (2..=6).contains(n)).unwrap_or(0) });
    w.state = match d.kind.as_str() {
        _ if ran => "Done".into(),
        _ if cards::is_chip(d) && !own => String::new(),
        "climate" => d.current.map_or_else(|| word(d), |c| format!("Now {}", with_unit(&number(c), d.unit.as_deref()))),
        _ => brief(d),
    };
    w.more_words = w.state.clone();
    let mut value = w.state.clone();
    match d.kind.as_str() {
        "light" => {
            w.more_words = match (d.kelvin, &d.color) {
                _ if !on => "Off",
                (Some(k), _) if k < 3300 => "Warm White",
                (Some(k), _) if k < 5000 => "White",
                (Some(_), _) => "Cool White",
                (None, Some(_)) if d.can_color => "Color",
                _ => "",
            }
            .into();
            w.dots = cards::swatches(d);
            w.pads.push(key(if on { "Off" } else { "On" }, "power", false, Some(act(if on { Action::Off } else { Action::On }))));
            if level.is_some() {
                w.pads.extend([key("Darker", "minus", false, nudge(false)), key("Brighter", "plus", false, nudge(true))]);
            }
            if d.can_color || d.can_temp {
                w.pads.push(key("Color", "palette", false, Some(lists())));
            }
        }
        "fan" => {
            let now = if on { d.level.unwrap_or(0) } else { 0 };
            let speeds = speeds(d);
            if let Some(i) = speeds.iter().position(|s| on && s.1.abs_diff(now) <= 1) {
                w.more_words = format!("Speed {} of {}", i + 1, speeds.len());
            }
            let speed = |(name, at): (String, u8)| key(if name == "Medium" { "Med" } else { &name }, "", at.abs_diff(now) <= 1, Some(act(Action::Level(at))));
            w.keys = speeds.into_iter().map(speed).collect();
            w.pads.push(key(if on { "Off" } else { "On" }, "power", false, Some(act(if on { Action::Off } else { Action::On }))));
            if w.keys.is_empty() && level.is_some() {
                w.pads.extend([key("Slower", "minus", false, nudge(false)), key("Faster", "plus", false, nudge(true))]);
            }
            w.pads.extend(w.keys.iter().cloned());
            if w.keys.is_empty() && !d.modes.is_empty() {
                w.keys.push(key(&if d.mode.is_some() { chosen(d) } else { "Mode".into() }, "", false, Some(lists())));
            }
        }
        "cover" | "valve" => {
            value = match level {
                Some((l, _)) if state == "open" && l < 100 && d.only_tilt().is_none() => format!("{l}%"),
                _ => brief(d),
            };
            w.more_words = if d.only_tilt().is_some() { brief(d) } else { cover_word(d) };
            let all = [("Open", "chevron-up", "open"), ("Stop", "stop", "stop"), ("Close", "chevron-down", "close")];
            w.keys = all.into_iter().filter(|k| can(d, k.2)).map(|(name, icon, what)| key(name, icon, false, run(true, what))).collect();
            w.pads = w.keys.clone();
            if level.is_some() && d.only_tilt().is_none() {
                w.pads.push(key("Half", "arrow-collapse-vertical", false, Some(act(Action::Level(50)))));
            }
        }
        "climate" => {
            let unit = d.unit.as_deref();
            let steps = |up| Some(Act::Step { device: id.into(), up }).filter(|_| d.target.is_some());
            w.step = Some(match (d.target, d.low, d.high) {
                (Some(t), ..) => (with_unit(&number(t), unit), true),
                (None, Some(low), Some(high)) => (format!("{}–{}", number(low), with_unit(&number(high), unit)), false),
                _ => (word(d), false),
            });
            value = w.step.as_ref().map(|s| s.0.clone()).unwrap_or_default();
            if t.size == Size::Small {
                w.state = value.clone();
            }
            let usual = |id: &str| matches!(id, "cool" | "heat" | "off" | "auto");
            let is = |id: &str| d.mode.as_deref() == Some(id);
            w.keys = d.modes.iter().filter(|m| usual(&m.id)).take(4).map(|m| key(&m.name, "", is(&m.id), Some(act(Action::Mode(m.id.clone()))))).collect();
            w.mode = d.mode.as_ref().map(|_| chosen(d));
            if d.target.is_some() {
                w.pads.extend([key("Cooler", "minus", false, steps(false)), key("Warmer", "plus", false, steps(true))]);
            }
            for (mode, icon) in [("cool", "snowflake"), ("heat", "fire"), ("off", "power")] {
                if let Some(m) = d.modes.iter().find(|m| m.id == mode).filter(|_| w.pads.len() < 4) {
                    w.pads.push(key(&m.name, icon, is(mode), Some(act(Action::Mode(if is(mode) && mode != "off" { "off".into() } else { m.id.clone() })))));
                }
            }
            // (what the buttons on it do not reach)
            let rest = !d.fans.is_empty() || !d.presets.is_empty() || d.modes.iter().any(|m| !usual(&m.id));
            w.more = w.more.take().filter(|_| large && rest);
        }
        "humidifier" => {
            w.step = d.target.map(|t| (format!("{}%", number(t)), true)).filter(|_| large);
            value = match d.target {
                Some(t) if on => format!("{}%", number(t)),
                _ => word_of(on),
            };
            w.state = value.clone();
            w.more_words = d.current.map_or_else(|| word_of(on), |c| format!("Now {}%", number(c)));
            w.keys = vec![key("On", "", on, Some(act(Action::On))), key("Off", "", !on, Some(act(Action::Off)))];
            if d.target.is_some() {
                w.pads.extend([key("Drier", "minus", false, nudge(false)), key("Damper", "plus", false, nudge(true))]);
            }
            w.pads.extend(w.keys.iter().cloned());
            w.more = w.more.take().filter(|_| !d.modes.is_empty());
        }
        "number" | "input_number" => {
            if let (Some(low), Some(high)) = (d.min, d.max) {
                w.more_words = format!("{} to {}", number(low), amount(d, high));
            }
            if level.is_none() {
                w.step = d.target.map(|t| (amount(d, t), true)).filter(|_| large);
            }
            let short = |v: f64| if t.size == Size::Large && large && t.style != Style::Display { amount(d, v) } else { number(v) };
            let mut at: Vec<f64> = [25, 50, 100].into_iter().filter_map(|l| from_level(d, l).filter(|_| level.is_some())).collect();
            at.dedup();
            w.keys = at.iter().map(|v| key(&number(*v), "", d.target == Some(*v), Some(act(Action::Target(*v))))).collect();
            w.pads = vec![key("Less", "minus", false, nudge(false)), key("More", "plus", false, nudge(true))];
            w.pads.extend(at.iter().skip(at.len().saturating_sub(2)).map(|v| key(&short(*v), "", d.target == Some(*v), Some(act(Action::Target(*v))))));
        }
        "volume" => {
            w.pads = vec![
                key("Quieter", "minus", false, nudge(false)),
                key("Louder", "plus", false, nudge(true)),
                key("Mute", "volume-off", muted, Some(act(Action::Mute(!muted)))),
                key("50%", "", false, Some(act(to(50)))),
            ];
        }
        "vacuum" => {
            let busy = state == "cleaning";
            let go = if busy { run(can(d, "pause"), "pause").or(run(can(d, "stop"), "stop")) } else { run(can(d, "start"), "start") };
            let all = [
                (if busy { "Pause" } else { "Start" }, if busy { "pause" } else { "play" }, go),
                ("Dock", "home-import-outline", run(can(d, "dock") && state != "docked", "dock")),
            ];
            w.pads = all.iter().map(|(name, icon, act)| key(name, icon, false, act.clone())).collect();
            w.keys = all.iter().map(|(name, _, act)| key(name, "", false, act.clone())).collect();
        }
        "media_player" => {
            let live = !matches!(state, "off" | "standby" | "");
            let (icon, main) = match matches!(state, "playing" | "buffering") {
                true if can(d, "pause") => ("pause", run(live, "pause")),
                true => ("stop", run(can(d, "stop"), "stop")),
                false => ("play", run(live && can(d, "play"), "play")),
            };
            let name = if icon == "pause" {
                "Pause"
            } else if icon == "stop" {
                "Stop"
            } else {
                "Play"
            };
            w.play = vec![
                key("Back", "skip-previous", false, run(live && can(d, "previous"), "previous")),
                key(name, icon, true, main),
                key("Next", "skip-next", false, run(live && can(d, "next"), "next")),
            ];
            w.pads = w.play.clone();
            if w.more.is_some() {
                w.pads.push(key("Volume", "volume-high", false, Some(lists())));
            }
            w.slide = w.slide.filter(|_| live);
            // the song comes first, then who plays it, and where
            w.place = if t.show_name { now.together(id, &t.name) } else { String::new() };
            (w.name, w.state, w.place) = match song(d) {
                (Some(first), by) => {
                    let below = by.unwrap_or_else(|| std::mem::take(&mut w.place));
                    (Some((first.clone(), first)), below, w.place)
                }
                _ => (w.name.filter(|_| t.show_name), brief(d), String::new()),
            };
            if !t.picked && matches!(t.size, Size::Small | Size::Wide) && w.play[1].act.is_some() {
                w.icon = icon.into();
            }
            w.song = now.songs.iter().find(|s| s.0 == id).map(|(_, (at, length))| (at * 100 / (*length).max(1)) as u8);
        }
        "select" | "input_select" => {
            let now = if d.mode.is_some() { chosen(d) } else { brief(d) };
            w.options = d.modes.iter().map(|m| key(&m.name, "", d.mode.as_ref() == Some(&m.id), Some(act(Action::Mode(m.id.clone()))))).collect();
            (value, w.state, w.more_words) = (now.clone(), now.clone(), now);
        }
        "sensor" => {
            if let Some(Graph::Day { day, now, .. }) = t.graph.as_deref() {
                if let Some((low, high)) = day.range(*now).filter(|r| r.0 < r.1) {
                    let unit = d.unit.as_deref();
                    let to = if t.style == Style::Number { "–" } else { " to " };
                    w.more_words = format!("{}{to}{}", with_unit(&number(low), unit.filter(|u| u.starts_with('°'))), with_unit(&number(high), unit));
                }
            }
        }
        "weather" => {
            w.more_words = word(d);
            if t.size == Size::Wide {
                // (what is outside says enough)
                w.name = Some((word(d), word(d))).filter(|_| w.state != word(d));
            }
        }
        cards::MACRO if on => w.song = Some(d.level.unwrap_or(0)),
        _ => {}
    }
    w.value = split(&value);
    if let Some(tail) = &t.tail {
        // the monitor it is about
        w.state = format!("{tail}, {}", w.state);
        if t.style == Style::Number {
            w.name = w.name.map(|(long, short)| (format!("{long}, {tail}"), short));
        }
    }
    w
}

fn word_of(on: bool) -> String {
    if on { "On" } else { "Off" }.into()
}

// -------------------------------------------------------------------- colors

struct Skin {
    style: Style,
    dark: bool,
    /// Of the tile, and the light on it from below.
    back: Option<u32>,
    shine: Option<f32>,
    /// Its edge.
    edge: Option<(u32, f32)>,
    round: f32,
    ink: u32,
    /// On a button, where that is another one than on the tile.
    key_ink: u32,
    dim: u32,
    /// The color of the device, as far as words in it can be read.
    color: u32,
    /// And the deeper one.
    deep: u32,
    /// What the icon is on, and the icon.
    disc: Option<u32>,
    icon: u32,
    key: u32,
    /// How round a button is.
    key_round: f32,
    /// The button that is chosen, and the words on it.
    chosen: (u32, u32),
    track: u32,
    fill: (u32, u32),
    /// Between the fields of a tile.
    line: u32,
    /// Where the icon is a button: the colors of one that is on.
    lit: (u32, u32),
    /// The part of a ticket with the icon, or the line at the top of a tile.
    stub: u32,
}

fn skin(p: &Palette, w: &What, style: Style) -> Skin {
    let (a, b) = match (&w.t.device, &w.t.card) {
        (_, Some(_)) if w.t.icon == "volume-high" => (0xc79bff, 0x8052dc),
        (Some(d), None) if w.usable => hues(p, w.id, d),
        (None, None) | (Some(_), None) => (p.text_faint, p.text_faint),
        _ => (p.accent, mix(p.accent, 0x000000, 0.2)),
    };
    let (a, b) = (tone(a), tone(b));
    let (dark, on) = (p.dark, w.on && w.usable);
    let pick = |night: u32, day: u32| if dark { night } else { day };
    let ink = if w.usable || w.t.card.is_some() { p.text } else { p.text_faint };
    let color = if w.usable || w.t.card.is_some() { pick(a, mix(b, 0, 0.3)) } else { p.text_faint };
    let key = mix(p.card, p.text, if dark { 0.10 } else { 0.085 });
    let dim = |back: u32| mix(ink, back & WHITE, 0.16);
    let strong = pick(mix(b, 0, 0.42), mix(b, 0, 0.36));
    let pale = pick(strong, mix(WHITE, a, 0.62));
    // (the color of a card is a light one)
    let strong_key = if w.t.card.is_some() { mix(b, 0, 0.3) } else { b };
    let base = Skin {
        style,
        dark,
        back: Some(p.card),
        shine: None,
        edge: None,
        round: 18.0,
        ink,
        key_ink: ink,
        dim: dim(p.card),
        color,
        deep: b,
        disc: None,
        icon: color,
        key,
        key_round: 10.0,
        chosen: (color, pick(INK, WHITE)),
        track: key,
        fill: (color, color),
        line: pick(mix(p.card, 0, 0.55), mix(p.card, p.text, 0.18)),
        lit: (mix(b, 0, 0.12), WHITE),
        stub: p.card,
    };
    let full = is_slider(w, style);
    match style {
        Style::Classic => {
            let l = look(p, (a, b), on, w.usable);
            Skin {
                back: Some(l.back),
                ink: l.text,
                key_ink: l.text,
                dim: l.dim,
                color: l.fill,
                disc: Some(l.disc),
                icon: l.icon,
                key: l.key,
                chosen: l.chosen,
                track: l.track,
                fill: (l.fill, l.fill),
                ..base
            }
        }
        Style::Fill => {
            let rest = mix(p.card, b, pick(14, 6) as f32 / 100.0);
            let filled = on && !full || w.media() && w.usable;
            let back = if filled { pale } else { rest };
            let mut s =
                Skin { back: Some(back), dim: dim(back), fill: (pale, pale), disc: Some(clear(b, 0.26)), track: if full { clear(back, 0.0) } else { clear(p.text, 0.1) }, ..base };
            if on || w.media() && w.usable {
                (s.disc, s.icon) = (Some(mix(b, a, 0.2)), WHITE);
            }
            if filled || full && w.usable {
                s.key = pick(clear(0, 0.22), clear(WHITE, 0.5));
                s.chosen = pick(0, 1).eq(&0).then_some((0xf4f7f7, INK)).unwrap_or((0x1b2326, WHITE));
                if filled {
                    s.track = pick(clear(0, 0.26), clear(WHITE, 0.55));
                    let c = pick(mix(back, WHITE, 0.75), strong);
                    (s.fill, s.color) = ((c, c), ink);
                }
            }
            s
        }
        Style::Number => Skin { round: 16.0, key_round: 8.0, ..base },
        Style::Rail => Skin { disc: Some(if on { b } else { key }), icon: if on { WHITE } else { color }, fill: (b, a), ..base },
        Style::Split => {
            let c = pick(mix(b, 0, 0.2), mix(WHITE, a, 0.6));
            Skin {
                round: 14.0,
                key: p.card,
                chosen: (b, WHITE),
                track: p.card,
                fill: (c, c),
                disc: Some(if on { b } else { p.card }),
                icon: if on { WHITE } else { color },
                ..base
            }
        }
        Style::Ambient => {
            let back = pick(mix(p.bg, p.card, 0.5), mix(p.bg, WHITE, 0.6));
            let level = w.slide.as_ref().map_or(60, |s| s.level) as f32;
            Skin {
                back: Some(back),
                shine: (on || w.t.card.is_some()).then_some(if w.t.card.is_some() { 0.4 } else { 0.12 + 0.6 * level / 100.0 }),
                round: 24.0,
                dim: dim(back),
                icon: if on || w.t.card.is_some() { color } else { mix(back, ink, 0.55) },
                key: pick(clear(WHITE, 0.1), clear(WHITE, 0.72)),
                key_round: 18.0,
                track: pick(mix(back, WHITE, 0.2), mix(back, 0, 0.13)),
                ..base
            }
        }
        Style::Ruler => {
            let line = mix(p.bg, p.text, pick(28, 42) as f32 / 100.0);
            Skin {
                back: None,
                edge: Some(if on { (color, 1.5) } else { (line, 1.0) }),
                round: 12.0,
                dim: dim(p.bg),
                icon: if on || w.t.card.is_some() { color } else { dim(p.bg) },
                key: clear(p.text, 0.0),
                chosen: (clear(p.text, 0.0), color),
                track: line,
                line,
                ..base
            }
        }
        Style::Keys => {
            let key = mix(p.card, p.text, if dark { 0.12 } else { 0.10 });
            Skin { round: 20.0, key, key_round: 13.0, chosen: (b, WHITE), track: key, disc: Some(if on { b } else { key }), icon: if on { WHITE } else { color }, ..base }
        }
        Style::Cells => Skin { round: 14.0, key_round: 8.0, disc: Some(if on { b } else { key }), icon: if on { WHITE } else { color }, ..base },
        Style::Display => {
            // (the screen is dark whatever the theme is)
            let a = match (w.usable, &w.t.card) {
                // (the color of the theme is dark in the light one)
                (_, Some(_)) => mix(a, WHITE, pick(0, 45) as f32 / 100.0),
                (true, _) => a,
                _ => 0x8a9793,
            };
            let ink = if on || w.t.card.is_some() { a } else { mix(a, 0xa7b4b0, 0.38) };
            Skin {
                back: Some(mix(p.card, p.text, pick(7, 6) as f32 / 100.0)),
                round: 16.0,
                ink,
                dim: mix(ink, SCREEN, 0.1),
                color: ink,
                icon: ink,
                key: pick(mix(p.card, p.text, 0.17), mix(p.card, WHITE, 0.7)),
                key_round: 9.0,
                chosen: (strong_key, WHITE),
                track: mix(SCREEN, a, 0.22),
                fill: (a, a),
                ..base
            }
        }
        Style::Line => {
            let line = mix(p.bg, p.text, pick(22, 20) as f32 / 100.0);
            Skin {
                back: None,
                round: 0.0,
                dim: dim(p.bg),
                icon: if on || w.t.card.is_some() { color } else { dim(p.bg) },
                key: clear(p.text, 0.0),
                key_round: 8.0,
                track: line,
                line,
                ..base
            }
        }
        Style::SideKeys => {
            let rest = mix(p.card, b, pick(14, 7) as f32 / 100.0);
            let filled = w.usable && !full && on;
            let back = if filled { pale } else { rest };
            let key = pick(mix(p.card, 0, 0.2), mix(p.card, WHITE, 0.75));
            Skin {
                back: Some(back),
                round: 15.0,
                dim: dim(back),
                icon: if on || filled { ink } else { color },
                key,
                chosen: (strong_key, WHITE),
                track: if w.t.card.is_some() {
                    mix(key, p.text, 0.05)
                } else if full {
                    clear(back, 0.0)
                } else {
                    clear(ink, 0.2)
                },
                fill: if w.media() && !full {
                    (ink, ink)
                } else if w.t.card.is_some() && !dark {
                    (mix(WHITE, a, 0.42), mix(WHITE, a, 0.42))
                } else {
                    (pale, pale)
                },
                ..base
            }
        }
        Style::Rider | Style::Switch => {
            let track = mix(p.card, p.text, if dark { 0.13 } else { 0.14 });
            let (back, icon) = if on || w.t.card.is_some() { base.lit } else { (key, color) };
            let rider = style == Style::Rider;
            let full = pick(mix(b, 0, 0.42), mix(WHITE, a, 0.48));
            Skin {
                round: if rider { 22.0 } else { 14.0 },
                key_round: if rider { 18.0 } else { 8.0 },
                disc: Some(back),
                icon,
                track,
                fill: if rider { (full, full) } else { base.fill },
                ..base
            }
        }
        Style::Fader => {
            let back = pick(p.card, mix(p.card, 0xe4e9eb, 0.8));
            let bright = match (w.t.card.is_some(), w.usable) {
                // (the color of the app is a dark one by day)
                (true, _) if !dark => mix(a, WHITE, 0.5),
                (false, false) => key,
                _ => mix(a, WHITE, pick(10, 14) as f32 / 100.0),
            };
            let lit = (bright, 0x14191b);
            let key = pick(mix(back, WHITE, 0.17), 0xf1f4f5);
            Skin {
                back: Some(back),
                round: 8.0,
                dim: dim(back),
                key,
                key_ink: if w.usable || w.t.card.is_some() { pick(0xd5dde1, 0x333e44) } else { ink },
                key_round: 6.0,
                disc: Some(key),
                icon: ink,
                chosen: lit,
                lit,
                track: pick(0x0b0f11, 0x59666d),
                fill: (bright, bright),
                ..base
            }
        }
        Style::Metro => {
            let back = pick(mix(p.bg, 0, 0.2), WHITE);
            let part = |k: u32| mix(back, p.text, k as f32 / 100.0);
            Skin {
                back: Some(back),
                round: 4.0,
                key_round: 3.0,
                dim: dim(back),
                icon: ink,
                key: part(pick(17, 9)),
                track: part(pick(24, 24)),
                stub: match w.usable || w.t.card.is_some() {
                    true if on || w.t.card.is_some() => color,
                    true => pick(part(92), part(100)),
                    false => part(35),
                },
                ..base
            }
        }
        Style::Dots => Skin { round: 10.0, key_round: 7.0, track: pick(mix(p.card, p.text, 0.32), mix(p.card, p.text, 0.36)), ..base },
        Style::Ticket => {
            let lit = on || w.t.card.is_some();
            Skin {
                round: 10.0,
                key_round: 6.0,
                icon: if lit { WHITE } else { color },
                track: pick(mix(p.card, p.text, 0.26), mix(p.card, p.text, 0.27)),
                stub: if lit { base.lit.0 } else { mix(p.card, b, pick(26, 14) as f32 / 100.0) },
                line: clear(0, pick(50, 28) as f32 / 100.0),
                ..base
            }
        }
    }
}

/// The screen of a tile that has one.
pub const SCREEN: u32 = 0x0b1412;

/// Whether the tile itself is the slider, or a line along its edge.
fn is_slider(w: &What, style: Style) -> bool {
    use Size::*;
    let (size, media) = (w.t.size, w.media());
    let there = match style {
        Style::Fill => !media && matches!(size, Wide | Tall | Row | Large),
        Style::SideKeys => matches!(size, Tall) || !media && matches!(size, Wide | Row | Large),
        Style::Line => matches!(size, Wide | Tall | Row) || !media && matches!(size, Large),
        _ => false,
    };
    there && w.slide.is_some()
}

impl Skin {
    /// The parts of a card are fields with a line between them.
    fn fields(&self) -> bool {
        matches!(self.style, Style::Split | Style::SideKeys)
    }

    /// How round what an icon is on is, if it is this large.
    fn disc_round(&self, side: f32) -> f32 {
        if self.style == Style::Metro {
            self.key_round
        } else if matches!(self.style, Style::Cells | Style::Fader | Style::Dots | Style::Ticket) {
            side * 0.28
        } else {
            side / 2.0
        }
    }
}

// -------------------------------------------------------------------- places

/// What a tile is worked with.
#[derive(Clone, Copy, PartialEq)]
enum Main {
    None,
    Slide,
    Step,
    Play,
    Options,
    Curve,
    Days,
    Pads,
    /// Minus and plus beside the words.
    Mini,
    /// Only shows the level.
    Meter,
}

/// And what else there is below it.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    None,
    Keys,
    Dots,
    Volume,
    Mode,
}

fn main_of(w: &What, style: Style) -> Main {
    use Size::*;
    let pads = style == Style::Keys && !w.pads.is_empty();
    if matches!(style, Style::Display | Style::SideKeys) && w.usable {
        // (the rest is on the keys beside it)
        let crowded = matches!(w.t.size, Row) && (w.media() || w.strip(style).len() > 3);
        return match (w.t.size, w.kind) {
            (Large | Banner, "sensor") => Main::Curve,
            (Large | Banner, "weather") => Main::Days,
            (Small, _) => Main::None,
            (Large | Banner | High, "media_player") => Main::None,
            _ if style == Style::Display && w.slide.is_some() && !crowded => Main::Slide,
            _ => Main::None,
        };
    }
    let slide = if w.slide.is_none() || is_slider(w, style) || style == Style::Fill && !w.media() { Main::None } else { Main::Slide };
    match w.t.size {
        _ if !w.usable => Main::None,
        Small if style == Style::Rider => slide,
        Small if style == Style::Dots && w.slide.is_some() => Main::Meter,
        Small => Main::None,
        Large | Banner | High => match w.kind {
            "sensor" => Main::Curve,
            "weather" => Main::Days,
            _ if !w.options.is_empty() => Main::Options,
            _ if pads => Main::Pads,
            "media_player" => Main::Play,
            _ if w.step.is_some() => Main::Step,
            _ => slide,
        },
        Row => match w.kind {
            "climate" => Main::Step,
            _ if !w.options.is_empty() => Main::Options,
            _ if pads => Main::Pads,
            "media_player" => Main::Play,
            _ => slide,
        },
        Wide => match w.kind {
            "climate" => Main::Step,
            "media_player" => Main::None,
            _ if style == Style::Keys && w.slide.is_some() => Main::Mini,
            _ => slide,
        },
        Tall if style == Style::Keys => Main::None,
        Tall => slide,
    }
}

fn side_of(w: &What, main: Main) -> Side {
    match w.t.size {
        _ if !w.usable || main == Main::Pads => Side::None,
        size if matches!(w.t.style, Style::Display | Style::SideKeys) => {
            if size == Size::Banner && w.media() && w.slide.is_some() {
                Side::Volume
            } else {
                Side::None
            }
        }
        Size::Large | Size::Banner => match w.kind {
            "media_player" if w.slide.is_some() => Side::Volume,
            "media_player" => Side::None,
            _ if !w.dots.is_empty() => Side::Dots,
            // (the slider has the same few places)
            "fan" if main == Main::Slide && w.t.style == Style::Rail => Side::None,
            "fan" if w.t.style == Style::Cells && w.slide.as_ref().is_some_and(|s| s.steps > 0) => Side::None,
            _ if !w.keys.is_empty() => Side::Keys,
            _ => Side::None,
        },
        Size::Row if w.kind == "climate" && w.mode.is_some() => Side::Mode,
        _ => Side::None,
    }
}

/// Space around what is on a tile: above, right, below, left. Then between rows, and between columns.
type Space = ((f32, f32, f32, f32), (f32, f32));

/// The places of the parts: `ic` the icon, `ar` the cover, `tx` the words, `vl` the value, `pr` what it is worked
/// with, `se` what else there is, `ac` the button for the rest, `pg` how far a song is, `up` and `dn` plus and minus.
fn plan(style: Style, w: &What, main: Main, side: Side) -> (&'static str, Space) {
    use Size::*;
    use Style::*;
    let same = |v: f32| (v, v, v, v);
    let (step, level) = (w.step.is_some(), main == Main::Slide);
    let known = w.is(&["sensor", "weather"]);
    match (style, w.t.size) {
        // ---- a screen with keys around it
        (Display, Small) => ("ic: auto / tx: auto", ((1.0, 3.0, 1.0, 3.0), (0.0, 0.0))),
        (Display, Wide) if level => ("tx: 1fr / pr: auto", ((4.0, 9.0, 9.0, 9.0), (1.0, 0.0))),
        (Display, Wide) if !w.strip(style).is_empty() => ("tx: 1fr", ((4.0, 7.0, 4.0, 9.0), (0.0, 0.0))),
        (Display, Wide) => ("ic tx: 1fr | 34 1fr", ((4.0, 6.0, 4.0, if w.t.show_icon { 3.0 } else { 9.0 }), (0.0, 3.0))),
        (Display, Tall) if level => ("tx: auto / pr: 1fr", ((6.0, 9.0, 9.0, 9.0), (5.0, 0.0))),
        (Display, Tall) => ("ic: auto / tx: auto", ((4.0, 3.0, 4.0, 3.0), (2.0, 0.0))),
        (Display, Row) if w.media() => ("ar tx: 1fr | 56 1fr", ((4.0, 8.0, 4.0, if w.t.show_icon { 4.0 } else { 12.0 }), (0.0, 10.0))),
        (Display, Row) => ("tx pr: 1fr | 1fr 74", ((4.0, 11.0, 4.0, 12.0), (0.0, 8.0))),
        (Display, Large) if w.media() => ("ar tx: 1fr / pg pg: 4 | 48 1fr", ((8.0, 9.0, 10.0, 9.0), (6.0, 9.0))),
        (Display, Large) if w.list() || !w.usable => ("tx ic: 1fr | 1fr 28", ((4.0, 7.0, 4.0, 10.0), (0.0, 4.0))),
        (Display, Banner) if w.media() => ("ar tx: 1fr / ar pg: 4 / ar se: 24 | 82 1fr", ((8.0, 12.0, 6.0, 9.0), (5.0, 11.0))),
        (Display, Large) if known => ("vl ic: auto / tx tx: auto / pr pr: 1fr | 1fr 28", ((5.0, 9.0, 9.0, 11.0), (1.0, 4.0))),
        (Display, _) if known => ("tx vl: auto / pr pr: 1fr | 1fr auto", ((10.0, 11.0, 10.0, 11.0), (4.0, 6.0))),
        (Display, _) => ("tx ic: auto / vl vl: 1fr / pr pr: auto | 1fr 28", ((5.0, 8.0, 11.0, 11.0), (2.0, 4.0))),

        // ---- a slider with keys beside it
        (SideKeys, Small) => ("ic: auto / tx: auto", ((4.0, 3.0, 4.0, 3.0), (2.0, 0.0))),
        (SideKeys, Wide) => ("ic tx: 1fr | 36 1fr", ((4.0, 5.0, 4.0, if w.t.show_icon { 3.0 } else { 10.0 }), (0.0, 2.0))),
        (SideKeys, Tall) if w.media() && w.usable => (".: 1fr / tx: auto", ((8.0, 3.0, 6.0, 3.0), (3.0, 0.0))),
        (SideKeys, Tall) if !w.usable => ("ic: auto / tx: auto", ((4.0, 3.0, 4.0, 3.0), (2.0, 0.0))),
        (SideKeys, Tall) => (".: 1fr / ic: auto / tx: auto", ((8.0, 4.0, 9.0, 4.0), (3.0, 0.0))),
        (SideKeys, Row) if w.media() => ("ar tx: 1fr | 76 1fr", ((0.0, 8.0, 0.0, if w.t.show_icon { 0.0 } else { 13.0 }), (0.0, 12.0))),
        (SideKeys, Row) if w.list() => ("tx: 1fr", ((4.0, 6.0, 4.0, 13.0), (0.0, 0.0))),
        (SideKeys, Row) => ("ic tx vl: 1fr | 40 1fr auto", ((4.0, 11.0, 4.0, if w.t.show_icon { 4.0 } else { 13.0 }), (0.0, 3.0))),
        (SideKeys, Large) if w.media() && w.usable => (".: 1fr / tx: auto", ((8.0, 9.0, 9.0, 11.0), (0.0, 0.0))),
        (SideKeys, Large) if w.list() => ("ic: auto / .: 1fr / tx: auto", ((7.0, 6.0, 10.0, 9.0), (4.0, 0.0))),
        (SideKeys, Banner) if w.media() => ("ar tx: 1fr / ar pg: 4 / ar se: 44 | 162 1fr", ((0.0, 12.0, 0.0, if w.t.show_icon { 0.0 } else { 14.0 }), (0.0, 12.0))),
        (SideKeys, Large) if known => ("ic vl: auto / tx tx: auto / pr pr: 1fr | auto 1fr", ((7.0, 12.0, 11.0, 12.0), (3.0, 9.0))),
        (SideKeys, _) if known => ("tx vl: auto / pr pr: 1fr | 1fr auto", (same(12.0), (4.0, 6.0))),
        (SideKeys, _) => ("ic: auto / tx: auto / .: 1fr / vl: auto", ((7.0, 7.0, 8.0, 10.0), (3.0, 0.0))),

        // ---- a line along the edge
        (Line, Small) => ("ic: auto / tx: auto / .: 1fr", ((10.0, 0.0, 0.0, 0.0), (1.0, 0.0))),
        (Line, Wide) if main == Main::Step => ("ic pr: 1fr | auto 1fr", ((9.0, 0.0, 0.0, 0.0), (0.0, 8.0))),
        (Line, Wide) => ("ic tx ac: 1fr | auto 1fr auto", ((9.0, 0.0, 0.0, 0.0), (0.0, 9.0))),
        (Line, Tall) => (".: 1fr / tx: auto", ((0.0, 14.0, 0.0, 0.0), (0.0, 0.0))),
        (Line, Row) if w.media() => ("ar tx pr: 1fr | 54 1fr auto", ((11.0, 0.0, 1.0, 0.0), (0.0, 11.0))),
        (Line, Row) if main == Main::Options => ("tx pr: 1fr | 1fr auto", ((10.0, 0.0, 0.0, 0.0), (0.0, 8.0))),
        (Line, Row) => ("ic tx vl pr se ac: 1fr | auto 1fr auto auto auto auto", ((10.0, 0.0, 0.0, 0.0), (0.0, 10.0))),
        (Line, Large) if w.media() => ("ar tx ac: 50 / pr pr pr: 1fr / se se se: auto | 50 1fr auto", ((13.0, 0.0, 1.0, 0.0), (4.0, 9.0))),
        (Line, _) if known => ("tx vl: auto / pr pr: 1fr | 1fr auto", ((13.0, 0.0, 1.0, 0.0), (4.0, 6.0))),
        (Line, Large) if w.list() => ("tx ac ic: auto / pr pr pr: 1fr | 1fr auto auto", ((12.0, 0.0, 1.0, 0.0), (6.0, 4.0))),
        (Line, Large) if step => ("tx ac ic: auto / pr pr pr: 1fr / se se se: auto | 1fr auto auto", ((12.0, 0.0, 2.0, 0.0), (4.0, 4.0))),
        (Line, Large) => ("tx ac ic: auto / vl vl vl: 1fr / se se se: auto | 1fr auto auto", ((12.0, 0.0, 2.0, 0.0), (4.0, 4.0))),
        (Line, _) => ("ar tx ac: auto / ar pg pg: auto / ar pr pr: 1fr / ar se se: auto | 138 1fr auto", ((15.0, 0.0, 2.0, 0.0), (5.0, 14.0))),

        // ---- the icon rides on the slider
        (Rider, Small) if level => ("pr: auto / tx: auto", ((4.0, 5.0, 4.0, 5.0), (4.0, 0.0))),
        (Rider, Wide) if level => ("tx ac: 1fr / pr pr: 36 | 1fr auto", ((6.0, 10.0, 9.0, 10.0), (3.0, 4.0))),
        (Rider, Tall) if level => ("pr: 1fr / tx: auto", ((9.0, 3.0, 7.0, 3.0), (4.0, 0.0))),
        (Rider, Large) if level => ("tx vl ac: 38 / pr pr pr: 1fr / se se se: auto | 1fr auto auto", (same(11.0), (6.0, 5.0))),
        (Rider, Row) if level => ("tx pr vl ac: 1fr | auto 1fr auto auto", ((9.0, 13.0, 9.0, 14.0), (0.0, 11.0))),
        // ---- a switch beside the slider
        (Switch, Wide) if level => ("ic tx ac: 1fr / ic pr pr: 26 | auto 1fr auto", ((8.0, 11.0, 8.0, 11.0), (0.0, 10.0))),
        (Switch, Large) if level => ("ic tx ac: 54 / pr pr pr: 1fr / se se se: auto | auto 1fr auto", (same(11.0), (6.0, 9.0))),
        // ---- a mixing desk
        (Fader, Wide) if level => ("ic tx ac: 1fr / pr pr pr: 29 | auto 1fr auto", ((6.0, 10.0, 4.0, 10.0), (3.0, 9.0))),
        (Fader, Large) if level => ("pr ic ac: 34 / pr vl vl: 1fr / pr tx tx: auto / se se se: auto | 46 1fr auto", ((11.0, 11.0, 11.0, 11.0), (5.0, 10.0))),
        // ---- dots
        (Dots, Small) if main == Main::Meter => ("ic: auto / pr: 9 / tx: auto", ((3.0, 3.0, 3.0, 3.0), (3.0, 0.0))),
        (Dots, Wide) if level => ("ic tx ac: 1fr / pr pr pr: 27 | auto 1fr auto", ((7.0, 9.0, 8.0, 9.0), (3.0, 9.0))),
        (Dots, Large) if level => ("ic tx ac: 36 / pr pr pr: 1fr / se se se: auto | auto 1fr auto", (same(11.0), (7.0, 8.0))),
        // ---- a ticket: the icon is on the part that is torn off
        (Ticket, Large | Banner | High) if !w.usable => ("ic tx: 1fr | 58 1fr", ((9.0, 12.0, 9.0, if w.t.show_icon { 0.0 } else { 14.0 }), (0.0, 12.0))),
        (Ticket, Small) if !w.t.show_icon => ("tx: 1fr", ((4.0, 3.0, 4.0, 3.0), (0.0, 0.0))),
        (Ticket, Small) if w.name.is_none() && w.state.is_empty() => ("ic: 1fr", (same(0.0), (0.0, 0.0))),
        (Ticket, Small) => ("ic: auto / tx: 1fr", ((0.0, 3.0, 1.0, 3.0), (0.0, 0.0))),
        (Ticket, Wide) => {
            let pad = ((7.0, 10.0, 8.0, if w.t.show_icon { 0.0 } else { 12.0 }), (3.0, 10.0));
            match main {
                Main::Step => ("ic pr: 1fr | 50 1fr", ((7.0, 9.0, 7.0, pad.0 .3), (0.0, 8.0))),
                Main::Slide => ("ic tx ac: 1fr / ic pr pr: 25 | 50 1fr auto", pad),
                _ => ("ic tx ac: 1fr | 50 1fr auto", pad),
            }
        }
        (Ticket, Tall) if level => ("ic: 44 / pr: 1fr / tx: auto", ((if w.t.show_icon { 0.0 } else { 9.0 }, 4.0, 7.0, 4.0), (6.0, 0.0))),
        (Ticket, Tall) => ("ic: 44 / tx: 1fr", ((0.0, 4.0, 7.0, 4.0), (4.0, 0.0))),
        (Ticket, Row) if main == Main::Options => ("tx pr: 1fr | 76 1fr", ((9.0, 12.0, 9.0, 9.0), (0.0, 18.0))),
        (Ticket, Row) if w.media() => ("ar tx pr: 1fr | 78 1fr auto", ((0.0, 12.0, 0.0, if w.t.show_icon { 0.0 } else { 14.0 }), (0.0, 11.0))),
        (Ticket, Row) if level => ("ic tx pr vl ac: 1fr | 58 auto 1fr auto auto", ((9.0, 13.0, 9.0, if w.t.show_icon { 0.0 } else { 14.0 }), (0.0, 12.0))),
        (Ticket, Row) => ("ic tx pr se ac: 1fr | 58 1fr auto auto auto", ((9.0, 12.0, 9.0, if w.t.show_icon { 0.0 } else { 14.0 }), (0.0, 9.0))),
        (Ticket, Large) if w.media() => ("ar tx ac: 62 / pr pr pr: 1fr / se se se: auto | 48 1fr auto", ((0.0, 9.0, 9.0, 10.0), (2.0, 6.0))),
        (Ticket, Banner | High) if w.media() => {
            ("ar tx ac: auto / ar pg pg: auto / ar pr pr: 1fr / ar se se: auto | 160 1fr auto", ((12.0, 14.0, 12.0, if w.t.show_icon { 0.0 } else { 14.0 }), (4.0, 14.0)))
        }
        (Ticket, Banner | High) if known => ("ic tx vl: 48 / pr pr pr: 1fr | auto 1fr auto", ((0.0, 14.0, 9.0, 9.0), (6.0, 7.0))),
        (Ticket, _) if known => ("ic tx tx: 48 / vl vl vl: auto / pr pr pr: 1fr | auto 1fr auto", ((0.0, 11.0, 10.0, 9.0), (4.0, 7.0))),
        (Ticket, _) if level => ("ic tx ac: 48 / vl vl vl: auto / pr pr pr: 1fr / se se se: auto | auto 1fr auto", ((0.0, 11.0, 10.0, 9.0), (5.0, 7.0))),
        (Ticket, _) if step || w.list() => ("ic tx ac: 48 / pr pr pr: 1fr / se se se: auto | auto 1fr auto", ((0.0, 11.0, 10.0, 9.0), (7.0, 7.0))),
        (Ticket, _) => ("ic tx ac: 48 / vl vl vl: 1fr / se se se: auto | auto 1fr auto", ((0.0, 11.0, 10.0, 9.0), (7.0, 7.0))),
        // ---- a map of the metro: all of this is below the line at the top
        (Metro, Small) => ("ic: auto / tx: auto", ((1.0, 3.0, 3.0, 3.0), (1.0, 0.0))),
        (Metro, Wide) if level => ("ic tx ac: 1fr / pr pr pr: 24 | auto 1fr auto", ((4.0, 10.0, 4.0, 10.0), (1.0, 9.0))),
        (Metro, Wide) if main != Main::Step => ("ic tx ac: 1fr | auto 1fr auto", ((4.0, 10.0, 4.0, 10.0), (0.0, 9.0))),
        (Metro, Large) if level => ("ic tx vl ac: 38 / pr pr pr pr: 1fr / se se se se: auto | auto 1fr auto auto", ((7.0, 11.0, 11.0, 11.0), (4.0, 8.0))),
        (Metro, Large) if known => ("ic vl: auto / tx tx: auto / pr pr: 1fr | auto 1fr", ((6.0, 11.0, 9.0, 11.0), (3.0, 9.0))),
        (Metro, Banner | High) if w.media() => ("ar tx ac: auto / ar pg pg: auto / ar pr pr: 1fr / ar se se: auto | 134 1fr auto", ((9.0, 12.0, 9.0, 10.0), (4.0, 14.0))),
        (Switch | Fader | Dots | Metro, Row) if level => ("ic tx pr vl ac: 1fr | auto auto 1fr auto auto", ((9.0, 13.0, 9.0, 13.0), (0.0, 10.0))),

        // ---- small
        (Number, Small) if w.media() => ("tx: 1fr", ((6.0, 6.0, 6.0, 8.0), (2.0, 0.0))),
        (Number, Small) => ("tx: auto / vl: 1fr", ((9.0, 5.0, 8.0, 8.0), (2.0, 0.0))),
        (Split, Small) if !w.t.show_icon => ("tx: 1fr", (same(0.0), (1.0, 1.0))),
        (Split, Small) => ("ic: 1fr / tx: auto", (same(0.0), (1.0, 1.0))),
        (_, Small) => ("ic: auto / tx: auto", ((4.0, 3.0, 4.0, 3.0), (2.0, 0.0))),

        // ---- wide
        (Split, Wide) if main == Main::Step => ("ic pr: 1fr | 50 1fr", (same(0.0), (1.0, 1.0))),
        (Split, Wide) if level => ("ic tx ac: 1fr / ic pr pr: 26 | 50 1fr auto", (same(0.0), (1.0, 1.0))),
        (Split, Wide) => ("ic tx ac: 1fr | 50 1fr auto", (same(0.0), (1.0, 1.0))),
        (Number, Wide) if main == Main::Step => ("tx: auto / pr: 1fr", ((8.0, 12.0, 8.0, 12.0), (2.0, 0.0))),
        (Number, Wide) if w.media() => ("tx ac: 1fr | 1fr auto", ((8.0, 8.0, 8.0, 12.0), (0.0, 6.0))),
        (Number, Wide) => ("tx ac: auto / vl ac: 1fr | 1fr auto", ((9.0, 10.0, 8.0, 12.0), (0.0, 6.0))),
        (_, Wide) if main == Main::Step => ("ic pr: 1fr | auto 1fr", (same(10.0), (0.0, 9.0))),
        (Rail, Wide) if level => ("ic tx ac: 1fr / pr pr pr: auto | auto 1fr auto", ((8.0, 11.0, 10.0, 11.0), (3.0, 8.0))),
        (Ambient, Wide) if level => ("tx: 1fr / pr: auto", ((6.0, 18.0, 7.0, 18.0), (0.0, 0.0))),
        (Ambient, Wide) => ("tx: 1fr", (same(8.0), (0.0, 0.0))),
        (Keys, Wide) if main == Main::Mini => ("tx pr: 1fr | 1fr auto", ((8.0, 8.0, 8.0, 12.0), (0.0, 6.0))),
        (Cells, Wide) if level => ("ic tx ac: 1fr / pr pr pr: auto | auto 1fr auto", ((7.0, 9.0, 9.0, 9.0), (4.0, 8.0))),
        (_, Wide) => ("ic tx ac: 1fr / pr pr pr: auto | auto 1fr auto", ((9.0, 9.0, 9.0, 10.0), (4.0, 8.0))),

        // ---- tall
        (Cells, Tall) if w.usable => ("pr: 1fr / tx: auto", ((7.0, 6.0, 7.0, 6.0), (4.0, 0.0))),
        (Split, Tall) if !w.usable && !w.t.show_icon => ("tx: 1fr", (same(0.0), (1.0, 1.0))),
        (Split, Tall) if !w.usable => ("ic: 1fr / tx: auto", (same(0.0), (1.0, 1.0))),
        (Rail | Ruler | Keys | Cells, Tall) if !w.usable => ("ic: auto / tx: auto", ((4.0, 3.0, 4.0, 3.0), (2.0, 0.0))),
        (Fill, Tall) if !w.media() => (".: 1fr / ic: auto / tx: auto", ((8.0, 4.0, 9.0, 4.0), (3.0, 0.0))),
        (Number, Tall) if !w.media() => ("tx: auto / vl: auto / pr: 1fr", ((9.0, 8.0, 9.0, 8.0), (2.0, 0.0))),
        (Number, Tall) => ("tx: auto / pr: 1fr", ((9.0, 8.0, 9.0, 8.0), (5.0, 0.0))),
        (Rail, Tall) => ("pr: 1fr / tx: auto", ((8.0, 3.0, 7.0, 3.0), (3.0, 0.0))),
        (Split, Tall) => ("pr: 1fr / tx: auto", (same(0.0), (1.0, 1.0))),
        (Ruler, Tall) => ("tx: auto / pr: 1fr", ((10.0, 4.0, 10.0, 4.0), (5.0, 0.0))),
        (Keys, Tall) => ("up: 46 / tx: 1fr / dn: 46", ((6.0, 6.0, 6.0, 6.0), (2.0, 0.0))),
        (_, Tall) => ("pr: 1fr / ic: auto / tx: auto", ((8.0, 4.0, 9.0, 4.0), (3.0, 0.0))),

        // ---- a row
        (Split, Row) if w.media() => ("ar tx pr: 1fr | 76 1fr 138", (same(0.0), (1.0, 1.0))),
        (Split, Row) if main == Main::Step => ("ic tx pr se: 1fr | 50 1fr 126 auto", (same(0.0), (1.0, 1.0))),
        (Split, Row) if main == Main::Options => ("tx pr: 1fr | 1fr auto", (same(0.0), (1.0, 1.0))),
        (Split, Row) if w.more.is_some() => ("ic tx pr ac: 1fr | 58 1fr 150 auto", (same(0.0), (1.0, 1.0))),
        (Split, Row) => ("ic tx pr: 1fr | 58 1fr 172", (same(0.0), (1.0, 1.0))),
        (Number, Row) if w.media() => ("ar tx pr: 1fr | 48 1fr auto", ((10.0, 12.0, 10.0, 14.0), (0.0, 12.0))),
        (Number, Row) if main == Main::Step => ("tx pr se: 1fr | 1fr auto auto", ((9.0, 12.0, 9.0, 14.0), (0.0, 10.0))),
        (Number, Row) if main == Main::Options => ("tx pr: auto / vl pr: 1fr | 1fr auto", ((12.0, 10.0, 10.0, 14.0), (0.0, 8.0))),
        (Number, Row) => ("tx pr ac: auto / vl pr ac: 1fr | 1fr auto auto", ((10.0, 14.0, 9.0, 14.0), (0.0, 12.0))),
        (_, Row) if w.media() => ("ar tx pr: 1fr | 48 1fr auto", ((10.0, 10.0, 10.0, 12.0), (0.0, 10.0))),
        (_, Row) if main == Main::Options => ("tx pr: 1fr | 1fr auto", ((10.0, 10.0, 10.0, 14.0), (0.0, 8.0))),
        (Fill, Row) if w.slide.is_some() => ("ic tx vl ac: 1fr | auto 1fr auto auto", ((10.0, 12.0, 10.0, 11.0), (0.0, 10.0))),
        (_, Row) => ("ic tx pr se ac: 1fr | auto 1fr auto auto auto", ((10.0, 12.0, 10.0, 12.0), (0.0, 9.0))),

        // ---- large
        (Cells, Large) if level => ("ic tx vl ac: auto / pr pr pr pr: 1fr / se se se se: auto | auto 1fr auto auto", (same(10.0), (8.0, 7.0))),
        (Split, Large) if w.media() && !w.usable => ("ar tx: 1fr | 58 1fr", (same(0.0), (1.0, 1.0))),
        (Split, Large) if w.media() => ("ar tx ac: 52 / pr pr pr: 1fr / se se se: 40 | 52 1fr auto", (same(0.0), (1.0, 1.0))),
        (Split, Large) if main == Main::None && side == Side::None => ("ic tx ac: 1fr | 58 1fr auto", (same(0.0), (1.0, 1.0))),
        (Split, Large) if main == Main::None => ("ic tx ac: 1fr / se se se: 1fr | 64 1fr auto", (same(0.0), (1.0, 1.0))),
        (Split, Large) => ("ic tx ac: 50 / pr pr pr: 1fr / se se se: 1fr | 50 1fr auto", (same(0.0), (1.0, 1.0))),
        (Number, Large) if w.media() => ("ar ar: 48 / tx ac: auto / pr pr: 1fr | 1fr auto", (same(12.0), (4.0, 6.0))),
        (Number, Large) if w.list() => ("tx: auto / pr: 1fr", (same(12.0), (6.0, 0.0))),
        (Number, Large) if step => ("tx ac: auto / pr pr: 1fr / se se: auto | 1fr auto", (same(12.0), (4.0, 6.0))),
        (Number, Large) => ("tx ac: auto / vl vl: 1fr / pr pr: auto / se se: auto | 1fr auto", (same(12.0), (8.0, 6.0))),
        (Ambient, Large) if w.list() => ("tx: auto / pr: 1fr", (same(11.0), (7.0, 0.0))),
        (_, Large) if w.list() => ("ic tx ac: auto / pr pr pr: 1fr | auto 1fr auto", (same(11.0), (7.0, 9.0))),
        (Rail, Large) if w.media() => ("ar ar: 50 / tx ac: auto / pr pr: 1fr | 1fr auto", (same(11.0), (4.0, 6.0))),
        (Rail, Large) if step => ("ic ac pr: auto / tx tx pr: 1fr / se se se: auto | auto 1fr 46", (same(11.0), (4.0, 8.0))),
        (Rail, Large) if level => ("ic ac pr: auto / tx tx pr: auto / vl vl pr: 1fr / se se pr: auto | auto 1fr 52", (same(11.0), (4.0, 10.0))),
        (Rail, Large) if side == Side::Keys => ("ic ac se: auto / tx tx se: auto / vl vl se: 1fr | auto 1fr 46", (same(11.0), (4.0, 10.0))),
        (Ambient, Large) if w.media() => ("tx: auto / pr: 1fr / se: auto", ((13.0, 12.0, 11.0, 12.0), (1.0, 0.0))),
        (Ambient, Large) if known => ("vl: auto / tx: auto / pr: 1fr", ((11.0, 12.0, 11.0, 12.0), (1.0, 0.0))),
        (Ambient, Large) if step => ("ic: 28 / tx: auto / pr: 1fr / se: auto", ((8.0, 12.0, 11.0, 12.0), (1.0, 0.0))),
        (Ambient, Large) => ("ic: 28 / vl: auto / tx: 1fr / pr: auto / se: auto", ((8.0, 12.0, 11.0, 12.0), (2.0, 0.0))),
        (Ruler, Large) if w.media() => ("tx ac: auto / pr pr: 1fr / se se: auto | 1fr auto", (same(12.0), (6.0, 6.0))),
        (Ruler, Large) if step => ("tx ac ic: auto / pr pr pr: 1fr / se se se: auto | 1fr auto auto", (same(12.0), (6.0, 4.0))),
        (Ruler, Large) if !known => ("tx ac ic: auto / vl vl vl: 1fr / pr pr pr: auto / se se se: auto | 1fr auto auto", (same(12.0), (6.0, 4.0))),
        (Keys, Large) if w.media() => ("ar tx: 34 / pr pr: 1fr | 34 1fr", (same(9.0), (8.0, 8.0))),
        (Keys, Large) => ("ic tx ac: auto / pr pr pr: 1fr / se se se: auto | auto 1fr auto", (same(9.0), (8.0, 8.0))),
        (_, Large) if known => ("ic vl: auto / tx tx: auto / pr pr: 1fr | auto 1fr", (same(11.0), (4.0, 9.0))),
        (_, Large) if w.media() => ("ar tx ac: auto / pr pr pr: 1fr / se se se: auto | 44 1fr auto", (same(11.0), (8.0, 5.0))),
        (_, Large) if step => ("ic tx ac: auto / pr pr pr: 1fr / se se se: auto | auto 1fr auto", (same(11.0), (6.0, 5.0))),
        (_, Large) => ("ic tx ac: auto / vl vl vl: 1fr / pr pr pr: auto / se se se: auto | auto 1fr auto", (same(11.0), (8.0, 7.0))),

        // ---- as wide as the popup, and with a picture or the forecast
        (Split, _) if w.media() => ("ar tx ac: 1.2fr / ar pr pr: 1fr / ar se se: 38 | 162 1fr auto", (same(0.0), (1.0, 1.0))),
        (Split, _) => ("ic tx: 54 / pr pr: 1fr | 54 1fr", (same(0.0), (1.0, 1.0))),
        (Keys, _) if w.media() => ("ar tx: auto / ar pr: 1fr | 138 1fr", (same(12.0), (8.0, 14.0))),
        (_, _) if w.media() => ("ar tx ac: auto / ar pg pg: auto / ar pr pr: 1fr / ar se se: auto | 138 1fr auto", (same(12.0), (5.0, 14.0))),
        (Number | Ruler, _) => ("tx vl: auto / pr pr: 1fr | 1fr auto", (same(14.0), (4.0, 10.0))),
        (Ambient, _) => ("vl: auto / tx: auto / pr: 1fr", (same(12.0), (2.0, 0.0))),
        _ => ("ic tx vl: auto / pr pr pr: 1fr | auto 1fr auto", (same(12.0), (6.0, 10.0))),
    }
}

// -------------------------------------------------------------------- words

/// A line of words, and what stands there if it is too long.
#[derive(Clone)]
struct Phrase {
    text: String,
    short: String,
    size: f32,
    weight: u16,
    color: u32,
    /// It may take two lines.
    two: bool,
    /// In the letters of a screen.
    mono: bool,
}

const LINE: f32 = 1.3;

impl Skin {
    fn centered(&self, w: &What) -> bool {
        match w.t.size {
            Size::Small | Size::Tall => !matches!(self.style, Style::Number | Style::Line),
            Size::Row => false,
            _ => self.style == Style::Ambient,
        }
    }

    /// Values are in the letters of a screen.
    fn mono(&self) -> bool {
        matches!(self.style, Style::Display | Style::Dots)
    }

    /// Name and state, as this style shows them.
    fn words(&self, w: &What) -> Vec<Phrase> {
        use Size::*;
        use Style::*;
        let small = matches!(w.t.size, Small | Tall);
        let known = w.is(&["sensor", "weather"]);
        let line = |text: &str, size: f32, weight: u16, color: u32| Phrase { text: text.into(), short: text.into(), size, weight, color, two: false, mono: false };
        let (mut size, mut weight, mut color) = (if small { 11.5 } else { 13.5 }, 600, self.ink);
        let mut second = (w.state.as_str(), if small { 11.0 } else { 12.0 }, 400, self.dim);
        let large = matches!(w.t.size, Large | Banner);
        if large && !w.media() && !w.list() && w.usable {
            second.0 = w.more_words.as_str();
        }
        let value = w.usable && self.value_size(w).is_some();
        let set_to = format!("{}{}", w.value.0, w.value.1);
        match self.style {
            _ if w.media() && w.usable => {
                if w.t.size == Banner {
                    (size, second.1) = (if self.style == Number { 19.0 } else { 16.0 }, 13.0);
                } else if self.style == Number && !small {
                    size = 14.0;
                }
            }
            Fill if w.t.size == Row && w.slide.is_some() => second.0 = "",
            Number if w.usable => {
                (size, weight) = (if small { 11.0 } else { 12.0 }, 500);
                if w.list() && w.t.size == Large {
                    second = (&w.state, 20.0, 600, self.color);
                } else if !value && w.value.0.is_empty() {
                    (size, weight, color) = (if small { 13.0 } else { 16.0 }, 600, self.color);
                } else if !(w.kind == "climate" && w.t.size == Row) {
                    // (it stands at the right)
                    second.0 = "";
                }
            }
            Split if w.t.size == Large && w.usable => {
                second.0 = w.state.as_str();
                if known {
                    (second.1, second.2, second.3) = (14.0, 600, self.ink);
                }
            }
            Split if w.t.size == Banner && w.usable => second = (&w.state, 18.0, 600, self.ink),
            Ambient if w.t.size == Large && w.usable && w.step.is_none() && !w.list() && !w.media() => second.0 = "",
            Ruler => {
                weight = 500;
                if w.t.size == Large && w.usable && w.step.is_none() && !w.list() && !known {
                    second.0 = "";
                }
            }
            Keys if w.t.size == Large && w.usable => {
                second.0 = w.state.as_str();
                if known {
                    (second.1, second.2, second.3) = (16.0, 600, self.ink);
                }
            }
            Keys if matches!(w.t.size, Wide | Tall) && w.slide.is_some() => (second.2, second.3) = (600, self.color),
            // (what it is set to is what its keys are for)
            Display | SideKeys if w.is(&["climate", "humidifier"]) && w.usable && matches!(w.t.size, Wide | Row) => second.0 = set_to.as_str(),
            Display if w.t.size == Large && !known && !w.is(&["climate", "humidifier"]) => second.0 = "",
            Cells | Metro if w.t.size == Large && w.slide.is_some() && !value && w.kind != "fan" => second.0 = w.state.as_str(),
            Cells | Metro if w.t.size == Large && value && !known => second.0 = "",
            Line if w.t.size == Large && w.usable && w.step.is_none() && !w.list() && !known => second.0 = "",
            Fader if w.t.size == Large && w.slide.is_some() => second.0 = "",
            // (there is no other place for how far it is)
            Switch | Dots if w.t.size == Large && w.slide.is_some() => second.0 = w.state.as_str(),
            _ => {}
        }
        if self.style == Display {
            (weight, second.2) = (500, 400);
        }
        if w.on && w.usable && !w.t.show_icon && matches!(self.style, Rail | Keys | Cells | Switch | Fader | Dots | Ticket) {
            // (otherwise the icon says that it is on)
            (second.2, second.3) = (600, self.color);
        }
        // (what stands on the tile in large letters is not said again)
        if value && (second.0 == format!("{}{}", w.value.0, w.value.1)) {
            second.0 = "";
        }
        let mut out = vec![];
        if let (Ambient, Banner, true, Some((name, _))) = (self.style, w.t.size, known && w.usable && !second.0.is_empty(), &w.name) {
            // (there is room for one line)
            return vec![line(&format!("{name}, {}", second.0.to_lowercase()), size, weight, color)];
        }
        let list = w.list() && w.usable && matches!(w.t.size, Small | Wide) && self.style != Number;
        match &w.name {
            Some((name, short)) if list => {
                out.push(Phrase { two: true, ..line(&w.state, size, weight, color) });
                second.0 = short;
                let _ = name;
            }
            None if list => second = (&w.state, size, weight, color),
            Some((name, short)) => out.push(Phrase { short: short.clone(), two: true, ..line(name, size, weight, color) }),
            // (alone it is the larger of the two)
            None if second.2 < 600 && self.style != Number => second = (second.0, size, 600, second.3),
            None => {}
        }
        if !second.0.is_empty() {
            // (a song has a longer name than a value)
            let mono = self.style == Display && !w.media();
            out.push(Phrase { mono, ..line(second.0, second.1, second.2, second.3) });
        }
        if w.media() && w.t.size == Banner && w.usable && !w.place.is_empty() && self.style != Keys {
            out.push(line(&w.place, 12.0, 400, self.dim));
        }
        out
    }

    /// How large the value stands on the tile. None: it is part of the words, or not there.
    fn value_size(&self, w: &What) -> Option<f32> {
        use Size::*;
        use Style::*;
        let worded = !w.value.0.starts_with(|c: char| c.is_ascii_digit() || c == '-');
        let pick = |number: f32, words: f32| Some(if worded { words } else { number });
        let known = w.is(&["sensor", "weather"]);
        if !w.usable || w.value.0.is_empty() || w.media() || w.step.is_some() && w.t.size != Small && !matches!(self.style, Display | SideKeys) || w.list() && w.t.size == Large {
            return None;
        }
        match (self.style, w.t.size) {
            // (a fan with a few speeds has names for them)
            (style, Row) if is_apart(style) && w.slide.as_ref().is_some_and(|s| s.steps == 0) => pick(25.0, 15.5),
            (Switch | Dots, Large) if w.slide.is_some() => None,
            (Rider, Large) if w.slide.is_some() && !worded => Some(22.0),
            (Rider, Large) if w.slide.is_some() => None,
            (Fader, Large) if w.slide.is_some() => pick(27.0, 19.0),
            (Ticket, Large) if w.slide.is_some() => pick(23.0, 18.0),
            (Number, Small) => pick(if w.value.0.chars().count() + w.value.1.chars().count() > 3 { 20.0 } else { 24.0 }, 13.5),
            (Number, Wide) => pick(29.0, 19.0),
            (Number, Tall) => pick(22.0, 14.5),
            (Number, Row) if w.list() => pick(17.0, 14.0),
            (Number, Row) => pick(31.0, 21.0),
            (Number, Large) if known => pick(42.0, 24.0),
            (Number, Large) => pick(52.0, 28.0),
            (Number, Banner) => pick(42.0, 28.0),
            (Fill, Row) if w.slide.is_some() => pick(25.0, 21.0),
            (Split, _) | (Keys, Large) => None,
            // (the words have it where there is something beside them)
            (Cells | Metro, Large) if w.slide.is_some() && (w.more.is_some() || worded || !matches!(w.value.1.as_str(), "" | "%")) => None,
            (Cells, Large) if w.slide.is_some() => Some(22.0),
            (Metro, Large) if w.slide.is_some() => Some(19.0),
            (Display, Large) if known => pick(26.0, 17.0),
            (Display, Banner) if known => pick(28.0, 17.0),
            (Display, Large) => pick(31.0, 22.0),
            (Line, Row) if w.slide.is_some() => pick(37.0, 26.0),
            (Line, Large) if known => pick(31.0, 21.0),
            (Line, Large) => pick(49.0, 29.0),
            (Line, Banner) => pick(45.0, 28.0),
            (SideKeys, Row) if w.slide.is_some() && !worded && matches!(w.value.1.as_str(), "" | "%") => Some(25.0),
            (SideKeys, Large) if !known => pick(36.0, 20.0),
            (_, Large) if known => pick(if self.style == Ambient { 32.0 } else { 26.0 }, 18.0),
            (Fill, Large) => pick(42.0, 26.0),
            (Rail, Large) => pick(26.0, 18.0),
            (Ambient, Large) => pick(31.0, 21.0),
            (_, Large) => pick(35.0, 25.0),
            (_, Banner) => pick(36.0, 24.0),
            _ => None,
        }
    }

    fn light(&self) -> u16 {
        match self.style {
            Style::Ruler | Style::Line => 300,
            Style::Display => 400,
            Style::Dots => 700,
            _ => 600,
        }
    }
}

/// Which corners of a tile a part of it has.
fn corners(tile: Area, r: Area) -> Corners {
    let near = |a: f32, b: f32| (a - b).abs() < 0.6;
    let (left, top) = (near(tile.0, r.0), near(tile.1, r.1));
    let (right, bottom) = (near(tile.0 + tile.2, r.0 + r.2), near(tile.1 + tile.3, r.1 + r.3));
    [left && top, right && top, right && bottom, left && bottom]
}

// -------------------------------------------------------------------- drawing

impl Maker {
    fn wide(&self, text: &str, size: f32, weight: u16) -> f32 {
        measure(text, font(size, weight, self.s)) as f32 / self.s
    }

    pub fn pane(&mut self, r: Area, color: u32, radius: f32, round: Corners, act: Option<Act>) {
        self.put(r.0, r.1, r.2, r.3, Draw::Pane { color, radius, round, lifted: false }, act);
    }

    fn aligned(&mut self, r: Area, text: &str, size: f32, weight: u16, color: u32, align: Align) {
        self.written(r, text, size, weight, false, color, align);
    }

    fn wide_in(&self, text: &str, size: f32, weight: u16, mono: bool) -> f32 {
        measure(text, Font { mono, ..font(size, weight, self.s) }) as f32 / self.s
    }

    #[allow(clippy::too_many_arguments)]
    fn written(&mut self, r: Area, text: &str, size: f32, weight: u16, mono: bool, color: u32, align: Align) {
        let font = Font { mono, ..font(size, weight, self.s) };
        self.put(r.0, r.1, r.2, r.3, Draw::Text { text: text.into(), font, color, align }, None);
    }

    /// In the middle, and a little smaller if it is too long.
    fn tight(&mut self, r: Area, text: &str, size: f32, weight: u16, color: u32) {
        let size = [1.0, 0.94, 0.88, 0.82].into_iter().map(|k| size * k).find(|z| self.wide(text, *z, weight) <= r.2 - 2.0).unwrap_or(size * 0.82);
        self.aligned(r, text, size, weight, color, Align::Center);
    }

    /// A tile in another style than the classic one, or in one of the sizes that came with them.
    pub fn styled(&mut self, p: &Palette, now: &Now, t: &TileView, tile: Area) {
        let w = what(now, t);
        let mut k = skin(p, &w, t.style);
        if let Some(c) = &t.card {
            if k.style != Style::Ticket {
                self.ground(p, &k, &w, tile, None);
            }
            let tile = if k.style == Style::Metro { self.roof(&k, tile) } else { tile };
            return self.styled_card(&k, t, c, tile);
        }
        if w.kind == "camera" && w.usable && (t.size != Size::Small || w.art.is_some()) {
            return self.camera(p, now, &k, &w, tile);
        }
        let stub = self.stub(&k, &w);
        if k.style == Style::Ticket {
            self.ticket(&k, tile, stub, w.tap.clone());
        } else {
            self.ground(p, &k, &w, tile, w.tap.clone());
        }
        // (what is on it is below the line at its top)
        let tile = if k.style == Style::Metro { self.roof(&k, tile) } else { tile };
        let (main, side) = (main_of(&w, k.style), side_of(&w, main_of(&w, k.style)));
        // the keys have a part of it for themselves
        let whole = tile;
        let tile = self.keys_aside(&k, &w, whole);
        // (then a click on its icon is one on the tile, or one on its name)
        let filled = is_slider(&w, k.style) && k.style != Style::Line;
        if k.style == Style::Line {
            self.edge_line(&k, &w, tile);
        } else if filled {
            // the tile itself is the slider
            self.slide_on(&k, &w, (tile, tile), tile, matches!(t.size, Size::Tall | Size::Large), Face::Plain, (k.round, corners(whole, tile)));
        }
        // (its cover is behind the words)
        let covered = k.style == Style::SideKeys && t.size == Size::Large && w.media() && w.usable && t.show_icon;
        if covered {
            self.behind_words(&k, &w, whole, tile);
        }
        let edge = k.style == Style::Number && t.size == Size::Wide && main == Main::Slide;
        if edge {
            let high = 18.0f32.max(15.0 / self.s);
            self.slide_on(&k, &w, (tile, (tile.0, tile.1 + tile.3 - high, tile.2, high)), (tile.0, tile.1 + tile.3 - 5.0, tile.2, 5.0), false, Face::Edge, (k.round, ALL));
        }
        let hair = self.hair();
        let (plan, (pad, gap)) = plan(k.style, &w, main, side);
        let gap = if k.style == Style::Split { (hair, hair) } else { gap };
        let inner = (tile.0 + pad.3, tile.1 + pad.0, tile.2 - pad.1 - pad.3, tile.3 - pad.0 - pad.2);
        // a name on two lines of a small tile: the icon makes room
        let mut lines = k.words(&w);
        // (as wide as the words can be, with what stands beside them)
        let ac = w.more.is_some() || w.list() && t.size == Size::Wide;
        let beside = plan.split('/').map(|r| r.split(':').next().unwrap_or("")).find(|r| r.contains("tx")).unwrap_or("");
        let taken = |name: &str| match name {
            "ic" if t.show_icon => gap.1 + if ac { 34.0 } else { 38.0 },
            "ar" if t.show_icon => 44.0 + gap.1,
            "ac" if ac => 26.0 + gap.1,
            "pr" | "se" => 50.0 + gap.1,
            _ => 0.0,
        };
        let room = inner.2 - if t.size == Size::Large { beside.split_whitespace().map(taken).sum() } else { 0.0 };
        let (split, small) = (k.style == Style::Split, matches!(t.size, Size::Small | Size::Tall));
        // (without an icon the words are on its color)
        let lit = split && !t.show_icon && w.on && w.usable && main == Main::None && matches!(t.size, Size::Small | Size::Wide);
        if lit || covered && w.art.is_some() {
            lines.iter_mut().for_each(|l| l.color = WHITE);
        }
        if let Some(s) = stub.filter(|s| s.words) {
            // (it is as high as two lines)
            let color = if s.filled && w.on && w.usable { Some(WHITE) } else { None };
            lines.iter_mut().for_each(|l| (l.two, l.color) = (false, color.unwrap_or(l.color)));
        }
        let mut settled = self.settle(&lines, room - if split { 4.0 } else { 0.0 }, 1000.0);
        if k.style == Style::Rail && t.size == Size::Large && settled.len() > 2 && k.value_size(&w).is_some() {
            // (the value below it says more)
            lines.truncate(1);
            settled.truncate(2);
        }
        let high: f32 = settled.iter().map(|l| l.size * LINE).sum::<f32>() + if split { 9.0 } else { 0.0 };
        // (a name on two lines leaves no room for the dots)
        let (main, plan, (pad, gap)) = if main == Main::Meter && high > 36.0 {
            let (plan, space) = self::plan(k.style, &w, Main::None, side);
            (Main::None, plan, space)
        } else {
            (main, plan, (pad, gap))
        };
        let inner = (tile.0 + pad.3, tile.1 + pad.0, tile.2 - pad.1 - pad.3, tile.3 - pad.0 - pad.2);
        let icon = match (t.size, k.style) {
            (Size::Small, _) if settled.is_empty() => 48.0,
            (Size::Small, Style::Display) if high > 36.0 => 22.0,
            (Size::Small, _) if high > 36.0 => 26.0,
            (Size::Small, Style::Ruler | Style::Display) => 28.0,
            (Size::Small, Style::Line) => 29.0,
            (Size::Small, _) => 34.0,
            (Size::Tall, _) => 36.0,
            (_, Style::Ruler) => 26.0,
            (_, Style::Line | Style::Display) => 28.0,
            (_, Style::SideKeys) => 30.0,
            (Size::Wide, Style::Cells) => 34.0,
            (Size::Wide, Style::Rail) if main == Main::Slide => 32.0,
            (Size::Wide, Style::Rail | Style::Keys) => 34.0,
            (Size::Large | Size::Row, Style::Keys | Style::Cells) => 34.0,
            (Size::Large, _) if w.more.is_some() => 34.0,
            (Size::Row, _) if main == Main::Step => 34.0,
            _ => 38.0,
        };
        let apart = is_apart(k.style);
        let sign = match stub {
            // (all of the part that is torn off)
            Some(s) if s.top && !s.words => (s.at, s.at),
            _ if apart => self.sign_size(&k, &w, main, high),
            _ => (icon, icon),
        };
        // in a row the slider has what the words leave
        let row = apart && t.size == Size::Row && main == Main::Slide;
        let worded = lines.iter().map(|l| self.wide_in(&l.text, l.size, l.weight, l.mono).min(self.wide_in(&l.short, l.size, l.weight, l.mono))).fold(0.0, f32::max);
        let named = |name: &str| plan.split([' ', ':', '/', '|']).any(|n| n == name);
        // (nothing would be left in a style that shows no icon)
        let on_name = filled && w.name.is_some() && !(t.show_icon && (named("ic") || named("ar")));
        let bare = lines.is_empty() && k.value_size(&w).is_none() && main == Main::None;
        let (plan, inner) = if bare && !named("ic") && t.show_icon { ("ic: 1fr", inner) } else { (plan, inner) };
        // (without a name the value stands beside the icon)
        let alone = k.style == Style::Line && t.size == Size::Row && lines.is_empty() && named("vl");
        let plan = if alone { "ic vl pr se ac: 1fr | auto 1fr auto auto auto" } else { plan };
        if bare && k.disc.is_none() && k.style != Style::Ticket {
            k.icon = k.color;
        }
        let want = |name: &str| -> Option<(f32, f32)> {
            match name {
                "ic" => t.show_icon.then_some(sign),
                "ar" => t.show_icon.then_some((44.0, 44.0)),
                "tx" => (!lines.is_empty()).then_some((if row { worded.clamp(24.0, 96.0) + 2.0 } else { 40.0 }, if split && t.size == Size::Tall { high.max(40.0) } else { high })),
                // (as wide as it can become, so that the slider stays as it is)
                "vl" if row => k.value_size(&w).map(|z| (self.value_wide(&k, &w, z).max(if w.value.1 == "%" || w.value.1.is_empty() { 60.0 } else { 74.0 }), z * 1.12)),
                "vl" => k.value_size(&w).map(|z| (self.value_wide(&k, &w, z), z * 1.12)),
                "pr" if edge => None,
                "pr" => self.main_size(&k, &w, main).map(|(w, h)| (w, h)),
                "se" => match side {
                    Side::None => None,
                    Side::Volume => Some((100.0, 22.0)),
                    Side::Mode => Some((self.mode_wide(&k, &w), 36.0)),
                    Side::Dots => Some((100.0, if k.style == Style::Rail { 27.0 } else { 32.0 })),
                    Side::Keys => Some((100.0, if matches!(k.style, Style::Rail | Style::Ambient) { 29.0 } else { 32.0 })),
                },
                "ac" => ac.then_some(if split {
                    (34.0, 34.0)
                } else if w.more.is_none() {
                    (18.0, 38.0)
                } else if t.size == Size::Large {
                    (26.0, 26.0)
                } else if matches!(k.style, Style::Rail | Style::Keys | Style::Cells) {
                    (28.0, 28.0)
                } else {
                    (32.0, 32.0)
                }),
                "pg" => w.song.map(|_| (100.0, 4.0)),
                "up" | "dn" => w.slide.is_some().then_some((40.0, 46.0)),
                _ => None,
            }
        };
        let mut parts = lay(plan, inner, gap, &want);
        // (a slider can be held anywhere on the tile, but not where there is a button)
        let held = main == Main::Slide && matches!(t.size, Size::Small | Size::Wide | Size::Tall | Size::Row);
        if held {
            parts.sort_by_key(|p| p.0 != "pr");
        }
        for (name, r) in parts {
            // each field of a split tile is a surface of its own
            let round = corners(tile, r);
            if split && !matches!(name, "ar") {
                let back = if name == "ic" || lit && name == "tx" { k.disc.unwrap_or(k.key) } else { k.key };
                self.pane(r, back, k.round, round, if matches!(name, "ic" | "tx") && !held { w.tap.clone() } else { None });
                if held && matches!(name, "ic" | "tx" | "vl") {
                    self.put(r.0, r.1, r.2, r.3, Draw::Zone { radius: k.round, round }, w.tap.clone());
                }
            }
            match name {
                "ic" if apart => {
                    let r = if stub.is_some_and(|s| s.words) { (r.0, r.1, r.2.max(36.0), r.3) } else { r };
                    let (iw, ih) = (sign.0.min(r.2), sign.1.min(r.3));
                    // (it begins where the words do)
                    let x = if k.style == Style::Fader && t.size == Size::Large { r.0 } else { r.0 + (r.2 - iw) / 2.0 };
                    self.sign_in(&k, (x, r.1 + (r.3 - ih) / 2.0, iw, ih), &w.icon, w.on && w.usable, turns(&w.tap), None);
                }
                "ic" => {
                    let mut spot = square(r, icon);
                    // (it begins where the words do, or ends where the line does)
                    match (k.style, t.size) {
                        (Style::Line, Size::Large) => spot.0 = r.0 + r.2 - spot.2 * 0.86,
                        (Style::Line, _) => spot.0 = r.0 - spot.2 * 0.14,
                        (Style::SideKeys, Size::Large) => spot.0 = r.0 - spot.2 * 0.14,
                        _ => {}
                    }
                    if let Some(c) = k.disc.filter(|_| !split) {
                        self.pane(spot, c, k.disc_round(spot.2), ALL, None);
                    }
                    let size = if k.disc.is_none() { spot.2 * 0.7 } else { spot.2 * ICON };
                    self.icon(spot.0, spot.1, spot.2, spot.3, &w.icon, size, k.icon);
                    if filled {
                        self.zone(tile, spot, 12.0, w.tap.clone());
                    }
                }
                "ar" => {
                    self.art(&k, &w, whole, r);
                    if filled {
                        self.zone(tile, r, 12.0, w.tap.clone());
                    }
                }
                "tx" => {
                    let edge = if small {
                        (3.0, 6.0)
                    } else if ac {
                        (7.0, 8.0)
                    } else {
                        (9.0, 11.0)
                    };
                    let r = if split { (r.0 + edge.0, r.1, r.2 - edge.1, r.3) } else { r };
                    // (the button in the corner has no place of its own)
                    if k.style == Style::Rider && t.size == Size::Wide && main == Main::Slide {
                        self.beside(&lines, (r.0 + 3.0, r.1, r.2 - if ac { 3.0 } else { 6.0 }, r.3));
                        continue;
                    }
                    let aside = if t.size == Size::Wide { (24.0, 48.0) } else { (6.0, 36.0) };
                    let r =
                        if k.style == Style::Ambient && ac && (t.size == Size::Wide || w.media() && t.size == Size::Large) { (r.0 + aside.0, r.1, r.2 - aside.1, r.3) } else { r };
                    let words = self.put_words(&k, &w, &lines, r);
                    if on_name {
                        self.zone(tile, words, 10.0, w.tap.clone());
                    }
                }
                "vl" => self.value(&k, &w, r),
                "pr" => self.main(&k, &w, main, tile, r),
                "se" => self.side(&k, &w, side, tile, r),
                "ac" => self.rest(&k, &w, r),
                "pg" => self.line(&k, (r.0, r.1, r.2, 4.0), w.song.unwrap_or(0)),
                "up" | "dn" => {
                    let up = name == "up";
                    let act = w.nudges[up as usize].clone();
                    self.button_in(&k, r, &key("", if up { "plus" } else { "minus" }, false, act), 14.0, ALL, false);
                }
                _ => {}
            }
        }
        // (these have no place for it in their plan)
        if k.style == Style::Ambient && ac && (t.size == Size::Wide || t.size == Size::Large && !w.list()) {
            let side = if t.size == Size::Wide { 30.0 } else { 26.0 };
            let y = if t.size == Size::Wide && main == Main::Slide {
                tile.1 + 8.0
            } else if t.size == Size::Wide {
                tile.1 + (tile.3 - side) / 2.0
            } else {
                tile.1 + 9.0
            };
            self.rest(&k, &w, (tile.0 + tile.2 - side - 9.0, y, side, side));
        }
        if let Some(done) = w.song.filter(|_| !w.media()) {
            self.line(&k, (tile.0 + 16.0, tile.1 + tile.3 - 8.0, tile.2 - 32.0, 3.0), done);
        }
    }

    /// What a tile stands on.
    fn ground(&mut self, p: &Palette, k: &Skin, w: &What, (x, y, bw, h): Area, tap: Option<Act>) {
        match (k.style, k.back) {
            (Style::Classic, Some(back)) => {
                let glow = (w.on && w.usable).then_some(k.deep);
                self.put(x, y, bw, h, Draw::Tile { color: back, radius: k.round, raised: true, glow }, tap);
            }
            // (only the lines between its fields are seen of it)
            // (each part of it is drawn where the keys are)
            (Style::SideKeys, _) if w.t.card.is_none() => self.pane((x, y, bw, h), clear(p.text, 0.0), k.round, ALL, tap),
            (Style::Fader, Some(back)) => self.put(x, y, bw, h, Draw::Plate { color: back, radius: k.round }, tap),
            (Style::Display, Some(back)) => self.put(x, y, bw, h, Draw::Raised { color: back, radius: k.round, lifted: true }, tap),
            (Style::Split | Style::SideKeys, _) => {
                self.pane((x, y, bw, h), clear(k.line, 0.0), k.round, ALL, tap);
                let hair = self.hair();
                self.pane((x + hair, y + hair, bw - 2.0 * hair, h - 2.0 * hair), k.line, k.round - hair, ALL, None);
            }
            (_, back) => {
                let lifted = matches!(k.style, Style::Fill | Style::Rail | Style::Metro);
                self.put(x, y, bw, h, Draw::Pane { color: back.unwrap_or(clear(p.text, 0.0)), radius: k.round, round: ALL, lifted }, tap);
            }
        }
        if let Some(strength) = k.shine {
            self.put(x, y, bw, h, Draw::Shine { color: k.deep, radius: k.round, strength }, None);
        }
        if let Some((color, width)) = k.edge {
            self.put(x, y, bw, h, Draw::Outline { color, radius: k.round, width }, None);
        }
    }

    /// The lines as they fit: a name without its room if need be, smaller, or on two lines.
    fn settle(&self, lines: &[Phrase], room: f32, high: f32) -> Vec<Phrase> {
        let mut out: Vec<Phrase> = vec![];
        let all: f32 = lines.iter().map(|l| l.size * LINE).sum();
        for l in lines {
            let fits = |text: &str, size: f32| self.wide_in(text, size, l.weight, l.mono) <= room;
            let less = (l.size * 0.92).max(10.5);
            let least = (l.size * 0.72).max(9.5);
            // (a single word cannot go on below)
            let two = l.two && l.short.contains(' ') && all - l.size * LINE + 2.0 * less * LINE <= high + 3.0;
            let sizes = [(&l.text, l.size), (&l.short, l.size), (&l.short, less), (&l.short, if two || !l.two { less } else { least })];
            let found = sizes.into_iter().find(|(t, z)| fits(t, *z));
            match found {
                Some((text, size)) => out.push(Phrase { text: text.clone(), size, ..l.clone() }),
                None if two => {
                    for part in self.lines(&l.short, less, l.weight, room) {
                        out.push(Phrase { text: part, size: less, ..l.clone() });
                    }
                }
                None => out.push(Phrase { text: l.short.clone(), size: if l.two { least } else { less }, ..l.clone() }),
            }
        }
        out
    }

    /// Returns where they are.
    fn put_words(&mut self, k: &Skin, w: &What, lines: &[Phrase], r: Area) -> Area {
        // name and the rest beside each other
        if k.style == Style::Number && w.usable && matches!(w.t.size, Size::Large) && !w.media() && !w.list() && w.is(&["climate", "humidifier", "sensor", "weather"]) {
            let rest = self.wide(&w.more_words, 12.0, 400);
            let rest = rest.min(r.2 * 0.62);
            self.aligned((r.0 + r.2 - rest, r.1, rest, r.3), &w.more_words, 12.0, 400, k.dim, Align::Right);
            let lines = self.settle(lines, r.2 - rest - 4.0, r.3);
            if let Some(l) = lines.first() {
                self.aligned((r.0, r.1, r.2 - rest - 4.0, r.3), &l.text, l.size, l.weight, l.color, Align::Left);
            }
            return r;
        }
        let lines = self.settle(lines, r.2, r.3.max(if matches!(w.t.size, Size::Small) { 1000.0 } else { 0.0 }));
        let high: f32 = lines.iter().map(|l| l.size * LINE).sum();
        let mut y = r.1 + (r.3 - high) / 2.0;
        // (below the value, not in the middle of what is left)
        if k.style == Style::Ambient && w.t.size == Size::Large && w.step.is_none() {
            y = r.1;
        }
        let align = if k.centered(w) { Align::Center } else { Align::Left };
        let wide = lines.iter().map(|l| self.wide_in(&l.text, l.size, l.weight, l.mono)).fold(0.0, f32::max).min(r.2);
        let there = (if align == Align::Center { r.0 + (r.2 - wide) / 2.0 } else { r.0 }, y, wide, high);
        for l in lines {
            let h = l.size * LINE;
            self.written((r.0, y - 1.0, r.2, h + 2.0), &l.text, l.size, l.weight, l.mono, l.color, align);
            y += h;
        }
        there
    }

    /// The name, and the state at the other end of the line.
    fn beside(&mut self, lines: &[Phrase], r: Area) {
        let (first, last) = match lines {
            [one] => (Some(one), None),
            [one, two, ..] => (Some(one), Some(two)),
            _ => return,
        };
        let mut left = r.2;
        if let Some(l) = last {
            let wide = self.wide_in(&l.text, l.size, l.weight, l.mono).min(r.2 * 0.55) + 2.0;
            self.aligned((r.0 + r.2 - wide, r.1, wide, r.3), &l.text, l.size, l.weight, l.color, Align::Right);
            left -= wide + 5.0;
        }
        if let Some(l) = first {
            for l in self.settle(&[Phrase { two: false, ..l.clone() }], left, 0.0) {
                self.aligned((r.0, r.1, left, r.3), &l.text, l.size, l.weight, l.color, Align::Left);
            }
        }
    }

    fn value_wide(&self, k: &Skin, w: &What, size: f32) -> f32 {
        let gap = if w.value.1.is_empty() { 0.0 } else { 2.0 };
        let mono = k.mono();
        self.wide_in(&w.value.0, size, k.light(), mono) + self.wide_in(&w.value.1, size * 0.55, if mono { 400 } else { 600 }, mono) + gap + 2.0
    }

    /// The value in large letters, its unit in small ones.
    fn value(&mut self, k: &Skin, w: &What, r: Area) {
        let Some(size) = k.value_size(w) else { return };
        let size = (0..12).map(|i| size * (1.0 - i as f32 * 0.05)).find(|z| self.value_wide(k, w, *z) <= r.2).unwrap_or(size * 0.45);
        let all = self.value_wide(k, w, size);
        let known = w.is(&["sensor", "weather"]);
        let x = match (k.centered(w), w.t.size) {
            (true, Size::Large | Size::Banner) => r.0 + (r.2 - all) / 2.0,
            (_, Size::Row) if k.style == Style::Number => r.0,
            (_, Size::Row | Size::Banner) => r.0 + r.2 - all,
            (_, Size::Large) if known && !matches!(k.style, Style::Number | Style::Display | Style::Ticket) => r.0 + r.2 - all,
            _ => r.0,
        };
        // (large letters begin a little further in than small ones)
        let x = if x == r.0 { x - size * 0.03 } else { x };
        let color = if k.style == Style::Number && w.on { k.color } else { k.ink };
        let (h, y) = (size * 1.5, r.1 + r.3 / 2.0 - size * 0.75);
        // (at the lower end of a small tile)
        let y = if k.style == Style::Number && w.t.size == Size::Small { r.1 + r.3 - size * 1.22 } else { y };
        let mono = k.mono();
        let first = self.wide_in(&w.value.0, size, k.light(), mono);
        self.written((x, y, first + 6.0, h), &w.value.0, size, k.light(), mono, color, Align::Left);
        let small = size * 0.55;
        self.written((x + first + 2.0, y + (size - small) * 0.41, all - first + 4.0, h), &w.value.1, small, if mono { 400 } else { 600 }, mono, color, Align::Left);
    }

    /// A slider. `hold`: where it can be taken hold of, `reach`: where a click sets it.
    #[allow(clippy::too_many_arguments)]
    fn slide_on(&mut self, k: &Skin, w: &What, (hold, reach): (Area, Area), r: Area, up: bool, face: Face, (radius, round): (f32, Corners)) {
        let Some(s) = &w.slide else { return };
        let act = Act::Slide { device: w.id.into(), level: s.level, done: true };
        if let Face::Cells(rows) = face {
            // (a click on a cell is a click on where it stands)
            let n = cell_count(s.steps);
            for (i, c) in cells(n, rows, !up, (r.2, r.3), 3.0).into_iter().enumerate() {
                let level = ((i + 1) as f32 * 100.0 / n as f32).round() as u8;
                // (up to the middle between two cells)
                self.put(r.0 + c.0 - 1.5, r.1 + c.1 - 1.5, c.2 + 3.0, c.3 + 3.0, Draw::Spot, Some(Act::Slide { device: w.id.into(), level, done: true }));
            }
        }
        let knob = (face == Face::Rails).then(|| k.train()).or_else(|| {
            (face == Face::Knob).then(|| {
                let volume = w.media() && !matches!(w.t.size, Size::Small | Size::Wide | Size::Tall);
                let muted = w.t.device.as_ref().is_some_and(|d| d.muted == Some(true));
                let icon = match volume {
                    true if muted => "volume-off".to_string(),
                    true => "volume-high".to_string(),
                    _ if w.t.show_icon => w.icon.clone(),
                    _ => String::new(),
                };
                let (back, ink) = if w.on || volume { k.lit } else { (mix(k.track, if k.dark { WHITE } else { 0 }, if k.dark { 0.16 } else { 0.0 }), k.color) };
                (icon, if k.dark || w.on || volume { back } else { WHITE }, ink)
            })
        });
        self.bar_in(k, (hold, reach), r, up, face, (radius, round), (s.level, s.low, s.middle, s.steps), knob, Some(act));
    }

    #[allow(clippy::too_many_arguments)]
    fn bar_in(
        &mut self,
        k: &Skin,
        (hold, reach): (Area, Area),
        r: Area,
        up: bool,
        face: Face,
        (radius, round): (f32, Corners),
        (level, low, middle, steps): (u8, u8, Option<u8>, u32),
        knob: Option<(String, u32, u32)>,
        act: Option<Act>,
    ) {
        let px = |v: f32, from: f32| self.px(v) - self.px(from);
        let seen = |r: Area| RECT { left: px(r.0, hold.0), top: px(r.1, hold.1), right: px(r.0 + r.2, hold.0), bottom: px(r.1 + r.3, hold.1) };
        let bar = Bar { face, across: !up, level, low, middle, steps, track: k.track, fill: k.fill, ink: k.ink, knob, radius, round, at: seen(r), reach: seen(reach) };
        self.put(hold.0, hold.1, hold.2, hold.3, Draw::Bar(bar), act);
    }

    /// The slider of this style in `r`, as thick as it is there.
    fn slider_in(&mut self, k: &Skin, w: &What, tile: Area, r: Area, up: bool) {
        let whole = matches!(w.t.size, Size::Small | Size::Wide | Size::Tall | Size::Row);
        let (face, thick, radius) = self.slider_look(k, w, up);
        // (large cells are in two rows, those of a fan have their names on them)
        let steps = w.slide.as_ref().map_or(0, |s| s.steps);
        let (face, thick) = match face {
            Face::Cells(_) if w.t.size == Size::Large && !w.media() => (Face::Cells(if steps == 0 && r.3 > 34.0 { 2 } else { 1 }), r.3),
            _ => (face, thick),
        };
        let (at, round) = if k.style == Style::Split {
            (r, corners(tile, r))
        } else if up {
            let t = thick.min(r.2);
            ((r.0 + (r.2 - t) / 2.0, r.1, t, r.3), ALL)
        } else {
            (middle(r, thick), ALL)
        };
        // (a thin one can be held a little beside it as well)
        let more = if up { 0.0 } else { ((26.0 - at.3) / 2.0).max(0.0) };
        let hold = if whole { tile } else { (at.0, at.1 - more, at.2, at.3 + 2.0 * more) };
        // a click sets it on it and around it, as far as nothing else is there
        let reach = match w.t.size {
            _ if k.style == Style::Split || !whole => hold,
            Size::Small => at,
            Size::Tall => (tile.0, at.1 - 3.0, tile.2, at.3 + 6.0),
            Size::Row if is_apart(k.style) => (at.0 - 4.0, tile.1, at.2 + 8.0, tile.3),
            Size::Row => (at.0 - 4.0, tile.1, tile.0 + tile.2 - at.0 + 4.0, tile.3),
            _ => {
                let top = at.1 + at.3 / 2.0 - (at.3 / 2.0 + 2.0).max(13.0);
                // (not on what is beside it)
                let left = if matches!(k.style, Style::Switch | Style::Ticket) { at.0 - 4.0 } else { tile.0 };
                (left, top, tile.0 + tile.2 - left, tile.1 + tile.3 - top)
            }
        };
        let reach = if k.style == Style::Split { at } else { reach };
        self.slide_on(k, w, (hold, reach), at, up, face, (if k.style == Style::Split { k.round } else { radius }, round));
        if face == Face::Knob && w.t.show_icon && (whole || !w.media()) {
            let level = w.slide.as_ref().map_or(0, |s| s.level);
            self.on_knob(at, up, level, w.tap.clone());
        }
        if matches!(face, Face::Cells(_)) && w.t.size == Size::Large && steps > 0 && w.keys.len() == steps as usize {
            let lit = w.keys.iter().position(|x| x.chosen);
            for (i, c) in cells(w.keys.len(), 1, true, (at.2, at.3), 3.0).into_iter().enumerate() {
                let ink = if lit.is_some_and(|l| i <= l) { k.chosen.1 } else { k.ink };
                self.tight((at.0 + c.0, at.1 + c.1, c.2, c.3), &w.keys[i].label, 12.5, 600, ink);
            }
        }
    }

    fn slider_look(&self, k: &Skin, w: &What, up: bool) -> (Face, f32, f32) {
        let volume = w.media() && !up;
        match (k.style, w.t.size) {
            (style, size) if is_apart(style) => k.apart_look(size, w.media() && matches!(size, Size::Large | Size::Banner | Size::High), up),
            (Style::Split, _) => (Face::Plain, 1000.0, 0.0),
            (Style::Rail, Size::Tall) => (Face::Grip, 44.0, 14.0),
            (Style::Rail, _) if up => (Face::Grip, 52.0, 16.0),
            (Style::Rail, Size::Row) => (Face::Grip, 34.0, 14.0),
            (Style::Rail, _) => (Face::Grip, 14.0, 7.0),
            (Style::Ambient, _) => (Face::Line, 22.0, 0.0),
            (Style::Ruler, Size::Tall) => (Face::Ticks, 44.0, 0.0),
            (Style::Ruler, Size::Wide) => (Face::Ticks, 16.0, 0.0),
            (Style::Ruler, _) if volume => (Face::Ticks, 16.0, 0.0),
            (Style::Ruler, _) => (Face::Ticks, 30.0, 0.0),
            (Style::Cells, Size::Tall) => (Face::Cells(1), 100.0, 4.0),
            (Style::Cells, Size::Row) => (Face::Cells(1), 46.0, 4.0),
            (Style::Cells, Size::Large) if !volume => (Face::Cells(2), 60.0, 7.0),
            (Style::Cells, _) => (Face::Cells(1), 17.0, 4.0),
            (Style::Display, Size::Tall) => (Face::Stripes, 100.0, 0.0),
            (Style::Display, Size::Row) => (Face::Stripes, 25.0, 0.0),
            (Style::Display, _) => (Face::Stripes, if volume { 10.0 } else { 11.0 }, 0.0),
            (Style::Line, _) => (Face::Plain, 5.0, 0.0),
            (Style::SideKeys, _) => (Face::Plain, 18.0, 9.0),
            (Style::Number, Size::Tall) => (Face::Plain, 60.0, 8.0),
            (Style::Number, _) => (Face::Plain, 7.0, 3.5),
            _ if up => (Face::Plain, 34.0, 10.0),
            _ if volume => (Face::Plain, 20.0, 10.0),
            _ => (Face::Plain, 30.0, 10.0),
        }
    }

    /// The size of what a tile is worked with.
    fn main_size(&self, k: &Skin, w: &What, main: Main) -> Option<(f32, f32)> {
        let up = w.t.size == Size::Tall || matches!(k.style, Style::Rail | Style::Fader) && w.t.size == Size::Large;
        Some(match main {
            Main::None => return None,
            Main::Slide if w.t.size == Size::Small => (66.0, if self.settle(&k.words(w), 66.0, 1000.0).len() > 2 { 26.0 } else { 32.0 }),
            Main::Slide => (if w.more.is_some() || k.style == Style::Cells { 150.0 } else { 172.0 }, if up { 100.0 } else { self.slider_look(k, w, up).1 }),
            Main::Step if w.t.size == Size::Row => (if k.style == Style::Number { 138.0 } else { 106.0 }, 36.0),
            Main::Step => (100.0, 40.0),
            Main::Play => (136.0, 46.0),
            Main::Options if w.t.size == Size::Row => {
                (self.row_options(k, w).iter().map(|o| o.1).sum::<f32>() + self.option_gap(k) * (self.row_options(k, w).len() as f32 - 1.0), 32.0)
            }
            Main::Options => (100.0, 90.0),
            Main::Curve => (100.0, 61.0),
            Main::Days => (100.0, 60.0),
            Main::Pads if w.t.size == Size::Row => (w.pads.len() as f32 * 45.0 - 4.0, 52.0),
            Main::Pads => (100.0, 100.0),
            Main::Mini => (68.0, 44.0),
            Main::Meter => (54.0, 9.0),
        })
    }

    fn main(&mut self, k: &Skin, w: &What, main: Main, tile: Area, r: Area) {
        match main {
            Main::None => {}
            Main::Slide => {
                let up = w.t.size == Size::Tall || matches!(k.style, Style::Rail | Style::Fader) && w.t.size == Size::Large;
                self.slider_in(k, w, tile, r, up);
            }
            Main::Step => self.step_in(k, w, tile, r),
            Main::Play => self.play_in(k, w, tile, r),
            Main::Options => self.options_in(k, w, tile, r),
            Main::Curve => self.curve_in(k, w, r),
            Main::Days => self.days_in(k, w, r),
            Main::Pads => self.pads_in(k, w, r),
            Main::Meter => {
                if let Some(s) = &w.slide {
                    let r = (r.0 + (r.2 - 54.0) / 2.0, r.1, 54.0, 9.0);
                    self.bar_in(k, (r, r), r, false, Face::Dots, (0.0, ALL), (s.level, 0, None, 0), None, None);
                }
            }
            Main::Mini => {
                for (i, name) in ["minus", "plus"].into_iter().enumerate() {
                    self.button_in(k, (r.0 + i as f32 * 36.0, r.1 + (r.3 - 44.0) / 2.0, 32.0, 44.0), &key("", name, false, w.nudges[i].clone()), 12.0, ALL, false);
                }
            }
        }
    }

    fn side(&mut self, k: &Skin, w: &What, side: Side, tile: Area, r: Area) {
        match side {
            Side::None => {}
            Side::Keys => {
                let down = k.style == Style::Rail && r.3 > r.2;
                self.keys_in(k, &w.keys, tile, r, down);
            }
            Side::Dots => {
                let mut dots = w.dots.clone();
                let (r, each) = if k.style == Style::Rail {
                    // (there is only room for a few, the one that is chosen among them)
                    if let Some(i) = dots.iter().position(|d| d.2).filter(|i| *i > 2) {
                        dots.swap(2, i);
                    }
                    dots.truncate(3);
                    (r, 27.0)
                } else {
                    let r = if k.style == Style::Split { (r.0 + 8.0, r.1, r.2 - 16.0, r.3) } else { r };
                    (r, (r.2 / dots.len().max(1) as f32).min(40.0))
                };
                for (i, (color, action, chosen)) in dots.into_iter().enumerate() {
                    self.put(r.0 + i as f32 * each, r.1, each, r.3, Draw::Swatch { color, chosen: chosen && w.on }, Some(w.act(action)));
                }
            }
            Side::Volume => {
                let split = k.style == Style::Split;
                let left = if split { 10.0 } else { 0.0 };
                let bare = k.style == Style::Rail || is_apart(k.style);
                if !bare {
                    let icon = if w.t.device.as_ref().is_some_and(|d| d.muted == Some(true)) { "volume-off" } else { "volume-high" };
                    self.icon(r.0 + left, r.1, 18.0, r.3, icon, 18.0, k.ink);
                }
                let from = if bare { 0.0 } else { left + 25.0 };
                self.slider_in(k, w, tile, (r.0 + from, r.1, r.2 - from, r.3), false);
            }
            Side::Mode => {
                let r = if k.style == Style::Split { r } else { middle(r, 36.0) };
                let mode = w.mode.clone().unwrap_or_default();
                self.dropdown_in(k, tile, r, "", &mode, Some(w.lists()));
            }
        }
    }

    fn mode_wide(&self, k: &Skin, w: &What) -> f32 {
        self.wide(w.mode.as_deref().unwrap_or(""), 12.5, 600) + if matches!(k.style, Style::Ruler | Style::Line) { 26.0 } else { 38.0 }
    }

    /// A button that opens a list: what it is about, what is chosen, and an arrow.
    fn dropdown_in(&mut self, k: &Skin, tile: Area, r: Area, about: &str, now: &str, act: Option<Act>) {
        let split = k.fields();
        let bare = matches!(k.style, Style::Ruler | Style::Line);
        let (ink, dim) = (k.key_ink, mix(k.key_ink, k.key & WHITE, 0.16));
        let ink = if act.is_some() { ink } else { dim };
        self.key_in(
            k,
            r,
            k.key,
            if split {
                k.round
            } else if k.key_round > 10.0 || is_apart(k.style) {
                k.key_round.min(r.3 / 2.0)
            } else {
                10.0
            },
            if split { corners(tile, r) } else { ALL },
            act,
        );
        let dim = if bare { k.dim } else { dim };
        let pad: f32 = if bare { 2.0 } else { 11.0 };
        if bare {
            self.pane((r.0, r.1 + r.3 - self.hair(), r.2, self.hair()), k.line, 0.0, ALL, None);
        }
        let end = r.0 + r.2 - pad.min(8.0) - 17.0;
        self.icon(end + 1.0, r.1, 16.0, r.3, "chevron-down", 16.0, ink);
        let mut x = r.0 + pad;
        if !about.is_empty() && r.3 >= 52.0 && !split {
            // (one above the other where there is room for it)
            self.text(x, r.1 + r.3 / 2.0 - 17.0, end - x, 17.0, about, 12.0, 400, dim);
            self.text(x, r.1 + r.3 / 2.0 - 1.0, end - x, 18.0, now, 13.0, 600, ink);
            return;
        }
        if !about.is_empty() {
            let wide = self.wide(about, 12.0, 400) + 3.0;
            self.text(x, r.1, wide, r.3, about, 12.0, 400, dim);
            x += wide + 5.0;
        }
        self.text(x, r.1, end - x, r.3, now, 12.5, 600, ink);
    }

    /// A button with an icon, with words, or with both one above the other.
    fn button_in(&mut self, k: &Skin, r: Area, x: &Key, radius: f32, round: Corners, both: bool) {
        let (back, ink) = if x.chosen { k.chosen } else { (k.key, k.key_ink) };
        let behind = if matches!(k.style, Style::Display | Style::SideKeys | Style::Fader) { k.key } else { k.back.unwrap_or(k.line) };
        let ink = if x.act.is_some() { ink } else { mix(ink, behind & WHITE, 0.6) };
        self.key_in(k, r, back, radius, round, x.act.clone());
        if k.style == Style::Line && !x.chosen {
            self.put(r.0, r.1, r.2, r.3, Draw::Outline { color: k.line, radius, width: 1.0 }, None);
        }
        if k.style == Style::Ruler && !(x.icon == "minus" || x.icon == "plus") {
            let (h, c) = if x.chosen { (3.0, k.color) } else { (1.5, k.line) };
            self.pane((r.0, r.1 + r.3 - h, r.2, h), c, 0.0, ALL, None);
        }
        match (x.icon, both && !x.label.is_empty()) {
            ("", _) => self.tight(r, &x.label, if both { 12.5 } else { 12.0 }, 600, ink),
            (icon, true) => {
                let top = r.1 + (r.3 - 37.0) / 2.0;
                self.icon(r.0, top, r.2, 22.0, icon, 21.0, ink);
                self.tight((r.0 + 1.0, top + 22.0, r.2 - 2.0, 15.0), &x.label, 11.0, 600, ink);
            }
            (icon, _) => self.icon(r.0, r.1, r.2, r.3, icon, if icon == "stop" { 19.0 } else { 21.0 }, ink),
        }
    }

    /// Buttons side by side, or one below the other.
    fn keys_in(&mut self, k: &Skin, all: &[Key], tile: Area, r: Area, down: bool) {
        let split = k.fields();
        let gap = match k.style {
            Style::Split | Style::SideKeys => self.hair(),
            Style::Ruler => 0.0,
            Style::Rail => 3.0,
            _ => 5.0,
        };
        let n = all.len().max(1) as f32;
        for (i, x) in all.iter().enumerate() {
            let at = i as f32;
            let one = if down {
                let h = (r.3 - gap * (n - 1.0)) / n;
                (r.0, r.1 + at * (h + gap), r.2, h)
            } else {
                let w = (r.2 - gap * (n - 1.0)) / n;
                (r.0 + at * (w + gap), r.1, w, r.3)
            };
            self.between(k, r, i, all.len(), one, down);
            self.button_in(k, one, x, if split { k.round } else { k.key_round.min(one.3 / 2.0) }, if split { corners(tile, one) } else { ALL }, false);
        }
    }

    /// The line between two fields: what is behind them all is the color of a field.
    fn between(&mut self, k: &Skin, all: Area, i: usize, n: usize, one: Area, down: bool) {
        if !k.fields() || i + 1 >= n {
            return;
        }
        let hair = self.hair();
        let line = if down { (all.0, one.1 + one.3, all.2, hair) } else { (one.0 + one.2, one.1, hair, one.3) };
        self.pane(line, k.line, 0.0, ALL, None);
    }

    /// Minus, what it is set to, and plus.
    fn step_in(&mut self, k: &Skin, w: &What, tile: Area, r: Area) {
        let Some((value, usable)) = &w.step else { return };
        let act = |up| usable.then(|| Act::Step { device: w.id.into(), up });
        let button = |icon, up| key("", icon, false, act(up));
        let (large, wide) = (w.t.size == Size::Large, w.t.size == Size::Wide);
        let color = if k.style == Style::Number && w.on { k.color } else { k.ink };
        let weight = k.light();
        if k.style == Style::Split {
            // (a word alone needs all of it)
            let side = if *usable { r.2 * 0.3 } else { 0.0 };
            for (i, (x, icon, up)) in [(r.0, "minus", false), (r.0 + r.2 - side, "plus", true)].into_iter().enumerate().filter(|_| *usable) {
                let one = (x, r.1, side, r.3);
                self.button_in(k, one, &button(icon, up), k.round, corners(tile, one), false);
                self.pane((if i == 0 { x + side } else { x - self.hair() }, r.1, self.hair(), r.3), k.line, 0.0, ALL, None);
            }
            return self.tight((r.0 + side + 2.0, r.1, r.2 - 2.0 * side - 4.0, r.3), value, if large { 24.0 } else { 19.0 }, 600, color);
        }
        if k.style == Style::Rail && large {
            // from bottom to top, as its sliders are
            self.pane(r, k.key, 16.0, ALL, None);
            let bare = Skin { key: clear(k.ink, 0.0), line: k.line, ..*k };
            if *usable {
                self.button_in(&bare, (r.0, r.1, r.2, 34.0), &button("plus", true), 16.0, ALL, false);
                self.button_in(&bare, (r.0, r.1 + r.3 - 34.0, r.2, 34.0), &button("minus", false), 16.0, ALL, false);
            }
            return self.tight((r.0 + 1.0, r.1 + 30.0, r.2 - 2.0, r.3 - 60.0), value, 17.0, 600, color);
        }
        let (side, size) = match (k.style, large) {
            (Style::Ruler, true) => (32.0, 36.0),
            (Style::Ruler, _) => (30.0, if wide { 21.0 } else { 26.0 }),
            (Style::Number, true) => (34.0, 33.0),
            (Style::Number, _) => (if wide { 30.0 } else { 34.0 }, if wide { 24.0 } else { 28.0 }),
            (Style::Ambient, true) => (34.0, 32.0),
            (Style::Line, true) => (36.0, 38.0),
            (Style::Line, _) => (32.0, if wide { 26.0 } else { 27.0 }),
            (style, true) if is_apart(style) => (36.0, 30.0),
            (style, _) if is_apart(style) => (if wide { 31.0 } else { 33.0 }, if wide { 20.0 } else { 24.0 }),
            (_, true) => (38.0, 27.0),
            _ => (if wide { 31.0 } else { 34.0 }, if wide { 19.0 } else { 21.0 }),
        };
        let r = middle(r, side);
        let radius = match k.style {
            Style::Keys => 13.0,
            Style::Number | Style::Cells | Style::Line => 8.0,
            Style::Switch | Style::Fader | Style::Dots | Style::Ticket | Style::Metro => k.key_round,
            _ => side / 2.0,
        };
        // (their icons have the color of the device)
        let own = Skin { key_ink: if k.style == Style::Ruler && w.on { k.color } else { k.ink }, ..*k };
        let side = if *usable { side } else { 0.0 };
        if *usable {
            self.button_in(&own, (r.0, r.1, side, r.3), &button("minus", false), radius, ALL, false);
            self.button_in(&own, (r.0 + r.2 - side, r.1, side, r.3), &button("plus", true), radius, ALL, false);
        }
        if k.mono() {
            let at = (r.0 + side + 1.0, r.1 - 6.0, r.2 - 2.0 * side - 2.0, r.3 + 12.0);
            let size = [1.0, 0.94, 0.88, 0.82, 0.74].into_iter().map(|z| size * z).find(|z| self.wide_in(value, *z, weight, true) <= at.2).unwrap_or(size * 0.7);
            return self.written(at, value, size, weight, true, color, Align::Center);
        }
        self.tight((r.0 + side + 1.0, r.1 - 6.0, r.2 - 2.0 * side - 2.0, r.3 + 12.0), value, if *usable { size } else { size * 0.8 }, weight, color);
    }

    /// Back, play or pause, and on.
    fn play_in(&mut self, k: &Skin, w: &What, tile: Area, r: Area) {
        if k.style == Style::Split {
            let part = (r.2 - 2.0) / 3.3;
            let mut x = r.0;
            for (i, one) in w.play.iter().enumerate() {
                let wide = if i == 1 { part * 1.3 } else { part };
                let at = (x, r.1, wide, r.3);
                self.between(k, r, i, 3, at, false);
                self.button_in(k, at, &Key { chosen: one.chosen && one.act.is_some(), ..one.clone() }, k.round, corners(tile, at), false);
                x += wide + 1.0;
            }
            return;
        }
        let main = if w.t.size == Size::Row { 42.0 } else { 46.0 };
        let gap = ((r.2 - 76.0 - main) / 2.0).clamp(2.0, 24.0);
        let mut x = r.0 + (r.2 - 76.0 - main - 2.0 * gap) / 2.0;
        for (i, one) in w.play.iter().enumerate() {
            let side = if i == 1 { main } else { 38.0 };
            let at = (x, r.1 + (r.3 - side) / 2.0, side, side);
            let (back, ink) = match (i == 1 && one.act.is_some(), k.style) {
                (true, Style::Ruler) => (clear(k.ink, 0.0), k.color),
                (true, _) => k.chosen,
                (_, style) if is_apart(style) => (k.key, if one.act.is_some() { k.key_ink } else { mix(k.key_ink, k.key, 0.6) }),
                (_, Style::Ruler) if one.act.is_some() => (clear(k.ink, 0.0), k.color),
                _ => (clear(k.ink, 0.0), if one.act.is_some() { k.ink } else { mix(k.ink, k.back.unwrap_or(k.line), 0.6) }),
            };
            // (these stand out from the tile, and are a little smaller)
            let at = if is_apart(k.style) && i != 1 { (at.0 + 1.0, at.1 + 1.0, 36.0, 36.0) } else { at };
            let side = at.2;
            let radius = match k.style {
                Style::Number => 8.0,
                Style::Cells | Style::Line => 11.0,
                style if is_apart(style) => k.key_round,
                _ => side / 2.0,
            };
            if k.style == Style::Fader {
                self.key_in(k, at, back, radius, ALL, one.act.clone());
                self.icon(at.0, at.1, side, side, one.icon, if i == 1 { 27.0 } else { 23.0 }, ink);
                x += if i == 1 { main } else { 38.0 } + gap;
                continue;
            }
            self.pane(at, back, radius, ALL, one.act.clone());
            if i == 1 && k.style == Style::Ruler {
                self.put(at.0, at.1, side, side, Draw::Outline { color: k.color, radius: side / 2.0, width: 1.5 }, None);
            }
            self.icon(at.0, at.1, side, side, one.icon, if i == 1 { 28.0 } else { 24.0 }, ink);
            x += if i == 1 { main } else { 38.0 } + gap;
        }
    }

    fn option_gap(&self, k: &Skin) -> f32 {
        match k.style {
            Style::Split => self.hair(),
            Style::Ruler => 0.0,
            _ => 5.0,
        }
    }

    /// As many of the choices as there is room for in a row, the one that is chosen among them, each with its width.
    fn row_options(&self, k: &Skin, w: &What) -> Vec<(Key, f32)> {
        let more = if k.style == Style::Split { 20.0 } else { 17.0 };
        let wide = |o: &Key| (self.wide(&o.label, 11.5, 600) + more).clamp(if k.style == Style::Split { 50.0 } else { 40.0 }, 110.0);
        let gap = self.option_gap(k);
        let most = 206.0;
        let all: Vec<(Key, f32)> = w.options.iter().map(|o| (o.clone(), wide(o))).collect();
        let sum = |v: &[(Key, f32)]| v.iter().map(|o| o.1 + gap).sum::<f32>() - gap;
        if sum(&all) <= most {
            return all;
        }
        let rest = (key("", "chevron-down", false, Some(w.lists())), 30.0);
        let mut out: Vec<(Key, f32)> = vec![];
        let held = all.iter().find(|o| o.0.chosen).cloned();
        for o in all {
            let must = held.as_ref().filter(|h| !o.0.chosen && !out.iter().any(|x| x.0.chosen) && h.0.chosen).map_or(0.0, |h| h.1 + gap);
            if sum(&out) + gap + o.1 + must + gap + rest.1 <= most || out.is_empty() && must == 0.0 {
                out.push(o);
            } else if must > 0.0 {
                out.extend(held.clone());
                break;
            } else {
                break;
            }
        }
        out.push(rest);
        out
    }

    /// The choices of a list.
    fn options_in(&mut self, k: &Skin, w: &What, tile: Area, r: Area) {
        let split = k.style == Style::Split;
        if w.t.size == Size::Row {
            let all = self.row_options(k, w);
            let r = if split { r } else { middle(r, 32.0) };
            // (at the right end of what there is)
            let mut x = if split { r.0 } else { r.0 + (r.2 - all.iter().map(|o| o.1).sum::<f32>() - self.option_gap(k) * (all.len() as f32 - 1.0)).max(0.0) };
            let n = all.len();
            for (i, (o, wide)) in all.into_iter().enumerate() {
                let one = (x, r.1, if split && i + 1 == n { r.0 + r.2 - x } else { wide }, r.3);
                self.between(k, r, i, n, one, false);
                self.button_in(
                    k,
                    one,
                    &o,
                    if split { k.round } else { k.key_round.min(if k.style == Style::Rider { 16.0 } else { 10.0 }) },
                    if split { corners(tile, one) } else { ALL },
                    false,
                );
                x += wide + self.option_gap(k);
            }
            return;
        }
        let all = w.few_options();
        let (gap, high) = match k.style {
            Style::Split => (self.hair(), 1000.0),
            Style::Number => (4.0, 27.0),
            Style::Display => (4.0, 60.0),
            Style::Ruler => (6.0, 29.0),
            _ => (5.0, 30.0),
        };
        let rows = all.len().div_ceil(2).max(1);
        let down = if k.style == Style::Ruler { 0.0 } else { gap };
        let h = ((r.3 - down * (rows - 1) as f32) / rows as f32).min(high);
        let wide = (r.2 - gap) / 2.0;
        // (few of them stand in the middle)
        let top = r.1 + if split { 0.0 } else { (r.3 - rows as f32 * (h + down) + down) / 2.0 };
        for (i, o) in all.iter().enumerate() {
            let alone = i + 1 == all.len() && i % 2 == 0;
            let one = (r.0 + (i % 2) as f32 * (wide + gap), top + (i / 2) as f32 * (h + down), if alone { r.2 } else { wide }, h);
            if split {
                if i % 2 == 0 && !alone {
                    self.pane((one.0 + wide, one.1, gap, h), k.line, 0.0, ALL, None);
                }
                if i % 2 == 0 && i > 0 {
                    self.pane((r.0, one.1 - gap, r.2, gap), k.line, 0.0, ALL, None);
                }
            }
            self.button_in(k, one, o, if split { k.round } else { k.key_round.min(h / 2.0) }, if split { corners(tile, one) } else { ALL }, false);
        }
    }

    /// The last day of a sensor.
    fn curve_in(&mut self, k: &Skin, w: &What, r: Area) {
        let r = if k.style == Style::Split { (r.0 + 10.0, r.1 + 12.0, r.2 - 20.0, r.3 - 19.0) } else { r };
        match &w.t.graph {
            Some(g) if matches!(**g, Graph::Day { .. }) => {
                let h = (r.3 - 15.0).min(62.0);
                let y = r.1 + r.3 - 15.0 - h;
                self.put(r.0, y, r.2, h, Draw::Curve { graph: g.clone(), color: k.color, area: k.style != Style::Ruler }, None);
                self.aligned((r.0, r.1 + r.3 - 14.0, r.2, 15.0), "24 h Ago", 11.0, 400, k.dim, Align::Left);
                self.aligned((r.0, r.1 + r.3 - 14.0, r.2, 15.0), "Now", 11.0, 400, k.dim, Align::Right);
            }
            other => {
                let words = match other.as_deref() {
                    Some(Graph::Words(words)) => words,
                    _ => "The last 24 hours",
                };
                self.note(k, r, words);
            }
        }
    }

    /// Why there is nothing.
    fn note(&mut self, k: &Skin, r: Area, words: &str) {
        let f = font(11.5, 400, self.s);
        let lines = crate::app::text::wrap(words, f, self.px(r.2), 4);
        let top = r.1 + (r.3 - 15.0 * lines.len() as f32) / 2.0;
        for (i, l) in lines.iter().enumerate() {
            self.aligned((r.0, top + 15.0 * i as f32, r.2, 15.0), l, 11.5, 400, k.dim, Align::Center);
        }
    }

    /// The weather of the next days.
    fn days_in(&mut self, k: &Skin, w: &What, r: Area) {
        let wide = w.t.size == Size::Banner;
        let forecast = w.t.forecast.clone().unwrap_or_default();
        let days = forecast.coming();
        let n = days.len().min(if wide { 5 } else { 3 });
        if n == 0 {
            return self.note(k, r, if forecast.here { "There is no forecast from this service." } else { "Asking for the forecast" });
        }
        let split = k.style == Style::Split;
        let high = if wide { 74.0 } else { 58.0 };
        let top = if split { r.1 + (r.3 - high) / 2.0 } else { r.1 + r.3 - high };
        let each = r.2 / n as f32;
        for (i, (day, d)) in days.into_iter().take(n).enumerate() {
            let x = r.0 + i as f32 * each;
            if i > 0 && matches!(k.style, Style::Split | Style::Ruler) {
                let line = if split { (x, r.1, self.hair(), r.3) } else { (x, top, self.hair(), high) };
                self.pane(line, k.line, 0.0, ALL, None);
            }
            self.aligned((x, top, each, 16.0), &day.format("%a").to_string(), 12.0, 400, k.dim, Align::Center);
            self.icon(x, top + 16.0, each, 23.0, crate::app::weather::icon(&d.sky), 22.0, k.ink);
            self.aligned((x, top + 40.0, each, 18.0), &degrees(d.high), 13.5, 600, k.ink, Align::Center);
            if wide {
                self.aligned((x, top + 58.0, each, 16.0), &degrees(d.low), 12.0, 400, k.dim, Align::Center);
            }
        }
    }

    /// Large buttons that fill all of it.
    fn pads_in(&mut self, k: &Skin, w: &What, r: Area) {
        let n = w.pads.len();
        if w.t.size == Size::Row {
            for (i, x) in w.pads.iter().enumerate() {
                self.button_in(k, (r.0 + i as f32 * 45.0, r.1 + (r.3 - 52.0) / 2.0, 41.0, 52.0), x, 14.0, ALL, false);
            }
            return;
        }
        let gap = 7.0;
        // (an odd one at the top is as wide as two)
        let first = if n == 2 { 2 } else { n % 2 };
        let mut rows: Vec<&[Key]> = if n == 2 { vec![&w.pads[..1], &w.pads[1..]] } else { vec![] };
        if n != 2 {
            rows.extend((first > 0).then(|| &w.pads[..1]));
            rows.extend(w.pads[first..].chunks(2));
        }
        let h = (r.3 - gap * (rows.len() as f32 - 1.0)) / rows.len().max(1) as f32;
        for (i, row) in rows.into_iter().enumerate() {
            let wide = (r.2 - gap * (row.len() as f32 - 1.0)) / row.len() as f32;
            for (j, x) in row.iter().enumerate() {
                self.button_in(k, (r.0 + j as f32 * (wide + gap), r.1 + i as f32 * (h + gap), wide, h), x, 14.0, ALL, h >= 40.0);
            }
        }
    }

    /// What plays as a picture; without one the icon in its place.
    fn art(&mut self, k: &Skin, w: &What, tile: Area, r: Area) {
        let split = k.style == Style::Split;
        if k.style == Style::Ticket {
            return self.cover_part(k, w, tile);
        }
        let r = if split || k.style == Style::SideKeys || matches!(k.style, Style::Number | Style::Rail) && w.t.size == Size::Large { r } else { square(r, r.2) };
        let (radius, round) = match k.style {
            Style::Split | Style::SideKeys => (k.round, corners(tile, r)),
            Style::Ruler | Style::Line => (4.0, ALL),
            Style::Metro => (3.0, ALL),
            _ => (if w.t.size == Size::Banner { 12.0 } else { 9.0 }, ALL),
        };
        match &w.art {
            Some(art) => self.put(r.0, r.1, r.2, r.3, Draw::Picture { art: art.clone(), round, radius, shade: false }, w.tap.clone().filter(|_| split)),
            None => {
                let back = k.disc.unwrap_or(if k.style == Style::Display { k.track } else { k.key });
                self.pane(r, back, radius, round, None);
                let side = r.2.min(r.3);
                self.icon(r.0, r.1, r.2, r.3, &w.t.icon, if side > 100.0 { side * 0.42 } else { side * 0.55 }, k.icon);
            }
        }
    }

    /// The button for what the tile does not show.
    fn rest(&mut self, k: &Skin, w: &What, r: Area) {
        let Some((icon, color, act)) = &w.more else {
            // (a click anywhere on it opens the list)
            return self.icon(r.0, r.1, r.2, r.3, "chevron-down", 18.0, k.dim);
        };
        let split = k.style == Style::Split;
        let spot = square(r, 32.0);
        let back = if split || color.is_some() { clear(k.ink, 0.0) } else { k.key };
        if split {
            self.pane(r, back, 0.0, ALL, Some(act.clone()));
        } else if color.is_none() {
            self.key_in(k, spot, back, k.disc_round(spot.2), ALL, Some(act.clone()));
        } else {
            self.pane(spot, back, k.disc_round(spot.2), ALL, Some(act.clone()));
        }
        match color {
            Some(c) => {
                let dot = square(spot, spot.2 * 0.72);
                self.put(dot.0 - 1.5, dot.1 - 1.5, dot.2 + 3.0, dot.2 + 3.0, Draw::Dot { color: mix(k.back.unwrap_or(k.line), k.ink, 0.55) }, None);
                self.put(dot.0, dot.1, dot.2, dot.2, Draw::Dot { color: *c }, None);
            }
            None => self.icon(spot.0, spot.1, spot.2, spot.3, icon, spot.2 * 0.62, k.ink),
        }
    }

    /// How far a song or a button is.
    fn line(&mut self, k: &Skin, r: Area, done: u8) {
        self.pane(r, clear(k.ink, 0.22), r.3 / 2.0, ALL, None);
        self.pane((r.0, r.1, (r.2 * done.min(100) as f32 / 100.0).max(r.3), r.3), k.ink, r.3 / 2.0, ALL, None);
    }

    /// What a camera sees.
    fn camera(&mut self, _p: &Palette, now: &Now, k: &Skin, w: &What, tile: Area) {
        let (x, y, bw, h) = tile;
        let (large, small) = (matches!(w.t.size, Size::Large | Size::Banner), w.t.size == Size::Small);
        let split = k.style == Style::Split;
        self.pane(tile, DARK, k.round, ALL, w.tap.clone());
        let (below, round) = if k.style == Style::Metro { (self.roof(k, tile), [false, false, true, true]) } else { (tile, ALL) };
        match &w.art {
            Some(art) => self.put(below.0, below.1, below.2, below.3, Draw::Picture { art: art.clone(), round, radius: k.round, shade: w.name.is_some() && !split }, w.tap.clone()),
            None => self.icon(x, y, bw, h - 24.0, &w.icon, if large { 40.0 } else { 26.0 }, 0x9aa7ad),
        }
        if let Some((_, age)) = now.ages.iter().find(|a| a.0 == w.id && large) {
            self.badge(x + 10.0, below.1 + 10.0, age);
        }
        let Some((name, short)) = &w.name else { return };
        let (size, left) = if large { (13.5, 12.0) } else { (11.5, if small { 4.0 } else { 9.0 }) };
        let high = if small { 22.0 } else { 27.0 };
        let r = (x + left, y + h - high - if split || small { 0.0 } else { 3.0 }, bw - 2.0 * left, high);
        if split {
            let strip = (x, y + h - high, bw, high);
            self.pane(strip, k.key, k.round, [false, false, true, true], None);
        }
        let ink = if split { k.ink } else { WHITE };
        let line = Phrase { text: name.clone(), short: short.clone(), size, weight: 600, color: ink, two: false, mono: false };
        let line = self.settle(&[line], r.2, 0.0).remove(0);
        let align = if small || k.style == Style::Ambient { Align::Center } else { Align::Left };
        self.aligned(r, &line.text, line.size, 600, ink, align);
    }
}
