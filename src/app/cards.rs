//! What a room's panel shows for each kind of device.

use crate::app::lists::List;
use crate::app::look;
use crate::app::panel::{Act, Draw, Maker};
use crate::app::pictures::Art;
use crate::app::text::{font, measure, Align};
use crate::app::theme::Palette;
use std::sync::Arc;
use windowsill::core::appearance::{clear, mix};
use windowsill::core::glyph;
use windowsill::core::home::{amount, cover_word, number, reading, short_name, to_level, with_unit, word};
use windowsill::core::protocol::{Action, Device};
use windowsill::core::tiles;

/// The colours of the mock-ups: name, colour, and the colour temperature for lights without colours.
const SWATCHES: [(u32, Option<u32>); 5] = [(0xffb454, Some(2700)), (0xfff4e0, Some(4000)), (0x4f8cff, None), (0x2fc4b2, None), (0xff6fa8, None)];
const COOL: (u32, Option<u32>) = (0xdcebff, Some(6000));

/// Kinds that are a single button.
pub fn is_chip(d: &Device) -> bool {
    matches!(d.kind.as_str(), "scene" | "script" | "button" | "input_button" | MACRO)
}

/// The kind of a button that the user put together (src/app/buttons.rs).
pub const MACRO: &str = "macro";

/// What the cards need to know beside the devices.
pub struct Room<'a> {
    pub name: &'a str,
    pub online: bool,
    /// The scene or button that was just pressed.
    pub ran: Option<&'a str>,
    pub art: &'a [(String, Arc<Art>)],
}

pub fn device_icon(d: &Device) -> &str {
    let on = d.on == Some(true);
    let usual = match (d.kind.as_str(), on) {
        ("light", _) => "lightbulb",
        ("switch", _) => "power-socket-us",
        ("fan", _) => "fan",
        ("climate", _) => "thermostat",
        ("humidifier", _) => "air-humidifier",
        ("media_player", _) => "speaker",
        ("cover", _) => "blinds",
        ("valve", _) => "valve",
        ("lock", _) => "lock",
        ("vacuum", _) => "robot-vacuum",
        ("select" | "input_select", _) => "format-list-bulleted",
        ("number" | "input_number", _) => "ray-vertex",
        ("sensor", _) => "gauge",
        ("binary_sensor", _) => "circle-outline",
        ("event", _) => "bell-ring-outline",
        ("camera", _) => "cctv",
        ("weather", _) => crate::app::weather::icon(d.state.as_deref().unwrap_or("")),
        ("input_boolean", true) => "toggle-switch",
        ("input_boolean", false) => "toggle-switch-off-outline",
        _ => "gesture-tap",
    };
    glyph::known(d.icon.as_deref(), usual)
}

pub fn rgb(hex: &str) -> Option<u32> {
    u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()
}

fn close_color(a: u32, b: u32) -> bool {
    [16, 8, 0].iter().all(|s| (a >> s & 0xff).abs_diff(b >> s & 0xff) < 14)
}

/// The swatches of a light, and which one it shows.
pub fn swatches(d: &Device) -> Vec<(u32, Action, bool)> {
    let shown = d.color.as_deref().and_then(rgb);
    let list: Vec<(u32, Option<u32>)> = match (d.can_color, d.can_temp) {
        (true, _) => SWATCHES.to_vec(),
        (false, true) => vec![SWATCHES[0], SWATCHES[1], COOL],
        _ => vec![],
    };
    list.into_iter()
        .map(|(c, kelvin)| match kelvin.filter(|_| d.can_temp) {
            Some(k) => {
                let k = k.clamp(d.min_kelvin.unwrap_or(k), d.max_kelvin.unwrap_or(k).max(d.min_kelvin.unwrap_or(k)));
                (c, Action::Kelvin(k), d.kelvin.is_some_and(|now| now.abs_diff(k) < 150))
            }
            None => (c, Action::Color(c), d.kelvin.is_none() && shown.is_some_and(|now| close_color(now, c))),
        })
        .collect()
}

