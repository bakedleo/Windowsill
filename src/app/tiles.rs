//! The tiles of the popup, and the page of one device.

use crate::app::cards::{self, Face};
use crate::app::graph::Graph;
use crate::app::lists::List;
use crate::app::look::{hues, in_its_color, look, Light, Look, ICON, INK};
use crate::app::paint::ALL;
use crate::app::panel::{Act, Draw, Maker};
use crate::app::pctiles::CardView;
use crate::app::pictures::Art;
use crate::app::text::{font, measure, Align};
use crate::app::theme::Palette;
use crate::app::weather;
use std::sync::Arc;
use windows::Win32::Foundation::RECT;
use windowsill::core::appearance::{clear, mix};
use windowsill::core::glyph;
use windowsill::core::home::{number, reading, with_unit, word};
use windowsill::core::pc::is_own;
use windowsill::core::protocol::{Action, Device};
use windowsill::core::tiles::{self, Size, Style};

pub const LEFT: f32 = 14.0;
pub const GAP: f32 = 10.0;
pub const CELL: f32 = 76.0;
const ROUND: f32 = 18.0;
/// Behind the picture of a camera.
const DARK: u32 = 0x1a2328;
/// Around what is on a large tile.
const EDGE: f32 = 12.0;
/// Between its buttons.
const SPACE: f32 = 6.0;
/// Above the first row.
pub const TOP: f32 = 4.0;

/// Width of the popup, and height of its tiles.
pub fn grid_size(columns: usize, rows: usize) -> (f32, f32) {
    (2.0 * LEFT + side(columns), TOP + side(rows))
}

fn side(cells: usize) -> f32 {
    cells as f32 * (CELL + GAP) - GAP
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileView {
    /// The tile, and the device on it. (On a card there are several.)
    pub key: String,
    pub id: String,
    pub size: Size,
    pub cells: (usize, usize),
    /// Column and row.
    pub at: (usize, usize),
    pub name: String,
    /// The user calls it that.
    pub own: bool,
    pub show_icon: bool,
    pub show_name: bool,
    /// The monitor it is about.
    pub tail: Option<String>,
    /// The same without the name of its room.
    pub short: String,
    pub icon: String,
    /// The user picked the icon.
    pub picked: bool,
    /// None: not known yet, or no longer shared.
    pub device: Option<Device>,
    pub card: Option<CardView>,
    pub style: Style,
    /// On a large sensor.
    pub graph: Option<Arc<Graph>>,
    /// On large weather.
    pub forecast: Option<Arc<weather::Forecast>>,
}

/// What every tile needs to know.
pub struct Now<'a> {
    pub online: bool,
    pub ran: Option<&'a str>,
    pub art: &'a [(String, Arc<Art>)],
    /// How old the pictures of cameras are.
    pub ages: &'a [(String, String)],
    pub mates: &'a [(String, Vec<Mate>)],
    /// How far the songs are, and how long.
    pub songs: &'a [(String, (u32, u32))],
}

/// A speaker that can play with another one.
#[derive(Debug, Clone, PartialEq)]
pub struct Mate {
    pub id: String,
    pub name: String,
    /// It does.
    pub on: bool,
    pub level: Option<u8>,
}

impl Now<'_> {
    pub fn mates(&self, id: &str) -> &[Mate] {
        self.mates.iter().find(|m| m.0 == id).map_or(&[], |m| &m.1)
    }

    /// "Living room", or "Living room + 1" while another one plays along.
    pub fn together(&self, id: &str, name: &str) -> String {
        match self.mates(id).iter().filter(|m| m.on).count() {
            0 => name.into(),
            n => format!("{name} + {n}"),
        }
    }

    pub fn reaches(&self, id: &str) -> bool {
        self.online || is_own(id)
    }
}

pub fn can(d: &Device, what: &str) -> bool {
    d.can.iter().any(|c| c == what)
}

/// A click on a tile: on or off, open or close, play or pause. None: there is nothing to do.
pub fn click(id: &str, d: &Device) -> Option<Act> {
    let run = |name: &'static str| Some(Act::Do { device: id.into(), action: Action::Press(name) });
    let list = Some(Act::List(List::Device(id.into())));
    let state = d.state.as_deref().unwrap_or("");
    if cards::is_chip(d) {
        return run("run");
    }
    match d.kind.as_str() {
        "camera" => return Some(Act::Camera(id.into())),
        _ if has_page(d) => return Some(Act::Open { device: id.into() }),
        "select" | "input_select" | "number" | "input_number" | "climate" => return list,
        "media_player" if matches!(state, "playing" | "buffering") && can(d, "pause") => return run("pause"),
        "media_player" if state == "paused" && can(d, "play") => return run("play"),
        "lock" if matches!(state, "locked" | "locking") => return run("unlock"),
        "volume" => return Some(Act::Do { device: id.into(), action: Action::Mute(d.muted != Some(true)) }),
        "lock" if !state.is_empty() => return run("lock"),
        "cover" | "valve" => {
            return match state {
                "closed" | "closing" if can(d, "open") => run("open"),
                "open" | "opening" if can(d, "close") => run("close"),
                _ => list,
            }
        }
        "vacuum" if state == "cleaning" && can(d, "pause") => return run("pause"),
        "vacuum" if state == "cleaning" && can(d, "stop") => return run("stop"),
        "vacuum" if can(d, "start") => return run("start"),
        "sensor" | "binary_sensor" | "event" => return None,
        _ => {}
    }
    cards::switch(d).map(|on| Act::Do { device: id.into(), action: if on { Action::Off } else { Action::On } }).or(list)
}

/// There is more to see of it than fits on a tile: the last day, the forecast, the steps.
pub fn has_page(d: &Device) -> bool {
    matches!(d.kind.as_str(), "sensor" | "weather" | cards::MACRO)
}

/// The speeds of a fan, if there are only a few of them. 0: any level will do.
pub fn few(d: &Device) -> u32 {
    d.steps.filter(|n| d.kind == "fan" && (2..=6).contains(n)).unwrap_or(0)
}

