//! The popup itself: the grid of tiles, the page of one device, and the list to add from.

use crate::app::cards::{self, device_icon, Face, Room};
use crate::app::panel::{Act, Draw, Maker, Which, AMBER, W};
use crate::app::pictures::Art;
use crate::app::text::{font, measure, Align};
use crate::app::theme::Palette;
use std::sync::Arc;
use windowsill::core::appearance::mix;
use windowsill::core::glyph;
use windowsill::core::home::{number, reading, short_name, with_unit, word};
use windowsill::core::protocol::{Action, Device};
use windowsill::core::tiles::{self, Size};

const LEFT: f32 = 14.0;
const GAP: f32 = 10.0;
const CELL: f32 = (W - 2.0 * LEFT - 3.0 * GAP) / 4.0;
const ROUND: f32 = 18.0;
/// Above the first row, for what stands out of its corners.
const TOP: f32 = 7.0;
const DARK: u32 = 0x1a1a1a;

#[derive(Debug, Clone, PartialEq)]
pub struct TileView {
    pub id: String,
    pub size: Size,
    pub name: String,
    /// The same without the name of its room.
    pub short: String,
    pub icon: String,
    /// None: not known yet, or no longer shared.
    pub device: Option<Device>,
}

/// One device to choose from.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub id: String,
    pub device: Device,
    pub added: bool,
}

/// What every tile needs to know.
pub struct Now<'a> {
    pub online: bool,
    pub edit: bool,
    pub ran: Option<&'a str>,
    pub art: &'a [(String, Arc<Art>)],
}

/// The position in cells of a point of the grid.
pub fn cell_at(x: f32, y: f32) -> (f32, f32) {
    ((x - LEFT) / (CELL + GAP), (y - TOP) / (CELL + GAP))
}

fn can(d: &Device, what: &str) -> bool {
    d.can.iter().any(|c| c == what)
}

/// What a click on the icon does. None: it opens the page of the device.
fn tap(id: &str, d: &Device) -> Option<Act> {
    let run = |name: &'static str| Some(Act::Do { device: id.into(), action: Action::Press(name) });
    let state = d.state.as_deref().unwrap_or("");
    if cards::is_chip(d) {
        return run("run");
    }
    match d.kind.as_str() {
        "media_player" if matches!(state, "playing" | "buffering") && can(d, "pause") => return run("pause"),
        "media_player" if state == "paused" && can(d, "play") => return run("play"),
        "lock" if matches!(state, "locked" | "locking") => return Some(Act::Ask { device: id.into() }),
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
        _ => cards::sub(d),
    }
}

/// What sort of device it is, in the list to add from.
fn kind_name(d: &Device) -> &'static str {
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
        "button" | "input_button" => "Button",
        "select" | "input_select" => "Choice",
        "number" | "input_number" => "Number",
        "sensor" | "binary_sensor" => "Sensor",
        _ => "Device",
    }
}

fn is_active(d: &Device) -> bool {
    match (d.kind.as_str(), d.state.as_deref().unwrap_or("")) {
        _ if d.on == Some(true) => true,
        ("binary_sensor", s) => s == "on",
        ("cover" | "valve", s) => matches!(s, "open" | "opening"),
        ("climate", s) => !matches!(s, "off" | ""),
        ("vacuum", s) => s == "cleaning",
        ("lock", s) => matches!(s, "unlocked" | "open" | "jammed"),
        _ => false,
    }
}

/// The colour of a device that is on.
fn glow(p: &Palette, d: &Device) -> u32 {
    match d.kind.as_str() {
        "light" => d.color.as_deref().and_then(cards::rgb).filter(|_| d.can_color && d.kelvin.is_none()).unwrap_or(AMBER),
        "lock" => 0xf0a030,
        "climate" => match d.mode.as_deref().or(d.state.as_deref()) {
            Some("cool" | "dry" | "fan_only") => 0x5cb4ff,
            _ => 0xf09040,
        },
        // (the accent may be dark: what stands on it is `on_accent`)
        _ => p.accent,
    }
}