/// All whites and colors a light can have, and which one it shows.
pub fn colors(d: &Device) -> [Vec<(u32, Action, bool)>; 2] {
    const WHITES: [(u32, u32); 4] = [(0xffb454, 2700), (0xffdcae, 3400), (0xfff4e0, 4500), (0xdcebff, 6200)];
    const COLORS: [u32; 6] = [0xff5a4f, 0xffa02e, 0x4fd16a, 0x2fc4b2, 0x4f8cff, 0xb45cff];
    let whites = WHITES.iter().filter(|_| d.can_temp).map(|(c, k)| {
        let k = (*k).clamp(d.min_kelvin.unwrap_or(*k), d.max_kelvin.unwrap_or(*k).max(d.min_kelvin.unwrap_or(*k)));
        (*c, Action::Kelvin(k), d.kelvin.is_some_and(|now| now.abs_diff(k) < 300))
    });
    let shown = d.color.as_deref().and_then(rgb).filter(|_| d.kelvin.is_none());
    let colors = COLORS.iter().filter(|_| d.can_color).map(|c| (*c, Action::Color(*c), shown.is_some_and(|now| close_color(now, *c))));
    [whites.collect(), colors.collect()]
}

/// The color a light has now.
pub fn color_now(d: &Device) -> u32 {
    match (d.kelvin, d.color.as_deref().and_then(rgb)) {
        (None, Some(c)) => c,
        (Some(k), _) if k > 5500 => 0xdcebff,
        (Some(k), _) if k > 3800 => 0xfff4e0,
        _ => 0xffb454,
    }
}

/// The switch of a device: on or off. None: it has no switch.
pub fn switch(d: &Device) -> Option<bool> {
    match d.kind.as_str() {
        "media_player" => {
            let on = !matches!(d.state.as_deref(), Some("off" | "standby") | None);
            let can = |n: &str| d.can.iter().any(|c| c == n);
            can(if on { "turn_off" } else { "turn_on" }).then_some(on)
        }
        "light" | "fan" | "switch" | "input_boolean" | "humidifier" => Some(d.on == Some(true)),
        _ => None,
    }
}

/// The line under the name.
pub fn sub(d: &Device) -> String {
    if !d.available {
        return "Not available".into();
    }
    let now = d.current.map(|c| with_unit(&number(c), d.unit.as_deref()));
    match d.kind.as_str() {
        "climate" => match now {
            Some(t) => format!("{}, now {t}", word(d)),
            None => word(d),
        },
        "media_player" => match &d.title {
            Some(t) => format!("{}: {t}", word(d)),
            None => word(d),
        },
        "volume" if d.muted == Some(true) => "Muted".into(),
        "volume" => format!("{}%", d.level.unwrap_or(0)),
        "cover" => cover_word(d),
        "valve" | "lock" | "vacuum" | "binary_sensor" | "event" | MACRO => word(d),
        "camera" => "Camera".into(),
        "weather" => match now {
            Some(t) => format!("{t}, {}", word(d)),
            None => word(d),
        },
        "sensor" => reading(d).unwrap_or_else(|| "Unknown".into()),
        "select" | "input_select" => d.mode.as_ref().map(|m| mode_name(d, m)).unwrap_or_else(|| "Nothing chosen".into()),
        "number" | "input_number" => d.target.map(|t| amount(d, t)).unwrap_or_else(|| "Unknown".into()),
        _ => {
            let on = match d.on {
                Some(true) => "On",
                Some(false) => "Off",
                None => "Unknown",
            };
            match now {
                Some(h) => format!("{on}, now {h}"),
                None => on.into(),
            }
        }
    }
}

fn mode_name(d: &Device, id: &str) -> String {
    d.modes.iter().find(|m| m.id == id).map(|m| m.name.clone()).unwrap_or_else(|| id.into())
}

/// Speeds with a button each, for a fan that has only a few.
pub fn speeds(d: &Device) -> Vec<(String, u8)> {
    let n = d.steps.unwrap_or(100);
    let names: &[&str] = match n {
        2 => &["Low", "High"],
        3 => &["Low", "Medium", "High"],
        4 => &["1", "2", "3", "4"],
        _ => return vec![],
    };
    // (rounded down, as Home Assistant names them: 33, 66, 100)
    names.iter().enumerate().map(|(i, l)| (l.to_string(), (100 * (i as u32 + 1) / n) as u8)).collect()
}

/// How a button looks.
#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Usual,
    Chosen,
    /// Nothing to press at the moment.
    Off,
}