/// The button of a tile for what a click does not do: its icon or color, and what it does.
pub type More = (&'static str, Option<u32>, Act);

pub fn more(id: &str, d: &Device, now: &Now) -> Option<More> {
    let list = |icon| Some((icon, None, Act::List(List::Device(id.into()))));
    match d.kind.as_str() {
        "light" if d.can_color || d.can_temp => Some(("", Some(cards::color_now(d)), Act::List(List::Device(id.into())))),
        "fan" if !d.modes.is_empty() => list("chevron-down"),
        "climate" | "humidifier" if !d.modes.is_empty() || d.target.is_some() => list("chevron-down"),
        "media_player" if can(d, "level") || d.modes.len() > 1 || !now.mates(id).is_empty() => list("speaker-multiple"),
        "cover" | "valve" if can(d, "stop") && matches!(d.state.as_deref(), Some("opening" | "closing")) => {
            Some(("stop", None, Act::Do { device: id.into(), action: Action::Press("stop") }))
        }
        _ => None,
    }
}

/// The state in few words.
pub fn brief(d: &Device) -> String {
    let on = d.on == Some(true);
    match d.kind.as_str() {
        _ if !d.available => "Not available".into(),
        "light" if on && d.can_dim => format!("{}%", d.brightness.unwrap_or(100)),
        "fan" if on && can(d, "level") => {
            let level = d.level.unwrap_or(0);
            // (none: it is about to stop)
            if level == 0 {
                return "Off".into();
            }
            cards::speeds(d).into_iter().find(|s| s.1.abs_diff(level) <= 1).map(|s| s.0).unwrap_or_else(|| format!("{level}%"))
        }
        "media_player" => d.title.clone().unwrap_or_else(|| word(d)),
        "cover" | "valve" if d.state.as_deref() == Some("open") && d.only_tilt().is_none() => match d.level {
            Some(l) if l < 100 => format!("Open {l}%"),
            _ => word(d),
        },
        "scene" | "script" | "button" | "input_button" => match d.kind.as_str() {
            "scene" => "Scene".into(),
            "script" => "Script".into(),
            _ => "Button".into(),
        },
        cards::MACRO => word(d),
        "weather" => weather::now(d).unwrap_or_else(|| word(d)),
        "climate" => match d.current {
            Some(c) => format!("{}, {}", word(d), with_unit(&number(c), d.unit.as_deref())),
            None => word(d),
        },
        _ => cards::sub(d),
    }
}

/// The song, and who plays it.
pub fn song(d: &Device) -> (Option<String>, Option<String>) {
    match (&d.song, &d.title) {
        (Some(s), _) => (Some(s.clone()), d.by.clone()),
        (None, t) => (t.clone(), None),
    }
}

/// What sort of device it is, in the list to choose from.
pub fn kind_name(d: &Device) -> &'static str {
    match d.kind.as_str() {
        "light" => "Light",
        "switch" | "input_boolean" => "Switch",
        "fan" => "Fan",
        "climate" => "Thermostat",
        "humidifier" => "Humidifier",
        "media_player" => "Media Player",
        "cover" => "Cover",
        "valve" => "Valve",
        "lock" => "Lock",
        "vacuum" => "Vacuum",
        "scene" => "Scene",
        "script" => "Script",
        "button" | "input_button" | cards::MACRO => "Button",
        "select" | "input_select" => "Choice",
        "number" | "input_number" => "Number",
        "volume" => "Slider",
        "sensor" | "binary_sensor" => "Sensor",
        "camera" => "Camera",
        "weather" => "Weather",
        "event" => "Event",
        _ => "Device",
    }
}

/// True for what is on, open, at work, or needs a look.
pub fn is_active(d: &Device) -> bool {
    match (d.kind.as_str(), d.state.as_deref().unwrap_or("")) {
        _ if d.on == Some(true) => true,
        ("binary_sensor", s) => s == "on",
        ("cover" | "valve", s) => matches!(s, "open" | "opening"),
        // (one that says what it does is only lit while it heats or cools)
        ("climate", s) => match d.action.as_deref() {
            Some(a) => !matches!(a, "idle" | "off"),
            None => !matches!(s, "off" | ""),
        },
        ("vacuum", s) => s == "cleaning",
        ("lock", s) => matches!(s, "unlocked" | "open" | "jammed"),
        _ => false,
    }
}

/// The faint light behind the tiles that are on. `top`: where the page begins.
pub fn lights(p: &Palette, online: bool, all: &[TileView], top: f32) -> Vec<Light> {
    let lit = all.iter().filter(|t| t.style == Style::Classic).filter_map(|t| {
        let d = t.device.as_ref().filter(|_| online || is_own(&t.id))?;
        let (w, h) = t.cells;
        let at = |cell: usize, n: usize| cell as f32 * (CELL + GAP) + side(n) / 2.0;
        crate::app::look::light(p, &t.id, d, LEFT + at(t.at.0, w), top + TOP + at(t.at.1, h), w * h == 1)
    });
    lit.take(12).collect()
}

/// The names of the tiles that do not show them, and where they are on the page.
pub fn tips(all: &[TileView], s: f32) -> Vec<(RECT, String)> {
    let px = |v: f32| (v * s).round() as i32;
    let hidden = all.iter().filter(|t| !t.show_name && t.card.is_none());
    let place = |t: &TileView| {
        let (x, y) = (LEFT + t.at.0 as f32 * (CELL + GAP), TOP + t.at.1 as f32 * (CELL + GAP));
        RECT { left: px(x), top: px(y), right: px(x + side(t.cells.0)), bottom: px(y + side(t.cells.1)) }
    };
    hidden.map(|t| (place(t), t.name.clone())).collect()
}

impl Maker {
    pub fn centered(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, size: f32, weight: u16, color: u32) {
        let f = font(size, weight, self.s);
        self.put(x, y, w, h, Draw::Text { text: text.into(), font: f, color, align: Align::Center }, None);
    }

    /// `text` on one line, or on two when it is too long for one.
    pub fn lines(&self, text: &str, size: f32, weight: u16, w: f32) -> Vec<String> {
        let f = font(size, weight, self.s);
        let fits = |t: &str| measure(t, f) as f32 / self.s <= w;
        if fits(text) {
            return vec![text.into()];
        }
        match text.match_indices(' ').map(|(i, _)| i).rfind(|i| fits(&text[..*i])) {
            Some(i) => vec![text[..i].into(), text[i + 1..].into()],
            None => vec![text.into()],
        }
    }

    /// A round button with an icon.
    #[allow(clippy::too_many_arguments)]
    pub fn disc(&mut self, x: f32, y: f32, side: f32, back: u32, icon: &str, size: f32, color: u32, act: Option<Act>) {
        self.put(x, y, side, side, Draw::Tile { color: back, radius: side / 2.0, raised: false, glow: None }, act);
        self.icon(x, y, side, side, icon, size, color);
    }