fn on_glow(p: &Palette, d: &Device) -> u32 {
    if matches!(d.kind.as_str(), "light" | "lock" | "climate") { DARK } else { p.on_accent }
}

impl Maker {
    fn quiet(p: &Palette) -> u32 {
        mix(p.card, p.text, if p.dark { 0.13 } else { 0.10 })
    }

    fn centered(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, size: f32, weight: u16, color: u32) {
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
        let hot = act.as_ref().map(|_| mix(back, color, 0.14));
        self.put(x, y, side, side, Draw::Box { color: back, border: None, radius: side / 2.0, hot }, act);
        self.icon(x, y, side, side, icon, size, color);
    }

    /// The tiles from the top of the body on. Returns where they end.
    pub fn grid(&mut self, p: &Palette, now: &Now, all: &[TileView]) -> f32 {
        let (at, rows) = tiles::pack(&all.iter().map(|t| t.size).collect::<Vec<_>>());
        let place = |i: usize| {
            let ((c, r), (w, h)) = (at[i], all[i].size.cells());
            let (w, h) = (w as f32, h as f32);
            (LEFT + c as f32 * (CELL + GAP), TOP + r as f32 * (CELL + GAP), w * CELL + (w - 1.0) * GAP, h * CELL + (h - 1.0) * GAP)
        };
        for (i, t) in all.iter().enumerate() {
            self.tile = Some(i);
            let first = self.els.len();
            self.one(p, now, t, place(i));
            if now.edit {
                // every part of it is a handle now
                self.els[first..].iter_mut().for_each(|e| e.act = None);
                self.els[first].act = Some(Act::Grab { device: t.id.clone() });
            }
        }
        if now.edit {
            // (after all tiles: they stand out over the neighbours)
            for (i, t) in all.iter().enumerate() {
                self.tile = Some(i);
                let (x, y, w, h) = place(i);
                let (back, color) = if p.dark { (0xdfe4ea, 0x111111) } else { (0x4a5058, 0xffffff) };
                self.round(x - 7.0, y - 7.0, 24.0, "minus", 16.0, back, color, Some(Act::Remove { device: t.id.clone() }));
                if t.device.as_ref().is_some_and(|d| tiles::sizes(d).len() > 1) {
                    self.round(x + w - 17.0, y + h - 17.0, 24.0, "arrow-expand", 14.0, p.accent, p.on_accent, Some(Act::Resize { device: t.id.clone() }));
                }
            }
        }
        self.tile = None;
        TOP + rows as f32 * (CELL + GAP) + 4.0
    }

