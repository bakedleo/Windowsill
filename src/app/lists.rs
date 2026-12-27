//! The small lists on the popup: every choice of a device, right at its tile, and the questions before
//! something risky.

use crate::app::cards;
use crate::app::look::{hues, look, Look};
use crate::app::panel::{Act, Draw, Maker, Question};
use crate::app::state::App;
use crate::app::text::{font, measure, wrap, Align};
use crate::app::theme::Palette;
use crate::app::tiles::{can, Mate};
use windowsill::core::appearance::mix;
use windowsill::core::card::{Card, ALL, POWER};
use windowsill::core::home::{amount, middle, speeds, TOGETHER};
use windowsill::core::pc::{self, is_own};
use windowsill::core::protocol::{Action, Device};

/// Which list is open.
#[derive(Debug, Clone, PartialEq)]
pub enum List {
    /// Everything a device can do.
    Device(String),
    /// The monitors for the card of a tile.
    Monitors(String),
    Pages,
    Power,
    /// Before something risky.
    Ask(String, Action),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Head(String),
    Pick {
        /// None: a check mark, if it is chosen.
        icon: Option<String>,
        text: String,
        on: bool,
        act: Act,
    },
    /// Buttons side by side.
    Keys(Vec<(String, bool, Act)>),
    Swatches(Vec<(u32, bool, Act)>),
    Bar {
        name: String,
        device: String,
        level: u8,
        low: u8,
    },
    /// Minus, the value, plus.
    Step {
        device: String,
        value: String,
    },
    Ask(Question),
}

/// What is in it, and the colors of what is chosen.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub which: List,
    pub rows: Vec<Row>,
    pub of: Option<(String, Device)>,
}

const LEAST: f32 = 150.0;
const EDGE: f32 = 6.0;

fn head(text: &str) -> Row {
    Row::Head(text.into())
}

fn act(id: &str, action: Action) -> Act {
    Act::Do { device: id.into(), action }
}

/// The modes of a device: buttons while they are few, else a line for each.
fn modes(id: &str, d: &Device, few: bool) -> Vec<Row> {
    let all = d.modes.iter().map(|m| (m.name.clone(), d.mode.as_ref() == Some(&m.id), act(id, Action::Mode(m.id.clone()))));
    if few && d.modes.len() <= 4 {
        return vec![Row::Keys(all.collect())];
    }
    all.map(|(text, on, act)| Row::Pick { icon: None, text, on, act }).collect()
}

fn levels(id: &str, all: Vec<(String, u8)>, now: Option<u8>, what: fn(u8) -> Action) -> Row {
    Row::Keys(all.into_iter().map(|(name, l)| (name, now.is_some_and(|n| n.abs_diff(l) <= 1), act(id, what(l)))).collect())
}

fn quarters() -> Vec<(String, u8)> {
    [25, 50, 75, 100].map(|v| (format!("{v}%"), v)).to_vec()
}