    /// A button on a tile.
    #[allow(clippy::too_many_arguments)]
    pub fn key(&mut self, l: &Look, x: f32, y: f32, w: f32, h: f32, label: &str, size: f32, chosen: bool, act: Act) {
        let (back, text) = if chosen { l.chosen } else { (l.key, l.text) };
        self.put(x, y, w, h, Draw::Tile { color: back, radius: 10.0, raised: true, glow: None }, Some(act));
        self.centered(x + 1.0, y, w - 2.0, h, label, size, 600, text);
    }

    /// The tiles of a page, from the top of the body on.
    pub fn grid(&mut self, p: &Palette, now: &Now, all: &[TileView]) {
        for (i, t) in all.iter().enumerate() {
            self.tile = Some(i);
            let (c, r) = t.at;
            self.one(p, now, t, (LEFT + c as f32 * (CELL + GAP), TOP + r as f32 * (CELL + GAP)));
        }
        self.tile = None;
    }

    /// One tile with its corner at `x`, `y`.
    pub fn one(&mut self, p: &Palette, now: &Now, t: &TileView, (x, y): (f32, f32)) {
        let (w, h) = (side(t.cells.0), side(t.cells.1));
        let id = t.id.as_str();
        // (the sizes that came with the styles are drawn there too)
        let kind = t.device.as_ref().map_or("", |d| d.kind.as_str());
        if t.style != Style::Classic || matches!(t.size, Size::Large | Size::Banner) && matches!(kind, "sensor" | "weather" | "select" | "input_select") {
            return self.styled(p, now, t, (x, y, w, h));
        }
        let plain = |l: &Look| Draw::Tile { color: l.back, radius: ROUND, raised: true, glow: l.glow };
        if let Some(c) = &t.card {
            let l = look(p, (p.accent, mix(p.accent, 0x000000, 0.2)), false, true);
            self.put(x, y, w, h, plain(&l), None);
            return self.pc_card(p, &l, t, c, (x, y, w, h));
        }
        let Some(d) = &t.device else {
            let l = look(p, (0, 0), false, false);
            self.put(x, y, w, h, plain(&l), None);
            let icon = glyph::known(Some(&t.icon), "help-circle-outline").to_string();
            if t.size == Size::Small || t.size == Size::Tall {
                self.icon(x, y + h - CELL + 9.0, w, 28.0, &icon, 25.0, p.text_faint);
                self.label(x, y + h - 36.0, w, &t.short, p.text_faint);
            } else {
                self.disc(x + 10.0, y + 18.0, 40.0, l.disc, &icon, 40.0 * ICON, p.text_faint, None);
                self.words((x + 58.0, y, w - 66.0, CELL), Some(&t.name), if now.online { "Not shared" } else { "Waiting" }, (p.text_faint, p.text_faint));
            }
            return;
        };
        let usable = d.available && now.reaches(id);
        let ran = now.ran == Some(id);
        // (a button of the user's own always has its color)
        let own = d.kind == cards::MACRO;
        let active = usable && (is_active(d) || ran || own);
        let hue = hues(p, id, d);
        let l = look(p, hue, active, usable);
        let tap = click(id, d).filter(|a| usable || matches!(a, Act::Open { .. }));
        let level = tiles::level(d);
        let icon = match d.kind.as_str() {
            "media_player" if t.size == Size::Tall && !t.picked => if d.muted == Some(true) { "volume-off" } else { "volume-high" }.to_string(),
            _ => t.icon.clone(),
        };
        let art = now.art.iter().find(|a| a.0 == id && usable).map(|a| a.1.clone());
        let more = usable.then(|| more(id, d, now)).flatten();
        let name = t.show_name.then_some(t.name.as_str());
        let state = match &t.tail {
            Some(tail) if usable => format!("{tail}, {}", brief(d)),
            _ if ran => "Done".to_string(),
            _ if cards::is_chip(d) && !own && usable => String::new(),
            _ => brief(d),
        };
        match t.size {
            Size::Wide | Size::Large | Size::Banner if d.kind == "camera" => {
                let wide = t.size != Size::Wide;
                self.put(x, y, w, h, Draw::Tile { color: DARK, radius: ROUND, raised: true, glow: None }, tap.clone());
                match art {
                    Some(art) => self.put(x, y, w, h, Draw::Picture { art, round: ALL, radius: ROUND, shade: t.show_name }, tap),
                    None => self.icon(x, y, w, h - 24.0, &icon, if wide { 40.0 } else { 26.0 }, 0x9aa7ad),
                }
                if let Some((_, age)) = now.ages.iter().find(|a| a.0 == id && usable && wide) {
                    self.badge(x + 10.0, y + 10.0, age);
                }
                let name = match (usable || d.available, name) {
                    (true, name) => name.unwrap_or("").to_string(),
                    (false, _) => format!("{}: not available", t.name),
                };
                let (left, size) = if wide { (14.0, 14.0) } else { (10.0, 12.0) };
                self.text(x + left, y + h - if wide { 31.0 } else { 25.0 }, w - 2.0 * left, 20.0, &name, size, 600, 0xffffff);
            }
            Size::Small => {
                self.put(x, y, w, h, plain(&l), tap);
                let state = match d.kind.as_str() {
                    _ if !usable && !d.available => "Not available".to_string(),
                    _ if !usable => String::new(),
                    _ if ran => state,
                    "climate" => d.target.or(d.current).map(|c| with_unit(&number(c), d.unit.as_deref())).unwrap_or_else(|| word(d)),
                    _ if own && d.on == Some(true) => format!("{} of {}", d.modes.iter().filter(|m| m.id != "open").count(), d.modes.len()),
                    "camera" => String::new(),
                    _ if own || cards::is_chip(d) => String::new(),
                    _ => brief(d),
                };
                self.small(&l, t, (x, y, w), &icon, &state);
            }
            Size::Tall => {
                // (one that is not available may not say that it has a level)
                let usable = usable && level.is_some();
                let (level, low) = level.unwrap_or((0, 0));
                let shown = if usable { level } else { 0 };
                let middle = tiles::middle(d).filter(|_| usable);
                let rest = look(p, hue, false, usable);
                let fill = look(p, hue, true, true).back;
                self.put(x, y, w, h, plain(&rest), tap.clone());
                self.put(
                    x,
                    y,
                    w,
                    h,
                    Draw::Level { across: false, level: shown, low, middle, steps: few(d), back: rest.back, fill, radius: ROUND },
                    usable.then(|| Act::Slide { device: id.into(), level, done: true }),
                );
                self.marks(d, &rest, (x, y, w, h), false);
                // what the slider has reached is a deep color
                let open = middle.is_some_and(|m| shown.abs_diff(m) < 25);
                let over = |from_bottom: f32| {
                    if if middle.is_some() { open } else { shown as f32 / 100.0 * h > from_bottom } {
                        0xffffff
                    } else if usable {
                        p.text
                    } else {
                        p.text_faint
                    }
                };
                if t.show_icon {
                    let up = if t.show_name { 68.0 } else { 46.0 };
                    self.icon(x, y + h - up, w, 28.0, &icon, 25.0, over(up - 14.0));
                    self.zone((x, y, w, h), (x + (w - 28.0) / 2.0, y + h - up, 28.0, 28.0), ROUND, tap.clone());
                }
                if t.show_name {
                    self.label(x, y + h - 36.0, w, &t.short, over(24.0));
                    if !t.show_icon {
                        self.zone((x, y, w, h), (x + 8.0, y + h - 36.0, w - 16.0, 30.0), ROUND, tap.clone());
                    }
                }
                if let Some(m) = &more {
                    self.more(&l, m, x + (w - 32.0) / 2.0, y + 9.0, 32.0);
                }
            }
            Size::Banner => {
                self.put(x, y, w, h, plain(&l), tap);
                let left = if t.show_icon { 164.0 } else { 16.0 };
                if t.show_icon {
                    self.cover(&l, art, &icon, (x + 12.0, y + 12.0), 138.0, 12.0);
                }
                let (tx, tw) = (x + left, w - left - 12.0);
                let lines = self.plays(d, usable, &now.together(id, &t.name), t.show_name);
                let right = if more.is_some() { 40.0 } else { 0.0 };
                self.text(tx, y + 16.0, tw - right, 22.0, &lines[0], 16.0, 600, l.text);
                self.text(tx, y + 40.0, tw - right, 18.0, &lines[1], 13.0, 400, l.dim);
                self.text(tx, y + 60.0, tw, 17.0, &lines[2], 12.0, 400, l.dim);
                if let Some(m) = &more {
                    self.more(&l, m, x + w - 44.0, y + 14.0, 34.0);
                }
                if let Some((_, (at, length))) = now.songs.iter().find(|s| s.0 == id && usable) {
                    self.progress(&l, tx, y + 86.0, tw, (at * 100 / (*length).max(1)) as u8);
                }
                if usable {
                    self.keys(&l, id, d, x + (left - 4.0 + w) / 2.0 - 85.0, y + h - 60.0, 10.0);
                }
            }
            Size::Large if d.kind == "media_player" && art.is_some() => {
                self.put(x, y, w, h, plain(&l), None);
                self.put(x, y, w, h, Draw::Picture { art: art.unwrap(), round: ALL, radius: ROUND, shade: true }, tap.clone());
                let lines = self.plays(d, usable, &now.together(id, &t.name), t.show_name);
                let below = if lines[1].is_empty() { &lines[2] } else { &lines[1] };
                self.text(x + 12.0, y + h - 48.0, w - 24.0, 19.0, &lines[0], 14.0, 600, 0xffffff);
                self.text(x + 12.0, y + h - 29.0, w - 24.0, 17.0, below, 12.0, 400, 0xe2e6e8);
                if let Some(a) = tap {
                    let icon = if a == (Act::Do { device: id.into(), action: Action::Press("pause") }) { "pause" } else { "play" };
                    self.disc(x + w - 54.0, y + 10.0, 44.0, 0xffffff, icon, 26.0, INK, Some(a));
                }
                if let Some(m) = &more {
                    self.disc(x + 10.0, y + 14.0, 36.0, 0xffffff, m.0, 21.0, INK, Some(m.2.clone()));
                }
            }
            Size::Wide | Size::Row if d.kind == "climate" && usable => {
                self.put(x, y, w, h, plain(&l), tap);
                self.thermostat(&l, t, d, &icon, (x, y, w), more.as_ref());
            }
            Size::Row if d.kind == "media_player" => {
                self.put(x, y, w, h, plain(&l), tap);
                let left = if t.show_icon { 76.0 } else { 14.0 };
                if t.show_icon {
                    self.cover(&l, art, &icon, (x + 10.0, y + 10.0), 56.0, 10.0);
                }
                let lines = self.plays(d, usable, &now.together(id, &t.name), t.show_name);
                let below = if lines[1].is_empty() { &lines[2] } else { &lines[1] };
                let tw = w - left - 150.0;
                self.text(x + left, y + 18.0, tw, 20.0, &lines[0], 14.0, 600, l.text);
                self.text(x + left, y + 39.0, tw, 18.0, below, 12.0, 400, l.dim);
                if usable {
                    self.keys(&l, id, d, x + w - 146.0, y + 14.0, 0.0);
                }
            }
            _ => {
                let large = t.size == Size::Large;
                // (what plays is more than its volume)
                let slider = level.filter(|_| usable && !large && d.kind != "media_player");
                let on = l;
                let l = if slider.is_some() { look(p, hue, false, true) } else { l };
                self.put(x, y, w, h, plain(&l), tap.clone());
                if let Some((level, low)) = slider {
                    let fill = look(p, hue, true, true).back;
                    self.put(
                        x,
                        y,
                        w,
                        h,
                        Draw::Level { across: true, level, low, middle: tiles::middle(d), steps: few(d), back: l.back, fill, radius: ROUND },
                        Some(Act::Slide { device: id.into(), level, done: true }),
                    );
                    self.marks(d, &l, (x, y, w, h), true);
                }
                let zone = tap.filter(|_| slider.is_some());
                let words = self.els.len();
                let top = if large { y + 12.0 } else { y + (h - 40.0) / 2.0 };
                // a scene or the like of which only the icon is left
                if name.is_none() && state.is_empty() {
                    return self.disc(x + (w - 48.0) / 2.0, y + (h - 48.0) / 2.0, 48.0, on.disc, &icon, 48.0 * ICON, on.icon, None);
                }
                let edge = if large { EDGE } else { 10.0 };
                let mut tx = x + 14.0;
                if let Some(a) = art.filter(|_| t.show_icon) {
                    self.put(x + 10.0, y + (h - 44.0) / 2.0, 44.0, 44.0, Draw::Picture { art: a, round: ALL, radius: 10.0, shade: false }, None);
                    tx = x + 62.0;
                } else if t.show_icon {
                    self.disc(x + edge, top, 40.0, on.disc, &icon, 40.0 * ICON, on.icon, None);
                    self.zone((x, y, w, h), (x + edge, top, 40.0, 40.0), ROUND, zone.clone());
                    tx = x + edge + 48.0;
                }
                let choice = matches!(d.kind.as_str(), "select" | "input_select");
                let media = d.kind == "media_player";
                let mut tw = x + w - 8.0 - tx;
                if choice || d.kind == "climate" && usable {
                    // (a click anywhere on it opens the list)
                    self.icon(x + w - 27.0, if large { top } else { y }, 18.0, if large { 40.0 } else { h }, "chevron-down", 17.0, l.dim);
                    tw -= 20.0;
                } else if let Some(m) = &more {
                    // (what plays is long: there the button is only beside the second line)
                    let (side, by) = if media && !large { (28.0, y + h - 36.0) } else { (32.0, top + 4.0) };
                    self.more(&on, m, x + w - (if large { EDGE } else { 8.0 }) - side, by, side);
                    tw -= if media && !large { 0.0 } else { side + 4.0 };
                }
                let area = (tx, top - (CELL - 40.0) / 2.0, tw, CELL);
                let colors = (l.text, l.dim);
                if media && d.title.is_some() && usable {
                    let playing = !matches!(d.state.as_deref(), Some("paused"));
                    let by = if playing { now.together(id, &t.name) } else { word(d) };
                    let short = if more.is_some() && !large { tw - 32.0 } else { tw };
                    self.text(tx, top + 2.0, tw, 18.0, &song(d).0.unwrap_or(state), 13.0, 600, l.text);
                    self.text(tx, top + 20.0, short, 18.0, &if t.show_name { by } else { song(d).1.unwrap_or_default() }, 12.0, 400, l.dim);
                } else if choice && usable {
                    // what is chosen comes first
                    let now = d.mode.as_ref().map(|_| crate::app::pctiles::chosen(d)).unwrap_or_else(|| brief(d));
                    self.words(area, Some(&now), t.tail.as_deref().or(name).unwrap_or(""), colors);
                } else if d.kind == "weather" && usable && d.current.is_some() {
                    self.text(tx, top - 4.0, tw, 26.0, &state, 17.0, 600, l.text);
                    self.text(tx, top + 21.0, tw, 18.0, &word(d), 12.0, 400, l.dim);
                } else if d.kind == "sensor" && usable && state.chars().count() <= 10 && name.is_some() {
                    self.text(tx, top - 4.0, tw, 26.0, &state, 17.0, 600, l.text);
                    self.text(tx, top + 21.0, tw, 18.0, &t.short, 12.0, 400, l.dim);
                } else {
                    self.words(area, name, &state, colors);
                }
                if let (false, Some(name)) = (t.show_icon, name) {
                    let wide = (measure(name, font(13.0, 600, self.s)) as f32 / self.s).min(tw);
                    self.zone((x, y, w, h), (tx, top + 2.0, wide, 36.0), ROUND, zone);
                }
                if slider.is_some() {
                    let over = look(p, hue, true, true).text;
                    self.els[words..].iter_mut().filter(|e| matches!(e.draw, Draw::Text { .. })).for_each(|e| e.over = Some(over));
                }
                if own && d.on == Some(true) {
                    self.progress(&l, tx, y + h - 12.0, w - 14.0 - (tx - x), d.level.unwrap_or(0));
                }
                if large && usable {
                    self.large(p, &l, id, d, (x + EDGE, y + 62.0, w - 2.0 * EDGE, h - 62.0 - EDGE));
                }
            }
        }
    }