impl Maker {
    /// A button with words. `radius` 18: a pill.
    #[allow(clippy::too_many_arguments)]
    pub fn button(&mut self, p: &Palette, x: f32, y: f32, w: f32, h: f32, label: &str, face: Face, radius: f32, act: Act) {
        let (back, text, hot) = match face {
            Face::Chosen => (p.accent, p.on_accent, mix(p.accent, p.text, 0.12)),
            Face::Usual => (look::key(p), p.text, clear(p.text, 0.2)),
            Face::Off => (clear(p.text, 0.04), p.text_faint, clear(p.text, 0.04)),
        };
        self.put(x, y, w, h, Draw::Box { color: back, border: None, radius, hot: Some(hot) }, (face != Face::Off).then_some(act));
        let f = font(13.0, 600, self.s);
        self.put(x + 4.0, y, w - 8.0, h, Draw::Text { text: label.into(), font: f, color: text, align: Align::Center }, None);
    }

    fn icon_button(&mut self, p: &Palette, x: f32, y: f32, w: f32, h: f32, icon: &str, main: bool, act: Option<Act>) {
        let (back, color, hot) = if main { (p.accent, p.on_accent, mix(p.accent, p.text, 0.12)) } else { (p.bg, p.text, p.hover) };
        let color = if act.is_some() { color } else { p.text_faint };
        self.put(x, y, w, h, Draw::Box { color: back, border: None, radius: 6.0, hot: Some(hot) }, act);
        self.icon(x, y, w, h, icon, 20.0, color);
    }

    /// Minus, the value, plus. 128 wide.
    fn stepper(&mut self, p: &Palette, x: f32, y: f32, id: &str, value: &str, usable: bool) {
        for (dx, icon, up) in [(0.0, "minus", false), (92.0, "plus", true)] {
            let act = usable.then(|| Act::Step { device: id.into(), up });
            let look = Draw::Box { color: look::key(p), border: None, radius: 9.0, hot: Some(clear(p.text, 0.2)) };
            self.put(x + dx, y, 36.0, 36.0, look, act);
            self.icon(x + dx, y, 36.0, 36.0, icon, 18.0, if usable { p.text } else { p.text_faint });
        }
        let f = font(if value.chars().count() > 5 { 13.0 } else { 17.0 }, 600, self.s);
        self.put(x + 37.0, y, 54.0, 36.0, Draw::Text { text: value.into(), font: f, color: p.text, align: Align::Center }, None);
    }

    /// A button that opens the list of modes.
    fn dropdown(&mut self, p: &Palette, x: f32, y: f32, w: f32, id: &str, label: &str) {
        let look = Draw::Box { color: look::key(p), border: None, radius: 9.0, hot: Some(clear(p.text, 0.2)) };
        self.put(x, y, w, 34.0, look, Some(Act::List(List::Device(id.into()))));
        self.text(x + 12.0, y, w - 40.0, 34.0, label, 13.0, 400, p.text);
        self.icon(x + w - 30.0, y, 24.0, 34.0, "chevron-down", 17.0, p.text_dim);
    }

    fn slider(&mut self, p: &Palette, x: f32, y: f32, w: f32, id: &str, level: u8, low: u8, label: Option<String>) {
        let room = if label.is_some() { 48.0 } else { 0.0 };
        self.put(x, y, w - room, 28.0, Draw::Slider { level, low, track: clear(p.text, 0.18), fill: p.accent }, Some(Act::Slide { device: id.into(), level, done: true }));
        if let Some(text) = label {
            let f = font(12.0, 400, self.s);
            self.put(x + w - 46.0, y, 46.0, 28.0, Draw::Text { text, font: f, color: p.text_dim, align: Align::Right }, None);
        }
    }

    /// Buttons side by side, over the width of a card.
    fn row(&mut self, p: &Palette, y: f32, id: &str, buttons: Vec<(String, Action, Face)>) {
        let (x, all) = self.at;
        let w = (all - 6.0 * (buttons.len() as f32 - 1.0)) / buttons.len() as f32;
        for (i, (label, action, face)) in buttons.into_iter().enumerate() {
            self.button(p, x + i as f32 * (w + 6.0), y, w, 34.0, &label, face, 6.0, Act::Do { device: id.into(), action });
        }
    }

