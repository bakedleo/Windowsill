//! The cards of this PC on the popup: picture, sound and power.

use crate::app::lists::List;
use crate::app::look::Look;
use crate::app::panel::{Act, Draw, Maker};
use crate::app::text::{font, measure};
use crate::app::theme::Palette;
use crate::app::tiles::TileView;
use windowsill::core::appearance::clear;
use windowsill::core::card::{Card, Part, Picture};
use windowsill::core::home::amount;
use windowsill::core::picture::Way;
use windowsill::core::protocol::{Action, Device};
use windowsill::core::tiles::level;

/// A card with what is on it.
#[derive(Debug, Clone, PartialEq)]
pub struct CardView {
    pub card: Card,
    /// Its controls, each as the device it is. None: there is none like it, or it is not known yet.
    pub parts: Vec<(Part, String, Option<Device>)>,
    /// The monitor it is about.
    pub monitor: String,
}

/// The mode a device is in, for people.
pub fn chosen(d: &Device) -> String {
    d.mode.as_ref().and_then(|m| d.modes.iter().find(|x| x.id == *m)).map_or_else(|| "Custom".into(), |m| m.name.clone())
}

impl Maker {
    /// A button that opens a list: what it is about, what is chosen, and an arrow.
    #[allow(clippy::too_many_arguments)]
    pub fn drop(&mut self, l: &Look, (x, y, w, h): (f32, f32, f32, f32), about: &str, now: &str, act: Option<Act>) {
        let ink = if act.is_some() { l.text } else { l.dim };
        self.put(x, y, w, h, Draw::Tile { color: l.key, radius: 11.0, raised: true, glow: None }, act);
        let mut left = x + 11.0;
        let end = x + w - 27.0;
        if !about.is_empty() {
            let wide = measure(about, font(12.0, 400, self.s)) as f32 / self.s + 3.0;
            self.text(left, y, wide, h, about, 12.0, 400, l.dim);
            left += wide + 6.0;
        }
        self.text(left, y, end - left, h, now, 12.5, 600, ink);
        self.icon(x + w - 25.0, y, 18.0, h, "chevron-down", 16.0, ink);
    }

    /// The controls of a card, on a tile whose back is there already.
    pub fn pc_card(&mut self, p: &Palette, l: &Look, t: &TileView, c: &CardView, area: (f32, f32, f32, f32)) {
        match &c.card {
            Card::Picture(of) => self.picture_card(p, l, t, c, of, area),
            Card::Sound { .. } => self.sound_card(p, l, t, c, area),
            Card::Power { .. } => self.power_card(l, t, c, area),
        }
    }

    fn picture_card(&mut self, p: &Palette, l: &Look, t: &TileView, c: &CardView, of: &Picture, (x, y, w, h): (f32, f32, f32, f32)) {
        let preset = c.parts.iter().find(|c| c.0 .0 == "preset");
        let presets = |m: &mut Maker, r: (f32, f32, f32, f32)| {
            if let Some((_, id, d)) = preset {
                let now = d.as_ref().map_or_else(|| "Not available".into(), chosen);
                m.drop(l, r, "Preset", &now, d.is_some().then(|| Act::List(List::Device(id.clone()))));
            }
        };
        let (choose, both) = (of.monitor.is_empty(), of.way.is_none());
        let half = x + w * 0.45;
        let mut at = y + 10.0;
        let mut left = x + 10.0;
        if t.show_icon {
            self.disc(left, at, 34.0, l.disc, &t.icon, 34.0 * crate::app::look::ICON, l.icon, None);
            left += 44.0;
        }
        // beside the name: the monitors, or the presets
        let beside = choose || preset.is_some() && !both;
        let name = if t.own {
            t.name.clone()
        } else if choose {
            "Picture".into()
        } else {
            c.monitor.clone()
        };
        let from = if t.show_name {
            self.text(left, at, if beside { half - left - 6.0 } else { x + w - 10.0 - left }, 34.0, &name, 13.5, 600, l.text);
            half
        } else {
            left
        };
        let first = (from, at + 1.0, x + w - 10.0 - from, 32.0);
        if choose {
            self.drop(l, first, "", &c.monitor, Some(Act::List(List::Monitors(t.key.clone()))));
        } else if !both {
            presets(self, first);
        }
        at += 43.0;
        if of.second_line(preset.is_some()) {
            let mut left = x + 10.0;
            if both {
                for (name, way, wide) in [("NVIDIA", Way::Nvidia, 60.0), ("Windows", Way::Windows, 70.0)] {
                    self.key(l, left, at, wide, 32.0, name, 12.0, of.on_way == way, Act::Way { tile: t.key.clone(), way });
                    left += wide + 4.0;
                }
                left = half;
            }
            presets(self, (left, at, x + w - 10.0 - left, 32.0));
            at += 41.0;
        }
        let bars: Vec<_> = c.parts.iter().filter(|c| c.0 .0 != "preset").collect();
        let n = bars.len() as f32;
        let high = ((y + h - at - 10.0 - 6.0 * (n - 1.0)) / n.max(1.0)).min(46.0);
        for (part, id, d) in bars {
            self.control(p, l, (x + 10.0, at, w - 20.0, high), part.1, id, d.as_ref());
            at += high + 6.0;
        }
    }