    /// What plays, who plays it, and where.
    fn plays(&self, d: &Device, usable: bool, place: &str, named: bool) -> [String; 3] {
        let place = if named { place.to_string() } else { String::new() };
        match song(d) {
            (Some(first), by) if usable => [first, by.unwrap_or_default(), place],
            _ if named => [place, brief(d), String::new()],
            _ => [brief(d), String::new(), String::new()],
        }
    }

    /// A small tile: the icon, the name on up to two lines, and the state, as far as they are shown.
    fn small(&mut self, l: &Look, t: &TileView, (x, y, w): (f32, f32, f32), icon: &str, state: &str) {
        let size = |m: &Maker, line: &str, usual: f32| if measure(line, font(usual, 600, m.s)) as f32 / m.s <= w - 6.0 { usual } else { usual - 1.0 };
        let round = |m: &mut Maker, disc: f32, top: f32| m.disc(x + (w - disc) / 2.0, y + top, disc, l.disc, icon, disc * ICON, l.icon, None);
        if !t.show_name {
            if state.is_empty() {
                return round(self, 48.0, 14.0);
            }
            round(self, 40.0, 8.0);
            let size = size(self, state, 12.0);
            return self.centered(x + 3.0, y + 52.0, w - 6.0, 16.0, state, size, 600, l.text);
        }
        if !t.show_icon {
            let lines = self.lines(&t.short, 12.5, 600, w - 8.0);
            let mut at = y + (CELL - 16.0 * (lines.len() + !state.is_empty() as usize) as f32) / 2.0;
            for line in &lines {
                let size = size(self, line, 12.5);
                self.centered(x + 3.0, at, w - 6.0, 16.0, line, size, 600, l.text);
                at += 16.0;
            }
            return self.centered(x + 3.0, at, w - 6.0, 16.0, state, 11.5, 400, l.dim);
        }
        let lines = self.lines(&t.short, 11.0, 600, w - 8.0);
        // (two lines of name and the state: the icon makes room)
        let (disc, first, step) = match (lines.len() > 1, state.is_empty()) {
            (true, false) => (26.0, 32.0, 12.5),
            (true, true) => (34.0, 43.0, 13.0),
            (false, false) => (34.0, 42.0, 0.0),
            (false, true) => (34.0, 48.0, 0.0),
        };
        round(self, disc, if disc < 30.0 { 5.0 } else { 7.0 });
        for (i, line) in lines.iter().enumerate() {
            let size = size(self, line, 11.0);
            self.centered(x + 3.0, y + first + i as f32 * step, w - 6.0, 15.0, line, size, 600, l.text);
        }
        if !state.is_empty() {
            self.centered(x + 3.0, y + if disc < 30.0 { 57.0 } else { 56.0 }, w - 6.0, 15.0, state, 11.0, 400, l.dim);
        }
    }

