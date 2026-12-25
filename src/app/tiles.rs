//! The tiles of the popup, and the page of one device.

use crate::app::camera::Lamp;
use crate::app::cards::{self, device_icon, Face};
use crate::app::look::{hues, in_its_color, look, Light, Look, ICON, INK};
use crate::app::panel::{Act, Draw, Maker};
use crate::app::pictures::Art;
use crate::app::weather;
use crate::app::text::{font, measure, Align};
use crate::app::theme::Palette;
use std::sync::Arc;
use windowsill::core::appearance::{clear, mix};
use windowsill::core::glyph;
use windowsill::core::home::{clock, middle, number, reading, with_unit, word, TOGETHER};
use windowsill::core::pc::is_own;
use windowsill::core::protocol::{Action, Device};
use windowsill::core::tiles::{self, Size};

pub const LEFT: f32 = 14.0;
pub const GAP: f32 = 10.0;
pub const CELL: f32 = 76.0;
const ROUND: f32 = 18.0;
/// Behind the picture of a camera.
const DARK: u32 = 0x1a2328;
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
    pub id: String,
    pub size: Size,
    /// Column and row.
    pub at: (usize, usize),
    pub name: String,
    /// The same without the name of its room.
    pub short: String,
    pub icon: String,
    /// The user picked the icon.
    pub picked: bool,
    /// None: not known yet, or no longer shared.
    pub device: Option<Device>,
}

/// What every tile needs to know.
pub struct Now<'a> {
    pub online: bool,
    pub ran: Option<&'a str>,
    pub art: &'a [(String, Arc<Art>)],
    /// How old the pictures of cameras are.
    pub ages: &'a [(String, String)],
    pub lamp: Option<&'a Lamp>,
    pub mates: &'a [(String, Vec<Mate>)],
    pub song: Option<(u32, u32)>,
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
    fn mates(&self, id: &str) -> &[Mate] {
        self.mates.iter().find(|m| m.0 == id).map_or(&[], |m| &m.1)
    }

    /// "Living room", or "Living room + 1" while another one plays along.
    fn together(&self, id: &str, name: &str) -> String {
        match self.mates(id).iter().filter(|m| m.on).count() {
            0 => name.into(),
            n => format!("{name} + {n}"),
        }
    }

    fn reaches(&self, id: &str) -> bool {
        self.online || is_own(id)
    }
}

fn can(d: &Device, what: &str) -> bool {
    d.can.iter().any(|c| c == what)
}

/// What a click on the icon does. None: it opens the page of the device.
pub fn tap(id: &str, d: &Device) -> Option<Act> {
    let run = |name: &'static str| Some(Act::Do { device: id.into(), action: Action::Press(name) });
    let state = d.state.as_deref().unwrap_or("");
    if cards::is_chip(d) {
        return run("run");
    }
    match d.kind.as_str() {
        "media_player" if matches!(state, "playing" | "buffering") && can(d, "pause") => return run("pause"),
        "media_player" if state == "paused" && can(d, "play") => return run("play"),
        "lock" if matches!(state, "locked" | "locking") => return run("unlock"),
        "volume" => return Some(Act::Do { device: id.into(), action: Action::Mute(d.muted != Some(true)) }),
        "lock" if !state.is_empty() => return run("lock"),
        "cover" | "valve" => {
            return match state {
                "closed" | "closing" if can(d, "open") => run("open"),
                "open" | "opening" if can(d, "close") => run("close"),
                _ => None,
            }
        }
        "vacuum" if state == "cleaning" && can(d, "pause") => return run("pause"),
        "vacuum" if state == "cleaning" && can(d, "stop") => return run("stop"),
        "vacuum" if can(d, "start") => return run("start"),
        _ => {}
    }
    cards::switch(d).map(|on| Act::Do { device: id.into(), action: if on { Action::Off } else { Action::On } })
}