    fn one(&mut self, p: &Palette, now: &Now, t: &TileView, (x, y, w, h): (f32, f32, f32, f32)) {
        let id = t.id.as_str();
        let plain = Draw::Box { color: p.card, border: Some(p.line), radius: ROUND, hot: Some(p.card_hover) };
        let Some(d) = &t.device else {
            self.put(x, y, w, h, plain, None);
            let icon = glyph::known(Some(&t.icon), "help-circle-outline").to_string();
            if t.size == Size::Small || t.size == Size::Tall {
                self.icon(x, y + h - CELL + 9.0, w, 28.0, &icon, 25.0, p.text_faint);
                self.label(x, y + h - 36.0, w, &t.short, p.text_faint);
            } else {
                self.round(x + 10.0, y + 18.0, 40.0, &icon, 22.0, Self::quiet(p), p.text_faint, None);
                self.named(p, x + 58.0, y, w - 66.0, &t.name, if now.online { "Not shared" } else { "Waiting" }, p.text_faint);
            }
            return;
        };
        let usable = d.available && now.online;
        let ran = now.ran == Some(id);
        let active = usable && (is_active(d) || ran);
        let tap = tap(id, d).filter(|_| usable);
        let open = Act::Open { device: id.into() };
        let level = tiles::level(d);
        let icon = device_icon(d).to_string();
        match t.size {
            Size::Small => {
                let (back, front) = match (active, p.dark) {
                    (false, _) => (p.card, if usable { p.text } else { p.text_faint }),
                    (true, true) => (0xffffff, mix(glow(p, d), 0x000000, if d.kind == "light" { 0.25 } else { 0.45 })),
                    (true, false) => (mix(p.card, glow(p, d), 0.34), mix(glow(p, d), 0x000000, 0.55)),
                };
                let words = if active { DARK } else if usable { p.text } else { p.text_faint };
                self.put(x, y, w, h, Draw::Box { color: back, border: Some(if active { back } else { p.line }), radius: ROUND, hot: Some(if active { mix(back, 0x808080, 0.12) } else { p.card_hover }) }, Some(tap.unwrap_or(open)));
                // a reading is worth more than an icon
                match reading(d).filter(|_| usable && d.kind == "sensor") {
                    Some(v) => {
                        let f = [19.0, 16.0, 13.0, 11.0].into_iter().find(|s| measure(&v, font(*s, 600, self.s)) as f32 / self.s <= w - 10.0).unwrap_or(11.0);
                        self.centered(x + 4.0, y + 8.0, w - 8.0, 30.0, &v, f, 600, words);
                    }
                    None => self.icon(x, y + 9.0, w, 28.0, &icon, 25.0, front),
                }
                self.label(x, y + 40.0, w, &t.short, words);
            }
            Size::Tall => {
                // (one that is not available may not say that it has a level)
                let usable = usable && level.is_some();
                let (level, low) = level.unwrap_or((0, 0));
                let shown = if usable { level } else { 0 };
                let fill = if p.dark { 0xffffff } else { mix(p.accent, 0xffffff, 0.45) };
                self.put(x, y, w, h, Draw::Tall { level: shown, low, back: p.card, fill, radius: ROUND }, usable.then(|| Act::Slide { device: id.into(), level, done: true }));
                // what the slider has reached is drawn dark
                let over = |from_bottom: f32| if shown as f32 / 100.0 * h > from_bottom { DARK } else if usable { p.text } else { p.text_faint };
                let icon = match d.kind.as_str() {
                    "media_player" => if d.muted == Some(true) { "volume-off".to_string() } else { "volume-high".to_string() },
                    _ => icon,
                };
                self.icon(x, y + h - 68.0, w, 28.0, &icon, 25.0, over(54.0));
                self.label(x, y + h - 36.0, w, &t.short, over(24.0));
            }
            _ => {
                let large = t.size == Size::Large;
                let chip = cards::is_chip(d);
                self.put(x, y, w, h, plain, Some(if chip { tap.clone().unwrap_or(open.clone()) } else { open.clone() }));
                let top = if large { y + 12.0 } else { y + (h - 40.0) / 2.0 };
                let art = now.art.iter().find(|a| a.0 == id && usable).map(|a| a.1.clone());
                match art {
                    Some(a) => self.put(x + 10.0, top, 40.0, 40.0, Draw::Picture(a), Some(tap.clone().unwrap_or(open))),
                    None => {
                        let (back, front) = if active { (glow(p, d), on_glow(p, d)) } else { (Self::quiet(p), if usable { p.text } else { p.text_faint }) };
                        self.round(x + 10.0, top, 40.0, &icon, 22.0, back, front, tap);
                    }
                }
                let state = if ran { "Done".to_string() } else { brief(d) };
                let color = if usable { p.text } else { p.text_faint };
                let (name, state) = match d.kind.as_str() {
                    // what plays comes first
                    "media_player" if d.title.is_some() && usable => (state, t.name.clone()),
                    _ => (t.name.clone(), state),
                };
                let (tx, tw) = (x + 58.0, w - 66.0);
                if d.kind == "sensor" && usable && state.chars().count() <= 10 {
                    self.text(tx, top - 4.0, tw, 26.0, &state, 17.0, 600, color);
                    self.text(tx, top + 21.0, tw, 18.0, &t.short, 12.0, 400, p.text_dim);
                } else {
                    self.named(p, tx, top - (CELL - 40.0) / 2.0, tw, &name, &state, color);
                }
                if large && usable {
                    self.large(p, id, d, x, y);
                }
            }
        }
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
    fn named(&mut self, p: &Palette, x: f32, y: f32, w: f32, name: &str, state: &str, color: u32) {
        let lines = self.lines(name, 13.0, 600, w);
        let mut at = y + (CELL - 17.0 * (lines.len() + 1) as f32) / 2.0;
        for l in lines.iter() {
            self.text(x, at, w, 17.0, l, 13.0, 600, color);
            at += 17.0;
        }
        self.text(x, at, w, 17.0, state, 12.0, 400, p.text_dim);
    }

    /// The lower half of a large tile: the controls of its kind.
    fn large(&mut self, p: &Palette, id: &str, d: &Device, x: f32, y: f32) {
        let w = 2.0 * CELL + GAP;
        let (q, on) = (Self::quiet(p), d.on == Some(true));
        let act = |ok: bool, name: &'static str| ok.then(|| Act::Do { device: id.into(), action: Action::Press(name) });
        let state = d.state.as_deref().unwrap_or("");
        let slider = |m: &mut Maker, y: f32| {
            if let Some((level, low)) = tiles::level(d) {
                m.put(x + 8.0, y, w - 16.0, 28.0, Draw::Slider { level, low }, Some(Act::Slide { device: id.into(), level, done: true }));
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
                for (dx, side, icon, size, a) in [(14.0, 36.0, "skip-previous", 24.0, act(live && can(d, "previous"), "previous")), (w / 2.0 - 23.0, 46.0, icon, 34.0, main), (w - 50.0, 36.0, "skip-next", 24.0, act(live && can(d, "next"), "next"))] {
                    let color = if a.is_some() { p.text } else { p.text_faint };
                    self.round(x + dx, y + 85.0 - side / 2.0 + 1.0, side, icon, size, p.card, color, a);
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
                    for (i, (label, l)) in steps.into_iter().enumerate() {
                        let face = if l.abs_diff(level) <= 1 { Face::Chosen } else { Face::Usual };
                        let label = if label == "Medium" { "Med" } else { &label };
                        self.button(p, x + 10.0 + i as f32 * (bw + 5.0), y + 88.0, bw, 38.0, label, face, 10.0, Act::Do { device: id.into(), action: Action::Level(l) });
                    }
                }
            }
            "cover" | "valve" => {
                let bw = (w - 20.0 - 10.0) / 3.0;
                for (i, (icon, name)) in [("arrow-up", "open"), ("stop", "stop"), ("arrow-down", "close")].into_iter().enumerate() {
                    let (xx, a) = (x + 10.0 + i as f32 * (bw + 5.0), act(can(d, name), name));
                    let color = if a.is_some() { p.text } else { p.text_faint };
                    self.put(xx, y + 72.0, bw, 38.0, Draw::Box { color: q, border: None, radius: 10.0, hot: a.as_ref().map(|_| mix(q, p.text, 0.12)) }, a);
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
                    let color = if a.is_some() { p.text } else { p.text_faint };
                    self.round(x + dx, y + 84.0, 46.0, icon, 24.0, q, color, a);
                }
            }
            _ => {
                if let Some(t) = d.target {
                    let unit = if d.kind == "humidifier" { Some("%") } else { d.unit.as_deref() };
                    let value = with_unit(&number(t), unit);
                    self.big_stepper(p, id, x + 10.0, y + 86.0, w - 20.0, 38.0, 25.0, &value);
                } else if let (Some(low), Some(high)) = (d.low, d.high) {
                    let t = |v: f64| with_unit(&number(v), d.unit.as_deref());
                    self.centered(x + 8.0, y + 86.0, w - 16.0, 38.0, &format!("{} to {}", t(low), t(high)), 18.0, 600, p.text);
                }
            }
        }
    }

    fn big_stepper(&mut self, p: &Palette, id: &str, x: f32, y: f32, w: f32, side: f32, size: f32, value: &str) {
        let q = Self::quiet(p);
        for (xx, icon, up) in [(x, "minus", false), (x + w - side, "plus", true)] {
            self.round(xx, y, side, icon, side * 0.53, q, p.text, Some(Act::Step { device: id.into(), which: Which::Target, up }));
        }
        let size = if value.chars().count() > 5 { size * 0.62 } else { size };
        self.centered(x + side + 2.0, y - 4.0, w - 2.0 * side - 4.0, side + 8.0, value, size, 600, p.text);
    }

    /// Everything one device can do. Returns where it ends.
    pub fn page(&mut self, p: &Palette, now: &Now, room: &Room, id: &str, d: &Device) -> f32 {
        let usable = d.available && now.online;
        let mid = W / 2.0;
        let mut y = 8.0;
        if !usable {
            self.centered(16.0, y, W - 32.0, 60.0, if d.available { "Home Assistant is not reached" } else { "Not available" }, 13.0, 400, p.text_dim);
            return y + 70.0;
        }
        let run = |name: &'static str| Act::Do { device: id.into(), action: Action::Press(name) };
        let on = d.on == Some(true);
        let has = |what: &str| can(d, what);
        let level = tiles::level(d).filter(|_| d.kind != "media_player" && !(d.kind == "fan" && !cards::speeds(d).is_empty()));
        if let Some((_, art)) = now.art.iter().find(|a| a.0 == id) {
            self.put(mid - 68.0, y, 136.0, 136.0, Draw::Picture(art.clone()), None);
            y += 148.0;
        }
        if let Some((level, low)) = level {
            let (w, h) = (112.0, 250.0);
            let fill = if d.kind == "light" { glow(p, d) } else { mix(p.accent, 0xffffff, if p.dark { 0.0 } else { 0.35 }) };
            self.put(mid - w / 2.0, y, w, h, Draw::Tall { level, low, back: p.card, fill, radius: 30.0 }, Some(Act::Slide { device: id.into(), level, done: true }));
            let over = if level as f32 / 100.0 * h > 42.0 { DARK } else { p.text };
            self.icon(mid - w / 2.0, y + h - 60.0, w, 36.0, device_icon(d), 32.0, over);
            y += h + 6.0;
            let text = match d.kind.as_str() {
                "number" | "input_number" => with_unit(&number(d.target.unwrap_or(0.0)), d.unit.as_deref()),
                "light" if !on => "Off".into(),
                _ => format!("{level}%"),
            };
            self.centered(16.0, y, W - 32.0, 30.0, &text, 19.0, 600, p.text);
            y += 40.0;
        } else if let Some(t) = d.target.filter(|_| d.kind != "humidifier" || on) {
            let unit = if d.kind == "humidifier" { Some("%") } else { d.unit.as_deref() };
            self.big_stepper(p, id, 60.0, y + 12.0, W - 120.0, 48.0, 36.0, &with_unit(&number(t), unit));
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
                self.centered(16.0, y, W - 32.0, 60.0, &reading(d).unwrap_or_else(|| "Unknown".into()), 27.0, 600, p.text);
                y += 70.0;
            }
            "binary_sensor" => {
                self.centered(16.0, y, W - 32.0, 60.0, &word(d), 24.0, 600, p.text);
                y += 70.0;
            }
            "scene" | "script" | "button" | "input_button" => {
                let (label, face) = if now.ran == Some(id) { ("Done", Face::Usual) } else { ("Run", Face::Chosen) };
                self.button(p, 28.0, y, W - 56.0, 42.0, label, face, 10.0, run("run"));
                y += 54.0;
            }
            "lock" => {
                let locked = matches!(d.state.as_deref(), Some("locked" | "locking"));
                self.icon(16.0, y, W - 32.0, 70.0, if locked { "lock" } else { "lock-open-variant" }, 56.0, if locked { p.text } else { p.warn });
                y += 84.0;
                if room.ask == Some(id) {
                    self.centered(16.0, y - 4.0, W - 32.0, 24.0, &format!("Unlock {}?", d.name), 13.0, 600, p.text);
                    y += 26.0;
                    let w = (W - 62.0) / 2.0;
                    self.button(p, 28.0, y, w, 40.0, "Unlock", Face::Chosen, 10.0, run("unlock"));
                    self.button(p, 34.0 + w, y, w, 40.0, "Cancel", Face::Usual, 10.0, Act::NotNow);
                } else {
                    let (label, act) = if locked { ("Unlock", Act::Ask { device: id.into() }) } else { ("Lock", run("lock")) };
                    self.button(p, 28.0, y, W - 56.0, 40.0, label, if d.state.is_some() { Face::Usual } else { Face::Off }, 10.0, act);
                }
                y += 50.0;
            }
            "switch" | "input_boolean" => {
                self.icon(16.0, y, W - 32.0, 80.0, device_icon(d), 60.0, if on { p.accent } else { p.text_faint });
                y += 90.0;
            }
            _ => {
                self.at = (28.0, W - 56.0);
                y = self.controls(p, id, d, on, &has, y, true);
                self.at = (60.0, W - 84.0);
            }
        }
        y + 8.0
    }