    /// The round button for what else can be chosen.
    fn more(&mut self, l: &Look, (icon, color, act): &More, x: f32, y: f32, side: f32) {
        self.disc(x, y, side, l.key, if color.is_some() { "" } else { icon }, side * 0.6, l.text, Some(act.clone()));
        if let Some(c) = color {
            let dot = side * 0.56;
            self.put(x + (side - dot) / 2.0, y + (side - dot) / 2.0, dot, dot, Draw::Dot { color: *c }, None);
        }
    }

    /// The part of a tile with a slider on all of it where a click is one on the tile: `r` and a little around it,
    /// also in a small popup.
    pub fn zone(&mut self, tile: (f32, f32, f32, f32), r: (f32, f32, f32, f32), round: f32, tap: Option<Act>) {
        if tap.is_none() {
            return;
        }
        let grown = |at: f32, long: f32, from: f32, all: f32| {
            let wide = (long + 8.0).max(34.0 / self.s).min(all);
            ((at + (long - wide) / 2.0).clamp(from, from + all - wide), wide)
        };
        let ((x, w), (y, h)) = (grown(r.0, r.2, tile.0, tile.2), grown(r.1, r.3, tile.1, tile.3));
        let radius = if (w - h).abs() < 1.0 { w / 2.0 } else { round };
        self.put(x, y, w, h, Draw::Zone { radius: radius.min(h / 2.0), round: ALL }, tap);
    }