/// Every choice a device has. Empty: a click says it all.
/// `together`: the common volume of the speakers that play together.
pub fn of_device(id: &str, d: &Device, mates: &[Mate], together: Option<u8>) -> Vec<Row> {
    let mut out = vec![];
    let on = d.on == Some(true);
    let press = |all: &[(&str, &'static str)]| {
        let keys: Vec<_> = all.iter().filter(|k| can(d, k.1)).map(|(name, what)| (name.to_string(), d.state.as_deref() == Some(*what), act(id, Action::Press(what)))).collect();
        (!keys.is_empty()).then_some(Row::Keys(keys))
    };
    match d.kind.as_str() {
        "light" => {
            for (name, all) in ["White", "Color"].into_iter().zip(cards::colors(d)) {
                if !all.is_empty() {
                    out.push(head(name));
                    out.push(Row::Swatches(all.into_iter().map(|(c, a, chosen)| (c, chosen && on, act(id, a))).collect()));
                }
            }
            if d.can_dim {
                out.push(head("Brightness"));
                out.push(levels(id, quarters(), d.brightness.filter(|_| on), Action::Brightness));
            }
        }
        "fan" => {
            if can(d, "level") {
                let speeds = speeds(d);
                out.push(head("Speed"));
                out.push(levels(id, if speeds.is_empty() { quarters() } else { speeds }, d.level.filter(|_| on), Action::Level));
            }
            if !d.modes.is_empty() {
                out.push(head("Mode"));
                out.extend(modes(id, d, true));
            }
        }
        "cover" | "valve" => {
            out.extend(press(&[("Open", "open"), ("Stop", "stop"), ("Close", "close")]));
            if can(d, "level") && d.only_tilt().is_none() {
                out.push(head("Position"));
                out.push(levels(id, quarters(), d.level, Action::Level));
            }
            if let Some(t) = d.tilt.as_ref().filter(|t| t.set || !t.only) {
                out.push(head("Tilt"));
                out.push(levels(id, t.places(), if t.only { d.level } else { t.now }, if t.only { Action::Level } else { Action::Tilt }));
            }
        }
        "climate" | "humidifier" => {
            if let Some(t) = d.target {
                out.push(Row::Step { device: id.into(), value: amount(d, t) });
            }
            if !d.modes.is_empty() {
                out.push(head("Mode"));
                out.extend(modes(id, d, true));
            }
            for (name, all, now, what) in [("Fan", &d.fans, &d.fan, Action::Fan as fn(String) -> Action), ("Preset", &d.presets, &d.preset, Action::Preset)] {
                if all.is_empty() {
                    continue;
                }
                out.push(head(name));
                let all = all.iter().map(|m| (m.name.clone(), now.as_ref() == Some(&m.id), act(id, what(m.id.clone()))));
                if all.len() <= 4 {
                    out.push(Row::Keys(all.collect()));
                } else {
                    out.extend(all.map(|(text, on, act)| Row::Pick { icon: None, text, on, act }));
                }
            }
        }
        "media_player" => {
            if let Some(level) = d.level.filter(|_| can(d, "level")) {
                let playing: Vec<&Mate> = mates.iter().filter(|m| m.on && m.level.is_some()).collect();
                out.push(head("Volume"));
                out.extend(together.map(|level| Row::Bar { name: "All Together".into(), device: format!("{TOGETHER}{id}"), level, low: 0 }));
                out.push(Row::Bar { name: d.name.clone(), device: id.into(), level, low: 0 });
                out.extend(playing.into_iter().map(|m| Row::Bar { name: m.name.clone(), device: m.id.clone(), level: m.level.unwrap_or(0), low: 0 }));
            }
            if can(d, "mute") {
                let muted = d.muted == Some(true);
                out.push(Row::Keys(vec![(if muted { "Unmute" } else { "Mute" }.into(), muted, act(id, Action::Mute(!muted)))]));
            }
            if !mates.is_empty() {
                out.push(head("Play On"));
                out.extend(mates.iter().map(|m| Row::Pick { icon: None, text: m.name.clone(), on: m.on, act: act(id, Action::Group(m.id.clone(), !m.on)) }));
            }
            if d.modes.len() > 1 {
                out.push(head("Source"));
                out.extend(modes(id, d, false));
            }
        }
        "volume" => {
            let muted = d.muted == Some(true);
            out.push(levels(id, quarters(), d.level.filter(|_| !muted), Action::Level));
            out.push(Row::Keys(vec![(if muted { "Unmute" } else { "Mute" }.into(), muted, act(id, Action::Mute(!muted)))]));
        }
        "lock" => {
            let now = d.state.as_deref().unwrap_or("");
            let keys = [("Lock", "lock", "locked"), ("Unlock", "unlock", "unlocked"), ("Open", "open", "open")];
            let keys = keys.into_iter().filter(|k| k.1 != "open" || can(d, "open"));
            out.push(Row::Keys(keys.map(|(name, what, is)| (name.into(), now == is, act(id, Action::Press(what)))).collect()));
        }
        "vacuum" => out.extend(press(&[("Start", "start"), ("Pause", "pause"), ("Stop", "stop"), ("Dock", "dock")])),
        "select" | "input_select" => out.extend(modes(id, d, false)),
        "number" | "input_number" => {
            if let Some(t) = d.target {
                out.push(Row::Step { device: id.into(), value: amount(d, t) });
            }
            if let Some((min, max)) = d.min.zip(d.max).filter(|_| is_own(id)) {
                let usual = pc::usual(id).unwrap_or(min);
                let keys = [("25%", min + (max - min) * 0.25), ("Default", usual), ("75%", min + (max - min) * 0.75)];
                let near = |v: f64| d.target.is_some_and(|t| (t - v).abs() < (max - min) / 200.0);
                out.push(Row::Keys(keys.iter().map(|(name, v)| (name.to_string(), near(*v), act(id, Action::Target((v * 100.0).round() / 100.0)))).collect()));
            }
        }
        _ => {}
    }
    out
}

impl App {
    /// The open list as it is now. None: there is nothing (more) to choose.
    pub(super) fn shown_list(&self) -> Option<Shown> {
        let which = self.list.clone()?;
        let mut of = None;
        let rows = match &which {
            List::Device(id) => {
                let d = self.device(id).filter(|d| d.available)?;
                let rows = match id.as_str() {
                    // (both are chosen in one place)
                    "pc:output" | "pc:input" => [("", if id == "pc:output" { "Output" } else { "Microphone" }), ("_calls", "For Calls")]
                        .into_iter()
                        .filter_map(|(end, name)| Some((name, format!("{id}{end}"))).and_then(|(n, id)| Some((n, self.device(&id)?, id))))
                        .flat_map(|(name, d, id)| [head(name)].into_iter().chain(modes(&id, &d, false)).collect::<Vec<_>>())
                        .collect(),
                    _ => {
                        let all = self.volumes(id);
                        of_device(id, &d, &self.mates(id).unwrap_or_default(), (all.len() > 1).then(|| middle(&all)))
                    }
                };
                of = Some((id.clone(), d));
                rows
            }
            List::Monitors(tile) => {
                let Card::Picture(p) = self.settings.popup.tile(tile)?.card.as_ref()? else { return None };
                let now = p.now_monitor(self.facts.as_deref());
                let screens = self.facts.as_ref().map_or(&[][..], |f| &f.screens);
                let all = screens.iter().map(|s| (s.id.as_str(), s.name.as_str())).chain([(ALL, "All Monitors")]);
                all.map(|(id, name)| Row::Pick { icon: None, text: name.into(), on: id == now, act: Act::Monitor { tile: tile.clone(), id: id.into() } }).collect()
            }
            List::Pages => (0..self.settings.popup.pages.len()).map(|i| Row::Pick { icon: None, text: self.page_title(i), on: i == self.page, act: Act::Flip(i) }).collect(),
            List::Power => {
                let line = |id: &str, d: Device| Row::Pick { icon: d.icon.clone(), text: d.name, on: false, act: act(id, Action::Press("run")) };
                let mut rows: Vec<Row> = POWER.iter().take(5).filter_map(|p| Some((format!("pc:{}", p.0), p)).and_then(|(id, _)| Some(line(&id, self.device(&id)?)))).collect();
                rows.push(head("Windowsill"));
                rows.push(Row::Pick { icon: Some("close".into()), text: "Quit Windowsill".into(), on: false, act: Act::Quit });
                rows
            }
            List::Ask(id, action) => vec![Row::Ask(self.question(id, action)?)],
        };
        (!rows.is_empty()).then_some(Shown { which, rows, of })
    }

    /// Whether the list stays open after this was chosen in it.
    pub(super) fn list_stays(&self, a: &Act) -> bool {
        let Some(List::Device(of)) = &self.list else { return false };
        let kind = self.device(of).map(|d| d.kind).unwrap_or_default();
        match a {
            Act::Step { device, .. } => device == of,
            // (the speakers that play along have their volume in it, too)
            Act::Slide { .. } => kind == "media_player",
            Act::Do { device, action } if device.starts_with(of.as_str()) => match action {
                Action::Mode(_) => matches!(kind.as_str(), "climate" | "fan" | "humidifier") || matches!(of.as_str(), "pc:output" | "pc:input"),
                Action::Press(_) | Action::On | Action::Off => false,
                _ => true,
            },
            _ => false,
        }
    }
}

impl Maker {
    /// Lays out a list with its corner at 0, 0. Returns its width and height.
    pub fn list(&mut self, p: &Palette, all: &Shown, most: f32) -> (f32, f32) {
        let s = self.s;
        let wide = |t: &str, size: f32, weight: u16| measure(t, font(size, weight, s)) as f32 / s;
        let key = |t: &str| (wide(t, 13.0, 600) + 24.0).max(44.0);
        let need = |r: &Row| match r {
            Row::Head(t) => wide(t, 12.0, 600) + 20.0,
            Row::Pick { text, .. } => wide(text, 13.5, 400) + 52.0,
            Row::Keys(k) => k.iter().map(|k| key(&k.0)).fold(0.0, f32::max) * k.len() as f32 + 6.0 * (k.len().max(1) - 1) as f32,
            Row::Swatches(c) => c.len() as f32 * 40.0,
            Row::Bar { .. } => 230.0,
            Row::Step { .. } => 170.0,
            Row::Ask(q) => wide(&q.text, 14.5, 600).max(wide(&q.more, 12.5, 400)).max(190.0) + 16.0,
        };
        let inner = all.rows.iter().map(need).fold(LEAST, f32::max).min(most - 2.0 * EDGE);
        let l: Look = match &all.of {
            Some((id, d)) => look(p, hues(p, id, d), false, true),
            None => look(p, (p.accent, mix(p.accent, 0x000000, 0.2)), false, true),
        };
        let back = back(p);
        let mut y = EDGE;
        for r in &all.rows {
            match r {
                Row::Head(t) => {
                    self.text(EDGE + 10.0, y + 4.0, inner - 16.0, 20.0, t, 12.0, 600, p.text_dim);
                    y += 26.0;
                }
                Row::Pick { icon, text, on, act } => {
                    self.put(EDGE, y, inner, 34.0, Draw::Box { color: back, border: None, radius: 9.0, hot: Some(mix(back, p.text, 0.1)) }, Some(act.clone()));
                    if let Some(icon) = icon.as_deref().or(on.then_some("check")) {
                        self.icon(EDGE + 8.0, y, 18.0, 34.0, icon, 18.0, if icon == "check" { l.icon } else { p.text });
                    }
                    self.text(EDGE + 36.0, y, inner - 44.0, 34.0, text, 13.5, 400, p.text);
                    y += 34.0;
                }
                Row::Keys(keys) => {
                    let least = keys.iter().map(|k| key(&k.0)).fold(0.0, f32::max);
                    let per = (((inner + 6.0) / (least + 6.0)) as usize).clamp(1, keys.len().max(1));
                    let w = (inner - 6.0 * (per - 1) as f32) / per as f32;
                    for (i, (name, on, act)) in keys.iter().enumerate() {
                        let (x, at) = (EDGE + (i % per) as f32 * (w + 6.0), y + 3.0 + (i / per) as f32 * 40.0);
                        self.key(&l, x, at, w, 34.0, name, 13.0, *on, act.clone());
                    }
                    y += keys.len().div_ceil(per) as f32 * 40.0 + 2.0;
                }
                Row::Swatches(all) => {
                    for (i, (color, chosen, act)) in all.iter().enumerate() {
                        self.put(EDGE + i as f32 * 40.0, y, 40.0, 38.0, Draw::Swatch { color: *color, chosen: *chosen }, Some(act.clone()));
                    }
                    y += 42.0;
                }
                Row::Bar { name, device, level, low } => {
                    self.bar(p, &l, (EDGE, y + 2.0, inner, 36.0), name, &format!("{level}%"), device, (*level, *low), hues_of(p, all));
                    y += 42.0;
                }
                Row::Step { device, value } => {
                    self.big_stepper(&l, device, EDGE + 4.0, y + 4.0, inner - 8.0, 36.0, 20.0, value);
                    y += 46.0;
                }
                Row::Ask(q) => {
                    for t in wrap(&q.text, font(14.5, 600, s), self.px(inner - 16.0), 3) {
                        self.text(EDGE + 8.0, y + 4.0, inner - 12.0, 21.0, &t, 14.5, 600, p.text);
                        y += 21.0;
                    }
                    if !q.more.is_empty() {
                        for t in wrap(&q.more, font(12.5, 400, s), self.px(inner - 16.0), 3) {
                            self.text(EDGE + 8.0, y + 5.0, inner - 12.0, 18.0, &t, 12.5, 400, p.text_dim);
                            y += 18.0;
                        }
                    }
                    y += 10.0;
                    let w = (inner - 6.0) / 2.0;
                    self.key(&l, EDGE, y, w, 36.0, "Cancel", 13.0, false, Act::NotNow);
                    self.key(&l, EDGE + 6.0 + w, y, w, 36.0, &q.yes, 13.0, true, Act::Yes);
                    y += 38.0;
                }
            }
        }
        (inner + 2.0 * EDGE, y + EDGE)
    }

    /// A slider with its name and its value on it.
    #[allow(clippy::too_many_arguments)]
    pub fn bar(&mut self, p: &Palette, l: &Look, (x, y, w, h): (f32, f32, f32, f32), name: &str, value: &str, device: &str, (level, low): (u8, u8), hue: (u32, u32)) {
        let full = look(p, hue, true, true);
        let slide = Act::Slide { device: device.into(), level, done: true };
        // (on a tile that has the same color it has to stand out)
        let fill = if l.back == full.back { mix(full.back, l.disc, 0.45) } else { full.back };
        self.put(x, y, w, h, Draw::Level { across: true, level, low, middle: None, steps: 0, back: l.key, fill, radius: 11.0 }, Some(slide));
        let words = self.els.len();
        let f = font(12.5, 600, self.s);
        let room = measure(value, f) as f32 / self.s + 4.0;
        self.text(x + 11.0, y, w - 26.0 - room, h, name, 12.5, 600, l.text);
        self.put(x + w - 11.0 - room, y, room, h, Draw::Text { text: value.into(), font: f, color: l.text, align: Align::Right }, None);
        self.els[words..].iter_mut().for_each(|e| e.over = Some(full.text));
    }
}

fn hues_of(p: &Palette, all: &Shown) -> (u32, u32) {
    all.of.as_ref().map_or((p.accent, p.accent), |(id, d)| hues(p, id, d))
}

/// What a list stands on.
pub fn back(p: &Palette) -> u32 {
    mix(p.card, if p.dark { 0xffffff } else { 0x000000 }, 0.03)
}