    /// The shared devices, to add and to take away. Returns where they end.
    pub fn choices(&mut self, p: &Palette, online: bool, groups: &[(String, Vec<Choice>)], filter: &str) -> f32 {
        let mut y = 2.0;
        let total: usize = groups.iter().map(|g| g.1.len()).sum();
        if total == 0 {
            let text = match (filter.is_empty(), online) {
                (false, _) => "Nothing has that name",
                (true, true) => "Nothing is shared with this PC yet",
                (true, false) => "The devices appear once Home Assistant is reached",
            };
            self.centered(16.0, y + 10.0, W - 32.0, 24.0, text, 13.0, 400, p.text);
            if filter.is_empty() && online {
                self.centered(16.0, y + 32.0, W - 32.0, 22.0, "In Home Assistant, open Windowsill and share a room", 12.0, 400, p.text_dim);
            }
            return y + 70.0;
        }
        for (room, list) in groups {
            self.text(18.0, y, W - 36.0, 24.0, room, 12.0, 600, p.text_dim);
            y += 26.0;
            for c in list {
                self.put(LEFT, y, W - 2.0 * LEFT, 50.0, Draw::Box { color: p.card, border: Some(p.line), radius: 11.0, hot: Some(p.card_hover) }, Some(Act::Toggle { device: c.id.clone() }));
                self.round(24.0, y + 8.0, 34.0, device_icon(&c.device), 19.0, Self::quiet(p), p.text, None);
                self.text(68.0, y + 6.0, W - 136.0, 20.0, short_name(&c.device.name, room), 13.0, 600, p.text);
                self.text(68.0, y + 25.0, W - 136.0, 18.0, kind_name(&c.device), 12.0, 400, p.text_dim);
                if c.added {
                    self.icon(W - 58.0, y + 9.0, 32.0, 32.0, "check", 21.0, p.ok);
                } else {
                    self.round(W - 57.0, y + 10.0, 30.0, "plus", 19.0, p.accent, p.on_accent, None);
                }
                y += 56.0;
            }
            y += 6.0;
        }
        y + 4.0
    }
}