    /// Thin lines where the speeds of a fan are.
    fn marks(&mut self, d: &Device, l: &Look, (x, y, w, h): (f32, f32, f32, f32), across: bool) {
        let n = few(d);
        for i in 1..n {
            let k = i as f32 / n as f32;
            let line = Draw::Box { color: clear(l.text, 0.22), border: None, radius: 0.0, hot: None };
            if across {
                self.put(x + w * k, y + 8.0, self.hair(), h - 16.0, line, None);
            } else {
                self.put(x + 10.0, y + h * (1.0 - k), w - 20.0, self.hair(), line, None);
            }
        }
    }

    /// A thermostat on one row: what it is set to between minus and plus, and on a full row its modes too.
    fn thermostat(&mut self, l: &Look, t: &TileView, d: &Device, icon: &str, (x, y, w): (f32, f32, f32), more: Option<&More>) {
        let id = t.id.as_str();
        if t.size == Size::Row {
            let mut left = x + 14.0;
            if t.show_icon {
                self.disc(x + 10.0, y + 18.0, 40.0, l.disc, icon, 40.0 * ICON, l.icon, None);
                left = x + 58.0;
            }
            let middle = x + w - 180.0;
            self.words((left, y, middle - left - 4.0, CELL), t.show_name.then_some(t.short.as_str()), &brief(d), (l.text, l.dim));
            self.set_point(l, id, d, middle, y + 6.0, 170.0, 32.0, 20.0);
            self.modes(l, id, d, (middle, y + 43.0, 170.0, 26.0));
            return;
        }
        let right = if let Some(m) = more {
            self.more(l, m, x + w - 32.0, y + 4.0, 26.0);
            x + w - 36.0
        } else {
            x + w - 10.0
        };
        let mut left = x + 12.0;
        if t.show_icon {
            self.icon(x + 9.0, y + 7.0, 20.0, 20.0, icon, 18.0, l.icon);
            left = x + 33.0;
        }
        let now = d.current.map_or_else(|| word(d), |c| with_unit(&number(c), d.unit.as_deref()));
        let line = if t.show_name { format!("{}, {now}", t.short) } else { format!("{}, {now}", word(d)) };
        // (the name alone, if both are too long)
        let fits = measure(&line, font(12.0, 600, self.s)) as f32 / self.s <= right - left;
        self.text(left, y + 7.0, right - left, 20.0, if fits || !t.show_name { &line } else { &t.short }, 12.0, 600, l.text);
        self.set_point(l, id, d, x + 10.0, y + 34.0, w - 20.0, 34.0, 21.0);
    }

    /// The modes of a thermostat that are used every day, side by side.
    fn modes(&mut self, l: &Look, id: &str, d: &Device, (x, y, w, h): (f32, f32, f32, f32)) {
        let known: Vec<_> = d.modes.iter().filter(|m| matches!(m.id.as_str(), "cool" | "heat" | "off" | "auto")).take(4).collect();
        let bw = (w - 5.0 * (known.len().max(1) - 1) as f32) / known.len().max(1) as f32;
        for (i, m) in known.into_iter().enumerate() {
            let act = Act::Do { device: id.into(), action: Action::Mode(m.id.clone()) };
            self.key(l, x + i as f32 * (bw + 5.0), y, bw, h, &m.name, 11.5, d.mode.as_ref() == Some(&m.id), act);
        }
    }

    /// What plays, as a square; without a picture the icon in its place.
    fn cover(&mut self, l: &Look, art: Option<Arc<Art>>, icon: &str, (x, y): (f32, f32), side: f32, radius: f32) {
        match art {
            Some(art) => self.put(x, y, side, side, Draw::Picture { art, round: ALL, radius, shade: false }, None),
            None => {
                self.put(x, y, side, side, Draw::Tile { color: l.disc, radius, raised: false, glow: None }, None);
                self.icon(x, y, side, side, icon, side * 0.42, l.icon);
            }
        }
    }

    /// Words on a picture: how old it is, or that it is live.
    pub fn badge(&mut self, x: f32, y: f32, words: &str) {
        let f = font(12.0, 600, self.s);
        let live = words == "Live";
        let left = if live { 22.0 } else { 10.0 };
        let w = measure(words, f) as f32 / self.s + left + 11.0;
        self.put(x, y, w, 24.0, Draw::Box { color: clear(0x000000, 0.55), border: None, radius: 12.0, hot: None }, None);
        if live {
            self.put(x + 10.0, y + 8.5, 7.0, 7.0, Draw::Dot { color: 0xff5a4f }, None);
        }
        self.text(x + left, y, w - left, 24.0, words, 12.0, 600, 0xffffff);
    }

    /// Back, play or pause, and on, from `x` on. 156 wide with a gap of 10.
    fn keys(&mut self, l: &Look, id: &str, d: &Device, x: f32, y: f32, gap: f32) {
        let state = d.state.as_deref().unwrap_or("");
        let live = !matches!(state, "off" | "standby" | "");
        let act = |ok: bool, name: &'static str| (ok && live).then(|| Act::Do { device: id.into(), action: Action::Press(name) });
        let (icon, main) = match matches!(state, "playing" | "buffering") {
            true if can(d, "pause") => ("pause", act(true, "pause")),
            true => ("stop", act(can(d, "stop"), "stop")),
            false => ("play", act(can(d, "play"), "play")),
        };
        let mut x = x;
        for (side, icon, size, a) in
            [(44.0, "skip-previous", 26.0, act(can(d, "previous"), "previous")), (48.0, icon, 28.0, main), (44.0, "skip-next", 26.0, act(can(d, "next"), "next"))]
        {
            let (back, ink) = match (side > 45.0, a.is_some()) {
                (true, true) => (0xf4f6f7, INK),
                (_, ok) => (clear(l.text, 0.0), if ok { l.text } else { mix(l.text, l.back, 0.6) }),
            };
            self.disc(x, y + (48.0 - side) / 2.0, side, back, icon, size, ink, a);
            x += side + gap;
        }
    }