    /// The devices of a room from `y` on. Returns where they end.
    pub fn devices(&mut self, p: &Palette, room: &Room, devices: &[(String, Device)], mut y: f32) -> f32 {
        let mut i = 0;
        while i < devices.len() {
            if is_chip(&devices[i].1) {
                let n = devices[i..].iter().take_while(|d| is_chip(&d.1)).count();
                y = self.chips(p, room, &devices[i..i + n], y);
                i += n;
            } else {
                y = self.card(p, room, &devices[i].0, &devices[i].1, y);
                i += 1;
            }
        }
        y
    }

    /// Scenes and the like: a pill each, as many in a line as fit.
    fn chips(&mut self, p: &Palette, room: &Room, devices: &[(String, Device)], y: f32) -> f32 {
        let (left, right) = (12.0, self.w - 12.0);
        let (mut x, mut y) = (left, y + 4.0);
        let f = font(13.0, 600, self.s);
        for (id, d) in devices {
            let name = short_name(&d.name, room.name);
            let w = (measure(name, f) as f32 / self.s + 30.0).clamp(48.0, right - left);
            if x + w > right && x > left {
                (x, y) = (left, y + 42.0);
            }
            let face = match room.ran == Some(id.as_str()) {
                _ if !d.available || !room.online => Face::Off,
                true => Face::Chosen,
                false => Face::Usual,
            };
            self.button(p, x, y, w, 36.0, name, face, 18.0, Act::Do { device: id.clone(), action: Action::Press("run") });
            x += w + 6.0;
        }
        y + 46.0
    }

    fn card(&mut self, p: &Palette, room: &Room, id: &str, d: &Device, y: f32) -> f32 {
        let usable = d.available && room.online;
        let on = d.on == Some(true);
        let can = |what: &str| usable && d.can.iter().any(|c| c == what);
        // the card itself comes first, and is as high as what is on it turns out to be
        let back = self.els.len();
        self.put(12.0, y, self.w - 24.0, 52.0, Draw::Box { color: p.card, border: Some(p.line), radius: 12.0, hot: None }, None);
        self.device_icon(p, room, id, d, usable, y);

        let toggle = switch(d);
        let run = |name: &'static str| Act::Do { device: id.into(), action: Action::Press(name) };
        // what stands at the right of the name
        let mut right = self.w - 24.0;
        let state = d.state.as_deref().unwrap_or("");
        match d.kind.as_str() {
            "climate" if d.target.is_some() => {
                right -= 128.0;
                let value = with_unit(&number(d.target.unwrap()), d.unit.as_deref());
                self.stepper(p, right, y + 8.0, id, &value, usable);
            }
            "number" | "input_number" if d.target.is_some() && !by_slider(d) => {
                right -= 128.0;
                self.stepper(p, right, y + 8.0, id, &number(d.target.unwrap()), usable);
            }
            "lock" => {
                let locked = matches!(state, "locked" | "locking");
                right -= 84.0;
                let act = run(if locked { "unlock" } else { "lock" });
                let face = if usable && !state.is_empty() { Face::Usual } else { Face::Off };
                self.button(p, right, y + 9.0, 84.0, 34.0, if locked { "Unlock" } else { "Lock" }, face, 6.0, act);
            }
            "sensor" => {
                let value = reading(d).filter(|v| usable && v.chars().count() <= 10);
                if let Some(v) = &value {
                    let f = font(17.0, 600, self.s);
                    let w = measure(v, f) as f32 / self.s + 4.0;
                    right -= w;
                    self.put(right, y, w, 52.0, Draw::Text { text: v.clone(), font: f, color: p.text, align: Align::Right }, None);
                }
            }
            _ => {
                if let Some(now) = toggle {
                    right -= 52.0;
                    let flip = Act::Do { device: id.into(), action: if now { Action::Off } else { Action::On } };
                    self.put(right, y + 8.0, 52.0, 36.0, Draw::Switch { on: now, enabled: usable }, usable.then_some(flip));
                }
            }
        }
        let width = right - 60.0 - 8.0;
        let name = short_name(&d.name, room.name);
        let color = if d.available { p.text } else { p.text_faint };
        // a value at the right says it all
        if d.kind == "sensor" && right < self.w - 24.0 {
            self.text(60.0, y, width, 52.0, name, 14.0, 600, color);
        } else {
            self.text(60.0, y + 7.0, width, 21.0, name, 14.0, 600, color);
            self.text(60.0, y + 26.0, width, 18.0, &sub(d), 12.0, 400, p.text_dim);
        }

        let mut at = y + 48.0;
        if usable {
            at = self.controls(p, id, d, on, &can, at);
        }
        let h = if at > y + 48.0 { at - y + 2.0 } else { 52.0 };
        self.els[back].r.bottom = self.px(y + h);
        y + h + 6.0
    }