/// The state in few words.
fn brief(d: &Device) -> String {
    let on = d.on == Some(true);
    match d.kind.as_str() {
        _ if !d.available => "Not available".into(),
        "light" if on && d.can_dim => format!("{}%", d.brightness.unwrap_or(100)),
        "fan" if on && can(d, "level") => {
            let level = d.level.unwrap_or(0);
            cards::speeds(d).into_iter().find(|s| s.1.abs_diff(level) <= 1).map(|s| s.0).unwrap_or_else(|| format!("{level}%"))
        }
        "media_player" => d.title.clone().unwrap_or_else(|| word(d)),
        "cover" | "valve" if d.state.as_deref() == Some("open") => match d.level {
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
fn song(d: &Device) -> (Option<String>, Option<String>) {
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
        "media_player" => "Media player",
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

/// What a click that acts does with a device, for the choice in Settings. None: there is nothing to do at once.
pub fn tap_words(d: &Device) -> Option<&'static str> {
    Some(match d.kind.as_str() {
        "light" | "switch" | "input_boolean" | "fan" | "humidifier" => "Turns it on or off",
        "media_player" => "Plays or pauses it",
        "lock" => "Locks or unlocks it",
        "cover" | "valve" => "Opens or closes it",
        "vacuum" => "Starts or pauses it",
        "volume" => "Mutes it",
        "scene" | "script" | "button" | "input_button" | cards::MACRO => "Runs it",
        _ => return None,
    })
}

/// How a device looks as an icon beside the clock: which icon, and its color while it is on. `own`: the icon
/// the user picked.
pub fn tray_look(p: &Palette, id: &str, d: &Device, own: Option<&str>) -> (String, Option<u32>) {
    let usual = match d.kind.as_str() {
        _ if d.icon.is_some() => None,
        "fan" if d.on == Some(true) && can(d, "level") => Some(match d.level.unwrap_or(0) {
            0..=34 => "fan-speed-1",
            35..=67 => "fan-speed-2",
            _ => "fan-speed-3",
        }),
        "media_player" => match d.state.as_deref() {
            Some("playing" | "buffering") => Some("speaker-play"),
            Some("paused") => Some("speaker-pause"),
            _ => None,
        },
        _ => None,
    };
    let icon = glyph::known(own, usual.unwrap_or(device_icon(d))).to_string();
    (icon, is_active(d).then(|| hues(p, id, d).0))
}

/// The faint light behind the tiles that are on. `top`: where the page begins.
pub fn lights(p: &Palette, online: bool, all: &[TileView], top: f32) -> Vec<Light> {
    let lit = all.iter().filter_map(|t| {
        let d = t.device.as_ref().filter(|_| online || is_own(&t.id))?;
        let (w, h) = t.size.cells();
        let at = |cell: usize, n: usize| cell as f32 * (CELL + GAP) + side(n) / 2.0;
        crate::app::look::light(p, &t.id, d, LEFT + at(t.at.0, w), top + TOP + at(t.at.1, h), w * h == 1)
    });
    lit.take(12).collect()
}

impl Maker {
    pub fn centered(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, size: f32, weight: u16, color: u32) {
        let f = font(size, weight, self.s);
        self.put(x, y, w, h, Draw::Text { text: text.into(), font: f, color, align: Align::Center }, None);
    }

    /// `text` on one line, or on two when it is too long for one.
    fn lines(&self, text: &str, size: f32, weight: u16, w: f32) -> Vec<String> {
        let f = font(size, weight, self.s);
        let fits = |t: &str| measure(t, f) as f32 / self.s <= w;
        if fits(text) {
            return vec![text.into()];
        }
        match text.match_indices(' ').map(|(i, _)| i).filter(|i| fits(&text[..*i])).last() {
            Some(i) => vec![text[..i].into(), text[i + 1..].into()],
            None => vec![text.into()],
        }
    }

    /// A round button with an icon.
    fn round(&mut self, x: f32, y: f32, side: f32, icon: &str, size: f32, back: u32, color: u32, act: Option<Act>) {
        self.disc(x, y, side, back, icon, size, color, act);
    }

    #[allow(clippy::too_many_arguments)]
    fn disc(&mut self, x: f32, y: f32, side: f32, back: u32, icon: &str, size: f32, color: u32, act: Option<Act>) {
        self.put(x, y, side, side, Draw::Tile { color: back, radius: side / 2.0, raised: false, glow: None }, act);
        self.icon(x, y, side, side, icon, size, color);
    }

    /// A button on a tile.
    #[allow(clippy::too_many_arguments)]
    fn key(&mut self, l: &Look, x: f32, y: f32, w: f32, h: f32, label: &str, size: f32, chosen: bool, act: Act) {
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
        let (w, h) = t.size.cells();
        let (w, h) = (side(w), side(h));
        let id = t.id.as_str();
        let plain = |l: &Look| Draw::Tile { color: l.back, radius: ROUND, raised: true, glow: l.glow };
        let Some(d) = &t.device else {
            let l = look(p, (0, 0), false, false);
            self.put(x, y, w, h, plain(&l), None);
            let icon = glyph::known(Some(&t.icon), "help-circle-outline").to_string();
            if t.size == Size::Small || t.size == Size::Tall {
                self.icon(x, y + h - CELL + 9.0, w, 28.0, &icon, 25.0, p.text_faint);
                self.label(x, y + h - 36.0, w, &t.short, p.text_faint);
            } else {
                self.round(x + 10.0, y + 18.0, 40.0, &icon, 40.0 * ICON, l.disc, p.text_faint, None);
                self.named(x + 58.0, y, w - 66.0, &t.name, if now.online { "Not shared" } else { "Waiting" }, (p.text_faint, p.text_faint));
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
        let tap = tap(id, d).filter(|_| usable);
        let open = Act::Open { device: id.into() };
        let level = tiles::level(d);
        let icon = t.icon.clone();
        let art = now.art.iter().find(|a| a.0 == id && usable).map(|a| a.1.clone());
        match t.size {
            Size::Banner if d.kind != "camera" => {
                self.put(x, y, w, h, plain(&l), Some(open.clone()));
                self.cover(&l, art, &icon, (x + 12.0, y + 12.0), 138.0, 12.0);
                let (tx, tw) = (x + 164.0, w - 176.0);
                let (first, by) = song(d);
                let (first, by) = if usable { (first, by) } else { (None, None) };
                let name = now.together(id, &t.name);
                let lines = match first {
                    Some(f) => [f, by.unwrap_or_default(), name],
                    None => [name, brief(d), String::new()],
                };
                self.text(tx, y + 16.0, tw, 22.0, &lines[0], 16.0, 600, l.text);
                self.text(tx, y + 40.0, tw, 18.0, &lines[1], 13.0, 400, l.dim);
                self.text(tx, y + 60.0, tw, 17.0, &lines[2], 12.0, 400, l.dim);
                if usable {
                    self.keys(&l, id, d, x + 160.0, y + h - 60.0, 10.0);
                }
            }
            Size::Large if d.kind == "media_player" && art.is_some() => {
                self.put(x, y, w, h, plain(&l), None);
                self.put(x, y, w, h, Draw::Picture { art: art.unwrap(), radius: ROUND, shade: true }, Some(open));
                let (first, by) = song(d);
                self.text(x + 12.0, y + h - 48.0, w - 24.0, 19.0, &first.unwrap_or(t.name.clone()), 14.0, 600, 0xffffff);
                self.text(x + 12.0, y + h - 29.0, w - 24.0, 17.0, &by.unwrap_or_else(|| now.together(id, &t.name)), 12.0, 400, 0xe2e6e8);
                if let Some(a) = tap {
                    let icon = if a == (Act::Do { device: id.into(), action: Action::Press("pause") }) { "pause" } else { "play" };
                    self.disc(x + w - 52.0, y + 8.0, 44.0, 0xffffff, icon, 26.0, INK, Some(a));
                }
            }
            Size::Wide | Size::Large | Size::Banner if d.kind == "camera" => {
                let open = if usable { Act::Camera(id.into()) } else { open };
                let wide = t.size != Size::Wide;
                self.put(x, y, w, h, Draw::Tile { color: DARK, radius: ROUND, raised: true, glow: None }, Some(open.clone()));
                match art {
                    Some(art) => self.put(x, y, w, h, Draw::Picture { art, radius: ROUND, shade: true }, Some(open)),
                    None => self.icon(x, y, w, h - 24.0, &icon, if wide { 40.0 } else { 26.0 }, 0x9aa7ad),
                }
                if let Some((_, age)) = now.ages.iter().find(|a| a.0 == id && usable && wide) {
                    self.badge(x + 10.0, y + 10.0, age);
                }
                let name = if usable || d.available { t.name.clone() } else { format!("{}: not available", t.name) };
                let (left, size) = if wide { (14.0, 14.0) } else { (10.0, 12.0) };
                self.text(x + left, y + h - if wide { 31.0 } else { 25.0 }, w - 2.0 * left, 20.0, &name, size, 600, 0xffffff);
            }
            Size::Small => {
                self.put(
                    x,
                    y,
                    w,
                    h,
                    plain(&l),
                    Some(match tap {
                        Some(a) => a,
                        None if d.kind == "camera" && usable => Act::Camera(id.into()),
                        None => open,
                    }),
                );
                let state = match d.kind.as_str() {
                    _ if !usable && !d.available => "Not available".to_string(),
                    _ if !usable => String::new(),
                    _ if ran => "Done".into(),
                    "climate" => d.target.or(d.current).map(|c| with_unit(&number(c), d.unit.as_deref())).unwrap_or_else(|| word(d)),
                    _ if own && d.on == Some(true) => format!("{} of {}", d.modes.iter().filter(|m| m.id != "open").count(), d.modes.len()),
                    "camera" => String::new(),
                    _ if own || cards::is_chip(d) && is_own(id) || matches!(d.kind.as_str(), "scene" | "script") => String::new(),
                    _ => brief(d),
                };
                let lines = self.lines(&t.short, 11.0, 600, w - 8.0);
                // (two lines of name and the state: the icon makes room)
                let (disc, first, step) = match (lines.len() > 1, state.is_empty()) {
                    (true, false) => (26.0, 32.0, 12.5),
                    (true, true) => (34.0, 43.0, 13.0),
                    (false, false) => (34.0, 42.0, 0.0),
                    (false, true) => (34.0, 48.0, 0.0),
                };
                self.disc(x + (w - disc) / 2.0, y + if disc < 30.0 { 5.0 } else { 7.0 }, disc, l.disc, &icon, disc * ICON, l.icon, None);
                for (i, line) in lines.iter().enumerate() {
                    let size = if measure(line, font(11.0, 600, self.s)) as f32 / self.s <= w - 6.0 { 11.0 } else { 10.0 };
                    self.centered(x + 3.0, y + first + i as f32 * step, w - 6.0, 15.0, line, size, 600, l.text);
                }
                if !state.is_empty() {
                    self.centered(x + 3.0, y + if disc < 30.0 { 57.0 } else { 56.0 }, w - 6.0, 15.0, &state, 11.0, 400, l.dim);
                }
            }
            Size::Tall => {
                // (one that is not available may not say that it has a level)
                let usable = usable && level.is_some();
                let (level, low) = level.unwrap_or((0, 0));
                let shown = if usable { level } else { 0 };
                let rest = look(p, hue, false, usable);
                let fill = look(p, hue, true, true).back;
                self.put(x, y, w, h, plain(&rest), None);
                self.put(x, y, w, h, Draw::Tall { level: shown, low, back: rest.back, fill, radius: ROUND }, usable.then(|| Act::Slide { device: id.into(), level, done: true }));
                // what the slider has reached is a deep color
                let over = |from_bottom: f32| {
                    if shown as f32 / 100.0 * h > from_bottom {
                        0xffffff
                    } else if usable {
                        p.text
                    } else {
                        p.text_faint
                    }
                };
                let icon = match d.kind.as_str() {
                    "media_player" if !t.picked => {
                        if d.muted == Some(true) {
                            "volume-off".to_string()
                        } else {
                            "volume-high".to_string()
                        }
                    }
                    _ => icon,
                };
                self.icon(x, y + h - 68.0, w, 28.0, &icon, 25.0, over(54.0));
                self.label(x, y + h - 36.0, w, &t.short, over(24.0));
            }
            _ => {
                let large = t.size == Size::Large;
                let chip = cards::is_chip(d);
                self.put(x, y, w, h, plain(&l), Some(if chip { tap.clone().unwrap_or(open.clone()) } else { open.clone() }));
                let top = if large { y + 12.0 } else { y + (h - 40.0) / 2.0 };
                let side = if art.is_some() { 48.0 } else { 40.0 };
                match art {
                    Some(a) => self.put(x + 10.0, y + (h - side) / 2.0, side, side, Draw::Picture { art: a, radius: 10.0, shade: false }, Some(tap.clone().unwrap_or(open))),
                    None => {
                        self.disc(x + 10.0, top, 40.0, l.disc, &icon, 40.0 * ICON, l.icon, tap);
                    }
                }
                let state = if ran {
                    "Done".to_string()
                } else if chip && is_own(id) {
                    "This PC".into()
                } else {
                    brief(d)
                };
                let (name, state) = match d.kind.as_str() {
                    // what plays comes first
                    "media_player" if d.title.is_some() && usable => {
                        let playing = !matches!(d.state.as_deref(), Some("paused"));
                        (song(d).0.unwrap_or(state), if playing { now.together(id, &t.name) } else { word(d) })
                    }
                    _ => (t.name.clone(), state),
                };
                let (tx, tw) = (x + 18.0 + side, w - 26.0 - side);
                if d.kind == "weather" && usable && d.current.is_some() {
                    self.text(tx, top - 4.0, tw, 26.0, &state, 17.0, 600, l.text);
                    self.text(tx, top + 21.0, tw, 18.0, &word(d), 12.0, 400, l.dim);
                } else if d.kind == "sensor" && usable && state.chars().count() <= 10 {
                    self.text(tx, top - 4.0, tw, 26.0, &state, 17.0, 600, l.text);
                    self.text(tx, top + 21.0, tw, 18.0, &t.short, 12.0, 400, l.dim);
                } else {
                    self.named(tx, top - (CELL - 40.0) / 2.0, tw, &name, &state, (l.text, l.dim));
                }
                if own && d.on == Some(true) {
                    self.progress(&l, tx, y + h - 12.0, w - 72.0, d.level.unwrap_or(0));
                }
                if large && usable {
                    self.large(&l, id, d, x, y);
                }
            }
        }
    }

    /// What plays, as a square; without a picture the icon in its place.
    fn cover(&mut self, l: &Look, art: Option<Arc<Art>>, icon: &str, (x, y): (f32, f32), side: f32, radius: f32) {
        match art {
            Some(art) => self.put(x, y, side, side, Draw::Picture { art, radius, shade: false }, None),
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

    /// The page of a camera. Returns where it ends.
    fn camera(&mut self, p: &Palette, now: &Now, id: &str, l: &Look, mut y: f32) -> f32 {
        let (x, w) = (16.0, self.w - 32.0);
        let art = now.art.iter().find(|a| a.0 == id).map(|a| a.1.clone());
        // (one at the door may be higher than wide)
        let h = w / art.as_ref().map_or(16.0 / 9.0, |a| a.shape()).clamp(0.8, 2.4);
        self.put(x, y, w, h, Draw::Tile { color: DARK, radius: 14.0, raised: false, glow: None }, None);
        match art {
            Some(art) => self.put(x, y, w, h, Draw::Picture { art, radius: 14.0, shade: false }, Some(Act::Camera(id.into()))),
            None => self.centered(x, y, w, h, "Waiting for the picture", 13.0, 400, 0xc3ccd0),
        }
        if let Some((_, age)) = now.ages.iter().find(|a| a.0 == id) {
            self.badge(x + 10.0, y + 10.0, age);
        }
        y += h + 12.0;
        let n = 1 + now.lamp.is_some() as usize;
        let bw = (w - 10.0 * (n - 1) as f32) / n as f32;
        let button = |m: &mut Maker, x: f32, icon: &str, label: &str, on: bool, act: Act| {
            let (back, ink) = if on { l.chosen } else { (l.key, l.text) };
            m.put(x, y, bw, 58.0, Draw::Tile { color: back, radius: 14.0, raised: true, glow: None }, Some(act));
            m.icon(x, y + 6.0, bw, 26.0, icon, 22.0, ink);
            m.centered(x + 4.0, y + 33.0, bw - 8.0, 18.0, label, 12.0, 600, ink);
        };
        let mut at = x;
        if let Some(lamp) = now.lamp {
            let act = Act::Do { device: lamp.id.clone(), action: if lamp.on { Action::Off } else { Action::On } };
            button(self, at, if lamp.on { "lightbulb-on" } else { "lightbulb-outline" }, &lamp.name, lamp.on, act);
            at += bw + 10.0;
        }
        button(self, at, "open-in-new", "Own window", false, Act::Camera(id.into()));
        y += 70.0;
        self.centered(x, y, w, 20.0, "The video runs only while this page is open.", 12.0, 400, p.text_dim);
        y + 30.0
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

    /// The page of something that plays: what, how far, how loud and where. Returns where it ends.
    fn music(&mut self, p: &Palette, now: &Now, id: &str, d: &Device, l: &Look, mut y: f32) -> f32 {
        let (x, w) = (22.0, self.w - 44.0);
        let art = now.art.iter().find(|a| a.0 == id).map(|a| a.1.clone());
        self.cover(l, art, device_icon(d), ((self.w - 150.0) / 2.0, y), 150.0, 16.0);
        y += 162.0;
        let (first, by) = song(d);
        self.centered(16.0, y, self.w - 32.0, 24.0, &first.unwrap_or_else(|| word(d)), 17.0, 600, p.text);
        y += 25.0;
        if let Some(by) = by {
            self.centered(16.0, y, self.w - 32.0, 19.0, &by, 13.0, 400, p.text_dim);
            y += 20.0;
        }
        y += 8.0;
        if let Some((at, length)) = now.song {
            self.progress(l, x, y, w, (at * 100 / length.max(1)) as u8);
            self.text(x, y + 8.0, 80.0, 16.0, &clock(at), 12.0, 400, p.text_dim);
            let f = font(12.0, 400, self.s);
            self.put(x + w - 80.0, y + 8.0, 80.0, 16.0, Draw::Text { text: clock(length), font: f, color: p.text_dim, align: Align::Right }, None);
            y += 30.0;
        }
        if ["play", "pause", "stop", "next", "previous"].iter().any(|c| can(d, c)) {
            self.keys(l, id, d, (self.w - 172.0) / 2.0, y, 18.0);
            y += 58.0;
        }
        let mates = now.mates(id);
        let level = d.level.filter(|_| can(d, "level"));
        let slider = |m: &mut Maker, x: f32, y: f32, w: f32, device: String, level: u8| {
            m.put(x, y, w, 28.0, Draw::Slider { level, low: 0, track: clear(p.text, 0.18), fill: l.fill }, Some(Act::Slide { device, level, done: true }));
        };
        if let Some(own) = level {
            let muted = d.muted == Some(true);
            let act = can(d, "mute").then(|| Act::Do { device: id.into(), action: Action::Mute(!muted) });
            self.disc(x - 8.0, y, 36.0, clear(p.text, 0.0), if muted { "volume-off" } else { "volume-high" }, 21.0, p.text, act);
            let playing: Vec<(String, u8)> = mates.iter().filter(|m| m.on).filter_map(|m| Some((m.id.clone(), m.level?))).chain([(id.to_string(), own)]).collect();
            let (device, level) = if playing.len() > 1 { (format!("{TOGETHER}{id}"), middle(&playing)) } else { (id.to_string(), own) };
            slider(self, x + 30.0, y + 4.0, w - 76.0, device, level);
            let f = font(12.0, 400, self.s);
            self.put(x + w - 44.0, y + 4.0, 44.0, 28.0, Draw::Text { text: format!("{level}%"), font: f, color: p.text_dim, align: Align::Right }, None);
            y += 44.0;
        }
        if d.modes.len() > 1 {
            let name = d.mode.as_ref().and_then(|m| d.modes.iter().find(|x| x.id == *m)).map_or("Choose", |m| &m.name);
            self.text(x, y, 70.0, 34.0, "Source", 13.0, 400, p.text);
            self.dropdown(p, x + 74.0, y, w - 74.0, id, name);
            y += 44.0;
        }
        if !mates.is_empty() {
            self.text(x, y, w, 22.0, "Play in", 13.0, 600, p.text);
            y += 26.0;
            // (the speaker of this page always plays along)
            let own = Mate { id: id.into(), name: d.name.clone(), on: true, level };
            for m in [&own].into_iter().chain(mates) {
                let act = (m.id != id).then(|| Act::Do { device: id.into(), action: Action::Group(m.id.clone(), !m.on) });
                self.put(x - 6.0, y, 158.0, 38.0, Draw::Box { color: p.bg, border: None, radius: 10.0, hot: Some(p.hover) }, act);
                let (back, ink) = l.chosen;
                if m.on {
                    self.disc(x, y + 7.0, 24.0, back, "check", 16.0, ink, None);
                } else {
                    self.put(x, y + 7.0, 24.0, 24.0, Draw::Box { color: p.bg, border: Some(p.text_faint), radius: 12.0, hot: None }, None);
                }
                self.text(x + 34.0, y, 114.0, 38.0, &m.name, 13.0, 400, p.text);
                match m.level.filter(|_| m.on) {
                    Some(level) => slider(self, x + 156.0, y + 5.0, w - 156.0, m.id.clone(), level),
                    None if !m.on => self.text(x + 164.0, y, w - 164.0, 38.0, "Off", 12.0, 400, p.text_dim),
                    None => {}
                }
                y += 42.0;
            }
        }
        y
    }

    fn progress(&mut self, l: &Look, x: f32, y: f32, w: f32, percent: u8) {
        self.put(x, y, w, 4.0, Draw::Box { color: l.track, border: None, radius: 2.0, hot: None }, None);
        let done = (w * percent.min(100) as f32 / 100.0).max(4.0);
        self.put(x, y, done, 4.0, Draw::Box { color: l.fill, border: None, radius: 2.0, hot: None }, None);
    }

    /// The name under the icon of a small tile, on up to two lines.
    fn label(&mut self, x: f32, y: f32, w: f32, name: &str, color: u32) {
        let lines = self.lines(name, 11.0, 400, w - 8.0);
        let top = if lines.len() > 1 { y } else { y + 5.0 };
        for (i, l) in lines.iter().enumerate() {
            self.centered(x + 3.0, top + i as f32 * 13.0, w - 6.0, 15.0, l, 11.0, 400, color);
        }
    }

    /// Name and state beside the icon, in a cell from `y` on.
    fn named(&mut self, x: f32, y: f32, w: f32, name: &str, state: &str, (color, dim): (u32, u32)) {
        let lines = self.lines(name, 13.0, 600, w);
        let mut at = y + (CELL - 17.0 * (lines.len() + 1) as f32) / 2.0;
        for l in lines.iter() {
            self.text(x, at, w, 17.0, l, 13.0, 600, color);
            at += 17.0;
        }
        self.text(x, at, w, 17.0, state, 12.0, 400, dim);
    }

    /// The lower half of a large tile: the controls of its kind.
    #[allow(clippy::too_many_arguments)]
    fn large(&mut self, l: &Look, id: &str, d: &Device, x: f32, y: f32) {
        let w = 2.0 * CELL + GAP;
        let on = d.on == Some(true);
        // (what cannot be pressed now)
        let ink = |a: &Option<Act>| if a.is_some() { l.text } else { mix(l.text, l.back, 0.45) };
        let act = |ok: bool, name: &'static str| ok.then(|| Act::Do { device: id.into(), action: Action::Press(name) });
        let state = d.state.as_deref().unwrap_or("");
        let slider = |m: &mut Maker, y: f32| {
            if let Some((level, low)) = tiles::level(d) {
                m.put(x + 8.0, y, w - 16.0, 28.0, Draw::Slider { level, low, track: l.track, fill: l.fill }, Some(Act::Slide { device: id.into(), level, done: true }));
            }
        };
        match d.kind.as_str() {
            "media_player" => {
                let playing = matches!(state, "playing" | "buffering");
                let (icon, main) = match playing {
                    true if can(d, "pause") => ("pause", act(true, "pause")),
                    true => ("stop", act(can(d, "stop"), "stop")),
                    false => ("play", act(can(d, "play") && !matches!(state, "off" | "standby" | ""), "play")),
                };
                let live = !matches!(state, "off" | "standby" | "");
                for (dx, side, icon, size, a) in [
                    (14.0, 36.0, "skip-previous", 24.0, act(live && can(d, "previous"), "previous")),
                    (w / 2.0 - 23.0, 46.0, icon, 34.0, main),
                    (w - 50.0, 36.0, "skip-next", 24.0, act(live && can(d, "next"), "next")),
                ] {
                    self.round(x + dx, y + 85.0 - side / 2.0 + 1.0, side, icon, size, clear(l.text, 0.0), ink(&a), a);
                }
                if live && can(d, "level") {
                    slider(self, y + 120.0);
                }
            }
            "light" => {
                slider(self, y + 72.0);
                let colors = cards::swatches(d);
                let step = (w - 20.0) / colors.len().max(1) as f32;
                for (i, (color, action, chosen)) in colors.into_iter().enumerate() {
                    self.put(x + 10.0 + i as f32 * step, y + 110.0, step, 36.0, Draw::Swatch { color, chosen: chosen && on }, Some(Act::Do { device: id.into(), action }));
                }
            }
            "fan" => {
                let steps = cards::speeds(d);
                if steps.is_empty() {
                    slider(self, y + 92.0);
                } else {
                    let level = if on { d.level.unwrap_or(0) } else { 0 };
                    let bw = (w - 20.0 - 5.0 * (steps.len() as f32 - 1.0)) / steps.len() as f32;
                    for (i, (label, speed)) in steps.into_iter().enumerate() {
                        let label = if label == "Medium" { "Med" } else { &label };
                        self.key(
                            l,
                            x + 10.0 + i as f32 * (bw + 5.0),
                            y + 90.0,
                            bw,
                            38.0,
                            label,
                            12.0,
                            speed.abs_diff(level) <= 1,
                            Act::Do { device: id.into(), action: Action::Level(speed) },
                        );
                    }
                }
            }
            "cover" | "valve" => {
                let bw = (w - 20.0 - 10.0) / 3.0;
                for (i, (icon, name)) in [("arrow-up", "open"), ("stop", "stop"), ("arrow-down", "close")].into_iter().enumerate() {
                    let (xx, a) = (x + 10.0 + i as f32 * (bw + 5.0), act(can(d, name), name));
                    let color = ink(&a);
                    self.put(xx, y + 72.0, bw, 38.0, Draw::Tile { color: l.key, radius: 10.0, raised: true, glow: None }, a);
                    self.icon(xx, y + 72.0, bw, 38.0, icon, 20.0, color);
                }
                if can(d, "level") {
                    slider(self, y + 122.0);
                }
            }
            "vacuum" => {
                let run = if state == "cleaning" { act(can(d, "pause"), "pause").or(act(can(d, "stop"), "stop")) } else { act(can(d, "start"), "start") };
                let icon = if state == "cleaning" { "pause" } else { "play" };
                for (dx, icon, a) in [(w / 2.0 - 56.0, icon, run), (w / 2.0 + 10.0, "home-import-outline", act(can(d, "dock") && state != "docked", "dock"))] {
                    self.round(x + dx, y + 84.0, 46.0, icon, 24.0, l.key, ink(&a), a);
                }
            }
            "climate" => {
                self.set_point(l, id, d, x + 10.0, y + 71.0, w - 20.0, 38.0, 27.0);
                let known: Vec<_> = d.modes.iter().filter(|m| matches!(m.id.as_str(), "cool" | "heat" | "off" | "auto")).take(4).collect();
                let bw = (w - 16.0 - 5.0 * (known.len().max(1) - 1) as f32) / known.len().max(1) as f32;
                for (i, m) in known.into_iter().enumerate() {
                    let at = x + 8.0 + i as f32 * (bw + 5.0);
                    self.key(l, at, y + 124.0, bw, 29.0, &m.name, 11.5, d.mode.as_ref() == Some(&m.id), Act::Do { device: id.into(), action: Action::Mode(m.id.clone()) });
                }
            }
            _ => {
                if let Some(t) = d.target {
                    let unit = if d.kind == "humidifier" { Some("%") } else { d.unit.as_deref() };
                    self.big_stepper(l, id, x + 10.0, y + 86.0, w - 20.0, 38.0, 25.0, &with_unit(&number(t), unit));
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
    fn big_stepper(&mut self, l: &Look, id: &str, x: f32, y: f32, w: f32, side: f32, size: f32, value: &str) {
        for (xx, icon, up) in [(x, "minus", false), (x + w - side, "plus", true)] {
            self.put(xx, y, side, side, Draw::Tile { color: l.key, radius: side / 2.0, raised: true, glow: None }, Some(Act::Step { device: id.into(), up }));
            self.icon(xx, y, side, side, icon, side * 0.53, l.text);
        }
        // as large as it fits between them
        let room = w - 2.0 * side - 6.0;
        let fits = |size: f32| measure(value, font(size, 600, self.s)) as f32 / self.s <= room - 2.0;
        let size = [1.0, 0.92, 0.84, 0.76, 0.68].into_iter().map(|k| size * k).find(|s| fits(*s)).unwrap_or(size * 0.6);
        self.centered(x + side + 3.0, y - 4.0, room, side + 8.0, value, size, 600, l.text);
    }

    /// Everything one device can do. Returns where it ends.
    pub fn page(&mut self, p: &Palette, now: &Now, id: &str, d: &Device) -> f32 {
        let usable = d.available && now.reaches(id);
        let mid = self.w / 2.0;
        let mut y = 8.0;
        if !usable {
            self.centered(16.0, y, self.w - 32.0, 60.0, if d.available { "Home Assistant is not reached" } else { "Not available" }, 13.0, 400, p.text_dim);
            return y + 70.0;
        }
        let run = |name: &'static str| Act::Do { device: id.into(), action: Action::Press(name) };
        let hue = hues(p, id, d);
        let l = look(p, hue, false, true);
        // what is chosen has the color of the device here
        let p = &in_its_color(p, l.fill);
        let on = d.on == Some(true);
        let has = |what: &str| can(d, what);
        let level = tiles::level(d).filter(|_| d.kind != "media_player" && !(d.kind == "fan" && !cards::speeds(d).is_empty()));
        if d.kind == "media_player" && !matches!(d.state.as_deref(), Some("off" | "standby") | None) {
            return self.music(p, now, id, d, &l, y) + 8.0;
        }
        if d.kind == "camera" {
            return self.camera(p, now, id, &l, y);
        }
        if let Some((level, low)) = level {
            let (w, h) = (112.0, 250.0);
            let fill = look(p, hue, true, true).back;
            self.put(mid - w / 2.0, y, w, h, Draw::Tall { level, low, back: p.card, fill, radius: 30.0 }, Some(Act::Slide { device: id.into(), level, done: true }));
            let over = if level as f32 / 100.0 * h > 42.0 { 0xffffff } else { p.text };
            self.icon(mid - w / 2.0, y + h - 60.0, w, 36.0, device_icon(d), 32.0, over);
            y += h + 6.0;
            let text = match d.kind.as_str() {
                "number" | "input_number" => with_unit(&number(d.target.unwrap_or(0.0)), d.unit.as_deref()),
                "light" if !on => "Off".into(),
                _ => format!("{level}%"),
            };
            self.centered(16.0, y, self.w - 32.0, 30.0, &text, 19.0, 600, p.text);
            y += 40.0;
        } else if d.kind == "climate" {
            let edge = if self.w < 340.0 { 28.0 } else { 60.0 };
            self.set_point(&l, id, d, edge, y + 12.0, self.w - 2.0 * edge, 48.0, 36.0);
            y += 80.0;
        } else if let Some(t) = d.target.filter(|_| d.kind != "humidifier" || on) {
            let unit = if d.kind == "humidifier" { Some("%") } else { d.unit.as_deref() };
            let edge = if self.w < 340.0 { 28.0 } else { 60.0 };
            self.big_stepper(&l, id, edge, y + 12.0, self.w - 2.0 * edge, 48.0, 36.0, &with_unit(&number(t), unit));
            y += 80.0;
        }
        match d.kind.as_str() {
            "light" => {
                let colors = cards::swatches(d);
                let n = colors.len() as f32;
                for (i, (color, action, chosen)) in colors.into_iter().enumerate() {
                    self.put(mid - n * 23.0 + i as f32 * 46.0, y, 46.0, 40.0, Draw::Swatch { color, chosen: chosen && on }, Some(Act::Do { device: id.into(), action }));
                }
                y += if n > 0.0 { 50.0 } else { 0.0 };
            }
            "sensor" => {
                self.centered(16.0, y, self.w - 32.0, 60.0, &reading(d).unwrap_or_else(|| "Unknown".into()), 27.0, 600, p.text);
                y += 70.0;
            }
            "weather" => y = self.sky(p, d, l.icon, y),
            "binary_sensor" | "event" => {
                self.centered(16.0, y, self.w - 32.0, 60.0, &word(d), 24.0, 600, p.text);
                y += 70.0;
            }
            "scene" | "script" | "button" | "input_button" => {
                let (label, face) = if now.ran == Some(id) { ("Done", Face::Usual) } else { ("Run", Face::Chosen) };
                self.button(p, 28.0, y, self.w - 56.0, 42.0, label, face, 10.0, run("run"));
                y += 54.0;
            }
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
            "lock" => {
                let locked = matches!(d.state.as_deref(), Some("locked" | "locking"));
                self.icon(16.0, y, self.w - 32.0, 70.0, if locked { "lock" } else { "lock-open-variant" }, 56.0, l.icon);
                y += 84.0;
                let (label, act) = if locked { ("Unlock", run("unlock")) } else { ("Lock", run("lock")) };
                self.button(p, 28.0, y, self.w - 56.0, 40.0, label, if d.state.is_some() { Face::Usual } else { Face::Off }, 10.0, act);
                y += 50.0;
            }
            "switch" | "input_boolean" => {
                self.icon(16.0, y, self.w - 32.0, 80.0, device_icon(d), 60.0, if on { l.icon } else { p.text_faint });
                y += 90.0;
            }
            _ => {
                self.at = (28.0, self.w - 56.0);
                y = self.controls(p, id, d, on, &has, y, true);
                self.at = (60.0, self.w - 84.0);
            }
        }
        y + 8.0
    }
}