    fn progress(&mut self, l: &Look, x: f32, y: f32, w: f32, percent: u8) {
        self.put(x, y, w, 4.0, Draw::Box { color: l.track, border: None, radius: 2.0, hot: None }, None);
        let done = (w * percent.min(100) as f32 / 100.0).max(4.0);
        self.put(x, y, done, 4.0, Draw::Box { color: l.fill, border: None, radius: 2.0, hot: None }, None);
    }

    /// The name under the icon of a small tile, on up to two lines.
    pub fn label(&mut self, x: f32, y: f32, w: f32, name: &str, color: u32) {
        let lines = self.lines(name, 11.0, 400, w - 8.0);
        let top = if lines.len() > 1 { y } else { y + 5.0 };
        for (i, l) in lines.iter().enumerate() {
            self.centered(x + 3.0, top + i as f32 * 13.0, w - 6.0, 15.0, l, 11.0, 400, color);
        }
    }

    /// Name and state one above the other. Without a name the state is larger.
    pub fn words(&mut self, (x, y, w, h): (f32, f32, f32, f32), name: Option<&str>, state: &str, (color, dim): (u32, u32)) {
        // a name goes on one line if it can, and only a long word makes it smaller than that
        let fits = |m: &Maker, line: &str, size: f32| measure(line, font(size, 600, m.s)) as f32 / m.s <= w;
        let (lines, size) = match name {
            None => (vec![], 13.0),
            Some(n) => match [13.0, 12.0].into_iter().find(|z| fits(self, n, *z)) {
                Some(z) => (vec![n.to_string()], z),
                None => {
                    let size = [13.0, 12.0, 11.0].into_iter().find(|z| self.lines(n, *z, 600, w).iter().all(|l| fits(self, l, *z))).unwrap_or(12.0);
                    (self.lines(n, size, 600, w), size)
                }
            },
        };
        if lines.is_empty() {
            if let Some(size) = [17.0, 15.0, 13.0].into_iter().find(|z| fits(self, state, *z)) {
                return self.text(x, y + (h - 24.0) / 2.0, w, 24.0, state, size, 600, color);
            }
            let lines = self.lines(state, 13.0, 600, w);
            for (i, line) in lines.iter().enumerate() {
                self.text(x, y + (h - 17.0 * lines.len() as f32) / 2.0 + 17.0 * i as f32, w, 17.0, line, 13.0, 600, color);
            }
            return;
        }
        let mut at = y + (h - 17.0 * (lines.len() + !state.is_empty() as usize) as f32) / 2.0;
        for l in lines.iter() {
            self.text(x, at, w, 17.0, l, size, 600, color);
            at += 17.0;
        }
        self.text(x, at, w, 17.0, state, 12.0, 400, dim);
    }

    /// Buttons with an icon, as many as there are, side by side over the whole area.
    fn icon_keys(&mut self, l: &Look, (x, y, w, h): (f32, f32, f32, f32), all: Vec<(&str, Option<Act>)>) {
        let n = all.len().max(1) as f32;
        let bw = (w - SPACE * (n - 1.0)) / n;
        for (i, (icon, act)) in all.into_iter().enumerate() {
            let left = x + i as f32 * (bw + SPACE);
            // (what cannot be pressed now)
            let ink = if act.is_some() { l.text } else { mix(l.text, l.back, 0.6) };
            self.put(left, y, bw, h, Draw::Tile { color: l.key, radius: 12.0, raised: true, glow: None }, act);
            self.icon(left, y, bw, h, icon, if h > 60.0 { 28.0 } else { 23.0 }, ink);
        }
    }

    /// The lower part of a large tile: the controls of its kind, which fill it.
    fn large(&mut self, p: &Palette, l: &Look, id: &str, d: &Device, all: (f32, f32, f32, f32)) {
        let (x, y, w, h) = all;
        let on = d.on == Some(true);
        let act = |ok: bool, name: &'static str| ok.then(|| Act::Do { device: id.into(), action: Action::Press(name) });
        let state = d.state.as_deref().unwrap_or("");
        let hue = hues(p, id, d);
        // two rows, or one that takes all of it
        let row = (h - SPACE) / 2.0;
        let (first, second) = ((x, y, w, row), (x, y + row + SPACE, w, row));
        let slider = |m: &mut Maker, r: (f32, f32, f32, f32)| {
            if let Some(at) = tiles::level(d) {
                let from = m.els.len();
                let value = if d.only_tilt().is_some() { brief(d) } else { format!("{}%", at.0) };
                m.bar(p, l, r, "", &value, id, at, hue);
                if let (Some(open), Some(Draw::Level { middle, back, .. })) = (tiles::middle(d), m.els.get_mut(from).map(|e| &mut e.draw)) {
                    (*middle, *back) = (Some(open), mix(l.back, l.text, 0.1));
                }
            }
        };
        let list = Some(Act::List(List::Device(id.into())));
        match d.kind.as_str() {
            "media_player" => {
                let playing = matches!(state, "playing" | "buffering");
                let (icon, main) = match playing {
                    true if can(d, "pause") => ("pause", act(true, "pause")),
                    true => ("stop", act(can(d, "stop"), "stop")),
                    false => ("play", act(can(d, "play") && !matches!(state, "off" | "standby" | ""), "play")),
                };
                let live = !matches!(state, "off" | "standby" | "");
                let volume = live && can(d, "level");
                let keys = vec![("skip-previous", act(live && can(d, "previous"), "previous")), (icon, main), ("skip-next", act(live && can(d, "next"), "next"))];
                self.icon_keys(l, if volume { first } else { all }, keys);
                if volume {
                    slider(self, second);
                }
            }
            "light" => {
                let colors = d.can_color || d.can_temp;
                if d.can_dim {
                    slider(self, if colors { first } else { all });
                }
                if colors {
                    let (_, top, _, high) = second;
                    self.drop(l, second, "", "Color", list);
                    self.put(x + w - 45.0, top + (high - 14.0) / 2.0, 14.0, 14.0, Draw::Dot { color: cards::color_now(d) }, None);
                }
            }
            "fan" => {
                let steps = cards::speeds(d);
                let area = if d.modes.is_empty() { all } else { first };
                if !d.modes.is_empty() {
                    self.drop(l, second, "", &d.mode.as_ref().map_or_else(|| "Mode".into(), |_| crate::app::pctiles::chosen(d)), list);
                }
                if steps.is_empty() {
                    slider(self, area);
                } else {
                    let level = if on { d.level.unwrap_or(0) } else { 0 };
                    let bw = (w - SPACE * (steps.len() as f32 - 1.0)) / steps.len() as f32;
                    for (i, (label, speed)) in steps.into_iter().enumerate() {
                        let label = if label == "Medium" { "Med" } else { &label };
                        let act = Act::Do { device: id.into(), action: Action::Level(speed) };
                        self.key(l, x + i as f32 * (bw + SPACE), area.1, bw, area.3, label, 12.5, speed.abs_diff(level) <= 1, act);
                    }
                }
            }
            "cover" | "valve" => {
                let names = [("arrow-up", "open"), ("stop", "stop"), ("arrow-down", "close")];
                let keys = names.into_iter().filter(|k| can(d, k.1)).map(|(icon, name)| (icon, act(true, name))).collect();
                let level = can(d, "level");
                self.icon_keys(l, if level { first } else { all }, keys);
                if level {
                    slider(self, second);
                }
            }
            "vacuum" => {
                let run = if state == "cleaning" { act(can(d, "pause"), "pause").or(act(can(d, "stop"), "stop")) } else { act(can(d, "start"), "start") };
                let icon = if state == "cleaning" { "pause" } else { "play" };
                self.icon_keys(l, all, vec![(icon, run), ("home-import-outline", act(can(d, "dock") && state != "docked", "dock"))]);
            }
            "climate" => {
                self.set_point(l, id, d, x, y + 3.0, w, 42.0, 27.0);
                self.modes(l, id, d, (x, y + h - 34.0, w, 34.0));
            }
            _ => {
                if let Some(t) = d.target {
                    let unit = if d.kind == "humidifier" { Some("%") } else { d.unit.as_deref() };
                    self.big_stepper(l, id, x, y + (h - 46.0) / 2.0, w, 46.0, 25.0, &with_unit(&number(t), unit));
                }
            }
        }
    }