    /// A slider of this PC. Without a device it says so.
    fn control(&mut self, p: &Palette, l: &Look, r: (f32, f32, f32, f32), name: &str, id: &str, d: Option<&Device>) {
        match d.and_then(|d| Some((d, level(d)?))).filter(|d| d.0.available) {
            Some((d, at)) => {
                let value = match d.target {
                    Some(t) => amount(d, t),
                    None if d.muted == Some(true) => "Muted".into(),
                    None => format!("{}%", at.0),
                };
                // (a click without a drag offers the usual values)
                self.put(r.0, r.1, r.2, r.3, Draw::Tile { color: clear(l.text, 0.0), radius: 11.0, raised: false, glow: None }, Some(Act::List(List::Device(id.into()))));
                self.bar(p, l, r, name, &value, id, at, crate::app::look::hues(p, id, d));
            }
            None => {
                self.put(r.0, r.1, r.2, r.3, Draw::Tile { color: l.key, radius: 11.0, raised: false, glow: None }, None);
                self.text(r.0 + 11.0, r.1, r.2 - 22.0, r.3, &format!("{name}: not available"), 12.5, 400, l.dim);
            }
        }
    }

    fn sound_card(&mut self, p: &Palette, l: &Look, t: &TileView, c: &CardView, (x, y, w, h): (f32, f32, f32, f32)) {
        let high = |part: &str| if part == "volume" { 42.0 } else { 38.0 };
        let all: f32 = c.parts.iter().map(|c| high(c.0 .0)).sum::<f32>() + 9.0 * (c.parts.len() as f32 - 1.0);
        let mut at = y + (h - all) / 2.0;
        for (part, id, d) in &c.parts {
            let name = if t.show_name { part.1 } else { "" };
            if part.0 == "volume" {
                let muted = d.as_ref().is_some_and(|d| d.muted == Some(true));
                let mute = d.is_some().then(|| Act::Do { device: id.clone(), action: Action::Mute(!muted) });
                self.disc(x + 10.0, at, 42.0, l.key, if muted { "volume-off" } else { "volume-high" }, 22.0, l.text, mute);
                self.control(p, l, (x + 60.0, at, w - 70.0, 42.0), name, id, d.as_ref());
            } else {
                let d = d.as_ref().filter(|d| d.available);
                let now = d.map_or_else(|| "Not available".into(), chosen);
                self.drop(l, (x + 10.0, at, w - 20.0, 38.0), name, &now, d.map(|_| Act::List(List::Device(id.clone()))));
            }
            at += high(part.0) + 9.0;
        }
    }

    fn power_card(&mut self, l: &Look, t: &TileView, c: &CardView, (x, y, w, h): (f32, f32, f32, f32)) {
        let n = c.parts.len();
        let per = if h > 100.0 { 4 } else { n };
        let cell = (w - 8.0) / per as f32;
        let two = c.parts.iter().any(|c| self.lines(c.0 .1, 11.0, 600, cell - 5.0).len() > 1);
        for (i, (part, id, d)) in c.parts.iter().enumerate() {
            let (bx, by) = (x + 4.0 + (i % per) as f32 * cell, y + 4.0 + (i / per) as f32 * 80.0);
            let icon = d.as_ref().and_then(|d| d.icon.as_deref()).unwrap_or("power");
            // (hovered, the box is a little lighter; at rest it is not seen)
            self.put(
                bx,
                by,
                cell - 1.0,
                68.0,
                Draw::Tile { color: clear(l.text, 0.0), radius: 14.0, raised: false, glow: None },
                Some(Act::Do { device: id.clone(), action: Action::Press("run") }),
            );
            let mid = |side: f32| bx + (cell - 1.0 - side) / 2.0;
            match (t.show_icon, t.show_name) {
                (false, true) => {
                    let lines = self.lines(part.1, 12.0, 600, cell - 7.0);
                    for (i, line) in lines.iter().enumerate() {
                        self.centered(bx, by + (68.0 - 16.0 * lines.len() as f32) / 2.0 + 16.0 * i as f32, cell - 1.0, 16.0, line, 12.0, 600, l.text);
                    }
                }
                (_, false) => self.disc(mid(48.0), by + 10.0, 48.0, l.disc, icon, 29.0, l.icon, None),
                _ => {
                    let (disc, first) = if two { (32.0, 38.0) } else { (36.0, 45.0) };
                    self.disc(mid(disc), by + if two { 2.0 } else { 6.0 }, disc, l.disc, icon, disc * crate::app::look::ICON, l.icon, None);
                    for (i, line) in self.lines(part.1, 11.0, 600, cell - 5.0).iter().enumerate() {
                        self.centered(bx, by + first + 13.0 * i as f32, cell - 1.0, 16.0, line, 11.0, 600, l.text);
                    }
                }
            }
        }
    }
}