    fn device_icon(&mut self, p: &Palette, room: &Room, id: &str, d: &Device, usable: bool, y: f32) {
        if let Some((_, art)) = room.art.iter().find(|(of, _)| of == id && usable) {
            self.put(20.0, y + 9.0, 34.0, 34.0, Draw::Picture { art: art.clone(), round: crate::app::paint::ALL, radius: 5.0, shade: false }, None);
            return;
        }
        let on = d.on == Some(true);
        let active = on
            || match (d.kind.as_str(), d.state.as_deref().unwrap_or("")) {
                ("binary_sensor", s) => s == "on",
                ("cover" | "valve", s) => matches!(s, "open" | "opening"),
                ("climate", s) => !matches!(s, "off" | ""),
                ("vacuum", s) => s == "cleaning",
                _ => false,
            };
        let color = match (d.kind.as_str(), d.state.as_deref()) {
            _ if !usable => p.text_faint,
            ("lock", Some("unlocked" | "open" | "jammed")) => p.warn,
            _ if active => look::look(p, look::hues(p, id, d), false, true).icon,
            _ => p.text_dim,
        };
        self.icon(24.0, y + 14.0, 24.0, 24.0, device_icon(d), 23.0, color);
    }

    /// The rows under a device's name.
    #[allow(clippy::too_many_arguments)]
    fn controls(&mut self, p: &Palette, id: &str, d: &Device, on: bool, can: &dyn Fn(&str) -> bool, mut at: f32) -> f32 {
        let (left_edge, wide) = self.at;
        let right_edge = left_edge + wide;
        let (x, all) = (left_edge - 8.0, wide + 8.0);
        let press = |name: &'static str| Action::Press(name);
        let chosen = |yes: bool| if yes { Face::Chosen } else { Face::Usual };
        let choice = |m: &mut Maker, at: f32, what: &str| {
            let now = d.mode.as_ref().map(|m| mode_name(d, m)).unwrap_or_else(|| "Choose".into());
            let label = if what.is_empty() { now } else { format!("{what}: {now}") };
            m.dropdown(p, left_edge, at, wide, id, &label);
            at + 40.0
        };
        let state = d.state.as_deref().unwrap_or("");
        match d.kind.as_str() {
            "light" if on => {
                if d.can_dim {
                    let level = d.brightness.unwrap_or(100);
                    self.slider(p, x, at - 2.0, all, id, level, 1, Some(format!("{level}%")));
                    at += 30.0;
                }
                let colors = swatches(d);
                let any = !colors.is_empty();
                for (i, (color, action, chosen)) in colors.into_iter().enumerate() {
                    self.put(50.0 + i as f32 * 42.0, at - 2.0, 38.0, 34.0, Draw::Swatch { color, chosen }, Some(Act::Do { device: id.into(), action }));
                }
                if any {
                    at += 34.0;
                }
            }
            "fan" if on => {
                let steps = speeds(d);
                if can("level") && !steps.is_empty() {
                    let level = d.level.unwrap_or(0);
                    let buttons = steps.into_iter().map(|(label, l)| (label, Action::Level(l), chosen(on && l.abs_diff(level) <= 1))).collect();
                    self.row(p, at, id, buttons);
                    at += 40.0;
                } else if can("level") {
                    let level = d.level.unwrap_or(0);
                    self.slider(p, x, at - 2.0, all, id, level, 0, Some(format!("{level}%")));
                    at += 30.0;
                }
                if !d.modes.is_empty() {
                    at = choice(self, at, "Mode");
                }
            }
            "climate" => {
                if d.modes.len() > 1 {
                    at = choice(self, at, "Mode");
                }
            }
            "humidifier" if on => {
                if let Some(t) = d.target {
                    self.text(left_edge, at, 100.0, 36.0, "Humidity", 13.0, 400, p.text);
                    self.stepper(p, right_edge - 128.0, at, id, &with_unit(&number(t), Some("%")), true);
                    at += 42.0;
                }
                if !d.modes.is_empty() {
                    at = choice(self, at, "Mode");
                }
            }
            "media_player" if !matches!(state, "off" | "standby" | "") => {
                let playing = matches!(state, "playing" | "buffering");
                let keys = can("play") || can("pause") || can("stop") || can("next") || can("previous");
                let mut left = x;
                if keys {
                    let act = |ok: bool, name| ok.then(|| Act::Do { device: id.into(), action: press(name) });
                    let (icon, main) = match playing {
                        true if can("pause") => ("pause", act(true, "pause")),
                        true => ("stop", act(can("stop"), "stop")),
                        false => ("play", act(can("play"), "play")),
                    };
                    self.icon_button(p, left, at, 38.0, 36.0, "skip-previous", false, act(can("previous"), "previous"));
                    self.icon_button(p, left + 40.0, at, 38.0, 36.0, icon, true, main);
                    self.icon_button(p, left + 80.0, at, 38.0, 36.0, "skip-next", false, act(can("next"), "next"));
                    left += 122.0;
                }
                let muted = d.muted == Some(true);
                if can("mute") {
                    let icon = if muted { "volume-off" } else { "volume-high" };
                    self.icon_button(p, left, at, 32.0, 36.0, icon, false, Some(Act::Do { device: id.into(), action: Action::Mute(!muted) }));
                    left += 32.0;
                }
                if let Some(level) = d.level.filter(|_| can("level")) {
                    self.slider(p, left, at + 4.0, right_edge - left, id, level, 0, None);
                }
                if keys || can("mute") || (d.level.is_some() && can("level")) {
                    at += 40.0;
                }
                if d.modes.len() > 1 {
                    at = choice(self, at, "Source");
                }
            }
            "cover" | "valve" => {
                let mut buttons = vec![];
                if can("open") {
                    buttons.push(("Open".to_string(), press("open"), chosen(state == "open")));
                }
                if can("stop") {
                    buttons.push(("Stop".to_string(), press("stop"), Face::Usual));
                }
                if can("close") {
                    buttons.push(("Close".to_string(), press("close"), chosen(state == "closed")));
                }
                if !buttons.is_empty() {
                    self.row(p, at, id, buttons);
                    at += 38.0;
                }
                if let Some(level) = d.level.filter(|_| can("level")) {
                    if let Some(open) = tiles::middle(d) {
                        // (a mark where it is open)
                        let mark = x + 8.0 + (all - 48.0 - 16.0) * open as f32 / 100.0;
                        self.put(mark - 1.0, at + 5.0, 2.0, 18.0, Draw::Box { color: p.text_dim, border: None, radius: 1.0, hot: None }, None);
                    }
                    // (the line under its name says it better than a number)
                    let label = if d.only_tilt().is_some() { String::new() } else { format!("{level}%") };
                    self.slider(p, x, at, all, id, level, 0, Some(label));
                    at += 30.0;
                }
            }
            "volume" => {
                let muted = d.muted == Some(true);
                self.row(p, at, id, vec![(if muted { "Unmute" } else { "Mute" }.to_string(), Action::Mute(!muted), chosen(muted))]);
                at += 40.0;
            }
            "vacuum" => {
                let mut buttons = vec![];
                match state {
                    "cleaning" if can("pause") => buttons.push(("Pause".to_string(), press("pause"), Face::Usual)),
                    "cleaning" if can("stop") => buttons.push(("Stop".to_string(), press("stop"), Face::Usual)),
                    _ if can("start") => buttons.push(("Start".to_string(), press("start"), Face::Usual)),
                    _ => {}
                }
                if can("dock") {
                    buttons.push(("Return to Dock".to_string(), press("dock"), if state == "docked" { Face::Off } else { Face::Usual }));
                }
                if !buttons.is_empty() {
                    self.row(p, at, id, buttons);
                    at += 40.0;
                }
            }
            "select" | "input_select" if !d.modes.is_empty() => at = choice(self, at, ""),
            "number" | "input_number" if by_slider(d) => {
                self.slider(p, x, at - 2.0, all + 8.0, id, to_level(d).unwrap_or(0), 0, None);
                at += 30.0;
            }
            _ => {}
        }
        at
    }
}

/// A number with many steps gets a slider, one with a few minus and plus.
fn by_slider(d: &Device) -> bool {
    match (d.min, d.max, d.step) {
        (Some(min), Some(max), step) => to_level(d).is_some() && (max - min) / step.filter(|s| *s > 0.0).unwrap_or(1.0) > 12.0,
        _ => false,
    }
}