    /// What a thermostat is set to, between minus and plus. While it heats and cools by two temperatures it
    /// only shows them, and when it is off, that.
    #[allow(clippy::too_many_arguments)]
    fn set_point(&mut self, l: &Look, id: &str, d: &Device, x: f32, y: f32, w: f32, side: f32, size: f32) {
        let unit = d.unit.as_deref();
        match (d.target, d.low, d.high) {
            (Some(t), ..) => self.big_stepper(l, id, x, y, w, side, size, &with_unit(&number(t), unit)),
            (None, Some(low), Some(high)) => {
                let both = format!("{}–{}", number(low), with_unit(&number(high), unit));
                self.centered(x, y - 4.0, w, side + 8.0, &both, size * 0.85, 600, l.text);
            }
            _ => self.centered(x, y - 4.0, w, side + 8.0, &word(d), size * 0.75, 600, l.dim),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn big_stepper(&mut self, l: &Look, id: &str, x: f32, y: f32, w: f32, side: f32, size: f32, value: &str) {
        for (xx, icon, up) in [(x, "minus", false), (x + w - side, "plus", true)] {
            self.put(xx, y, side, side, Draw::Tile { color: l.key, radius: side / 2.0, raised: true, glow: None }, Some(Act::Step { device: id.into(), up }));
            self.icon(xx, y, side, side, icon, side * 0.53, l.text);
        }
        // as large as it fits between them
        let room = w - 2.0 * side - 6.0;
        let fits = |size: f32| measure(value, font(size, 600, self.s)) as f32 / self.s <= room - 2.0;
        let size = [1.0, 0.92, 0.84, 0.76, 0.68, 0.6, 0.54].into_iter().map(|k| size * k).find(|s| fits(*s)).unwrap_or(size * 0.54);
        self.centered(x + side + 3.0, y - 4.0, room, side + 8.0, value, size, 600, l.text);
    }

    /// The page of a sensor, the weather, or a button of the user's own. Returns where it ends.
    pub fn page(&mut self, p: &Palette, now: &Now, id: &str, d: &Device) -> f32 {
        let usable = d.available && now.reaches(id);
        let mut y = 8.0;
        if !usable {
            self.centered(16.0, y, self.w - 32.0, 60.0, if d.available { "Home Assistant is not reached" } else { "Not available" }, 13.0, 400, p.text_dim);
            return y + 70.0;
        }
        let run = |name: &'static str| Act::Do { device: id.into(), action: Action::Press(name) };
        let l = look(p, hues(p, id, d), false, true);
        // what is chosen has the color of the device here
        let p = &in_its_color(p, l.fill);
        match d.kind.as_str() {
            "sensor" => {
                self.centered(16.0, y, self.w - 32.0, 60.0, &reading(d).unwrap_or_else(|| "Unknown".into()), 27.0, 600, p.text);
                y += 70.0;
            }
            "weather" => y = self.sky(p, d, l.icon, y),
            cards::MACRO => {
                let running = d.on == Some(true);
                let (label, what) = if running { ("Stop", "stop") } else { ("Run", "run") };
                let face = if d.modes.is_empty() { Face::Off } else { Face::Chosen };
                self.button(p, 28.0, y, (self.w - 66.0) / 2.0, 42.0, label, face, 10.0, run(what));
                self.button(p, 38.0 + (self.w - 66.0) / 2.0, y, (self.w - 66.0) / 2.0, 42.0, "Edit", Face::Usual, 10.0, Act::Edit { button: id.into() });
                y += 58.0;
                for (i, m) in d.modes.iter().enumerate() {
                    let (icon, color) = match m.id.as_str() {
                        "done" => ("check", p.text),
                        "failed" => ("close", p.err),
                        "now" => ("play", l.icon),
                        _ => ("", p.text_dim),
                    };
                    if icon.is_empty() {
                        self.centered(24.0, y, 24.0, 30.0, &format!("{}", i + 1), 12.0, 600, color);
                    } else {
                        self.icon(24.0, y, 24.0, 30.0, icon, 17.0, color);
                    }
                    let (weight, color) = if m.id == "now" { (600, p.text) } else { (400, if m.id == "failed" { p.err } else { p.text }) };
                    self.text(58.0, y, self.w - 76.0, 30.0, &m.name, 13.0, weight, color);
                    y += 32.0;
                }
            }
            _ => {}
        }
        y + 8.0
    }
}
