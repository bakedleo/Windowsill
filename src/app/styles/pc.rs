//! The cards of this PC in the styles beside the classic one.

use super::apart::{is_apart, Stub};
use super::{corners, key, middle, square, Area, Key, Skin};
use crate::app::lists::List;
use crate::app::look::ICON;
use crate::app::paint::ALL;
use crate::app::panel::{Act, Draw, Maker};
use crate::app::pctiles::{chosen, CardView};
use crate::app::sheet::Face;
use crate::app::text::Align;
use crate::app::tiles::TileView;
use windowsill::core::appearance::clear;
use windowsill::core::card::{Card, Picture};
use windowsill::core::home::amount;
use windowsill::core::picture::Way;
use windowsill::core::protocol::Action;
use windowsill::core::tiles::{level, Style};

/// A slider of this PC.
struct Control<'a> {
    name: &'static str,
    id: &'a str,
    /// Where it is, and how low it goes. None: it is not available.
    at: Option<(u8, u8)>,
    value: String,
    muted: bool,
}

impl Control<'_> {
    fn list(&self) -> Option<Act> {
        self.at.map(|_| Act::List(List::Device(self.id.into())))
    }

    fn nudge(&self, up: bool) -> Option<Act> {
        self.at.map(|a| Act::Nudge { device: self.id.into(), level: a.0, up })
    }

    fn mute(&self) -> Option<Act> {
        self.at.map(|_| Act::Do { device: self.id.into(), action: Action::Mute(!self.muted) })
    }

    fn icon(&self) -> &'static str {
        if self.muted {
            "volume-off"
        } else {
            "volume-high"
        }
    }
}

/// The icon of a slider that has one on it.
fn sign_of(c: &Control) -> &'static str {
    match c.name {
        "Brightness" => "brightness-6",
        "Contrast" => "contrast-circle",
        "Gamma" => "gamma",
        "Vibrance" => "palette",
        _ => c.icon(),
    }
}

fn controls(c: &CardView) -> Vec<Control<'_>> {
    let sliders = c.parts.iter().filter(|p| !matches!(p.0 .0, "preset" | "output" | "input"));
    sliders
        .map(|(part, id, d)| {
            let d = d.as_ref().filter(|d| d.available);
            let (at, muted) = (d.and_then(level), d.is_some_and(|d| d.muted == Some(true)));
            let value = match (at, d.and_then(|d| Some(amount(d, d.target?)))) {
                (None, _) => String::new(),
                (_, Some(v)) => v,
                _ if muted => "Muted".into(),
                (Some(a), _) => format!("{}%", a.0),
            };
            Control { name: part.1, id, at, value, muted }
        })
        .collect()
}

impl Maker {
    pub(super) fn styled_card(&mut self, k: &Skin, t: &TileView, c: &CardView, tile: Area) {
        match &c.card {
            Card::Picture(of) => self.styled_picture(k, t, c, of, tile),
            Card::Sound { .. } => self.styled_sound(k, t, c, tile),
            Card::Power { .. } => self.styled_power(k, t, c, tile),
        }
    }

    /// A field of a split tile, and the line below or beside it.
    fn part(&mut self, k: &Skin, tile: Area, r: Area, act: Option<Act>) {
        self.pane(r, k.key, k.round, corners(tile, r), act);
    }

    fn styled_picture(&mut self, k: &Skin, t: &TileView, c: &CardView, of: &Picture, tile: Area) {
        let split = k.fields();
        let line = k.style == Style::Line;
        let preset = c.parts.iter().find(|c| c.0 .0 == "preset");
        let presets = |m: &mut Maker, r: Area| {
            if let Some((_, id, d)) = preset {
                let now = d.as_ref().map_or_else(|| "Not available".into(), chosen);
                m.dropdown_in(k, tile, r, "Preset", &now, d.is_some().then(|| Act::List(List::Device(id.clone()))));
            }
        };
        let (choose, both) = (of.monitor.is_empty(), of.way.is_none());
        let second = of.second_line(preset.is_some());
        let bars = controls(c);
        let beside = choose || preset.is_some() && !both;
        let name = if t.own {
            t.name.clone()
        } else if choose {
            "Picture".into()
        } else {
            c.monitor.clone()
        };
        let (x, y, w, h) = tile;
        let (pad, gap) = match k.style {
            _ if split => (0.0, self.hair()),
            Style::Line => (0.0, 7.0),
            Style::Display => (10.0, 7.0),
            _ => (12.0, 7.0),
        };
        let (left, wide) = (x + pad, w - 2.0 * pad);
        let head = t.show_icon || t.show_name || beside;
        // the two lines at the top, and the sliders in what is left
        if line {
            self.pane((x, y, w, 5.0), k.track, 0.0, ALL, None);
        }
        let line = if split { 40.0 } else { 34.0 };
        let lines = head as u8 as f32 + second as u8 as f32;
        let mut at = y + if split { 0.0 } else { 10.0 };
        let tall = if bars.is_empty() {
            if split {
                (h - gap * (lines - 1.0)) / lines.max(1.0)
            } else {
                line
            }
        } else {
            line
        };
        if bars.is_empty() && !split {
            at = y + (h - lines * line - (lines - 1.0).max(0.0) * gap) / 2.0;
        }
        let half = x + w * 0.45;
        if k.style == Style::Ticket {
            // (torn off above the sliders)
            let torn = (!bars.is_empty() && lines > 0.0).then(|| Stub { top: true, at: 10.0 + lines * (line + gap) + 1.0, words: false, filled: false, until: None });
            self.ticket(k, tile, torn, None);
        }
        if head {
            let mut from = left;
            if t.show_icon {
                let r = match k.style {
                    _ if split => (x, at, 46.0, tall),
                    Style::Fader => (left, at, 42.0, tall),
                    _ => (left, at, 34.0, tall),
                };
                if k.style == Style::Ticket {
                    self.icon(r.0, r.1, r.2, r.3, &t.icon, 26.0, k.color);
                } else if is_apart(k.style) {
                    self.sign_in(k, middle(r, 34.0), &t.icon, k.style != Style::Fader, false, None);
                } else if split {
                    self.part(k, tile, r, None);
                } else if let Some(back) = k.disc {
                    self.pane(square(r, 34.0), back, k.disc_round(34.0), ALL, None);
                }
                let side = if k.disc.is_none() { 26.0 } else { 34.0 * ICON };
                if !is_apart(k.style) {
                    self.icon(r.0, r.1, r.2, r.3, &t.icon, side, if k.style == Style::Display { k.key_ink } else { k.icon });
                }
                from = r.0 + r.2 + if split { 1.0 } else { 9.0 };
            }
            let end = x + w - pad;
            let to = if beside { half } else { end };
            if t.show_name {
                let r = (from, at, to - from - if beside { gap } else { 0.0 }, tall);
                if split {
                    self.part(k, tile, r, None);
                }
                let inset = if split { 9.0 } else { 0.0 };
                self.aligned((r.0 + inset, r.1, r.2 - inset, r.3), &name, 13.5, if k.style == Style::Ruler { 500 } else { 600 }, k.key_ink, Align::Left);
            }
            if beside {
                let from = if t.show_name { half } else { from };
                let r = (from, at, end - from, tall);
                if choose {
                    self.dropdown_in(k, tile, r, "", &c.monitor, Some(Act::List(List::Monitors(t.key.clone()))));
                } else {
                    presets(self, r);
                }
            }
            at += tall + gap;
        }
        if second {
            let mut from = left;
            if both {
                let room = if preset.is_some() { half - left - gap } else { wide };
                let ways = [("NVIDIA", Way::Nvidia), ("Windows", Way::Windows)];
                let keys: Vec<Key> = ways.into_iter().map(|(name, way)| key(name, "", of.on_way == way, Some(Act::Way { tile: t.key.clone(), way }))).collect();
                self.keys_in(k, &keys, tile, (left, at, room, tall), false);
                from = half;
            }
            if preset.is_some() {
                presets(self, (from, at, x + w - pad - from, tall));
            }
            at += tall + gap;
        }
        if !bars.is_empty() {
            if k.style == Style::Ticket && lines > 0.0 {
                at += 7.0;
            }
            let below = match k.style {
                _ if split => 0.0,
                Style::Ticket => 7.0,
                Style::Line | Style::Display => 9.0,
                _ => 11.0,
            };
            let r = (left, at, wide, y + h - at - below);
            let r = if k.style == Style::Display {
                self.screen(r, None);
                (r.0 + 7.0, r.1 + 6.0, r.2 - 14.0, r.3 - 12.0)
            } else {
                r
            };
            self.levels(k, &bars, tile, r);
        }
    }

    /// The sliders of a card.
    fn levels(&mut self, k: &Skin, all: &[Control], tile: Area, r: Area) {
        let n = all.len() as f32;
        if matches!(k.style, Style::Rail | Style::Fader) && r.3 >= 90.0 {
            // upright, side by side
            let each = r.2 / n;
            for (i, c) in all.iter().enumerate() {
                let x = r.0 + i as f32 * each;
                let (face, slot) = if k.style == Style::Fader { (Face::Fader, 46.0) } else { (Face::Grip, 52.0_f32.min(each - 8.0)) };
                self.level(k, c, (x + (each - slot) / 2.0, r.1, slot, r.3 - 36.0), true, face, (16.0, ALL));
                self.tight((x, r.1 + r.3 - 34.0, each, 18.0), if c.at.is_some() { &c.value } else { "–" }, 13.5, 600, k.ink);
                self.tight((x, r.1 + r.3 - 17.0, each, 16.0), c.name, 11.5, 400, k.dim);
            }
            return;
        }
        if matches!(k.style, Style::Number | Style::Ambient | Style::Line | Style::Dots) {
            // two beside each other
            let cols = if all.len() > 1 { 2 } else { 1 };
            let rows = all.len().div_ceil(cols) as f32;
            let gap = 16.0;
            let (cw, ch) = ((r.2 - gap * (cols as f32 - 1.0)) / cols as f32, r.3 / rows);
            for (i, c) in all.iter().enumerate() {
                let one = (r.0 + (i % cols) as f32 * (cw + gap), r.1 + (i / cols) as f32 * ch, cw, ch);
                self.pane(one, clear(k.ink, 0.0), 8.0, ALL, c.list());
                let value = if c.at.is_some() { c.value.as_str() } else { "–" };
                if k.style == Style::Dots {
                    let rows = ((ch - 20.0) / 9.0).floor().clamp(1.0, 4.0);
                    let top = one.1 + (ch - 18.0 - rows * 9.0) / 2.0;
                    // (as wide as its dots are)
                    let cw = (cw / 9.0).floor() * 9.0;
                    self.aligned((one.0, top, cw, 17.0), c.name, 12.0, 500, k.dim, Align::Left);
                    self.written((one.0, top, cw, 17.0), value, 13.0, 700, true, k.ink, Align::Right);
                    self.level(k, c, (one.0, top + 18.0, cw, rows * 9.0), false, Face::Dots, (0.0, ALL));
                } else if k.style == Style::Line {
                    // the line, and below it what it is
                    let high = ch.min(50.0);
                    let top = one.1 + (ch - high) / 2.0;
                    let wide = self.wide(value, 24.0, 300) + 4.0;
                    self.level(k, c, (one.0, top, cw, 5.0), false, Face::Plain, (0.0, ALL));
                    self.aligned((one.0, top + 9.0, cw - wide, 20.0), c.name, 12.5, 600, k.ink, Align::Left);
                    self.aligned((one.0 + cw - wide, top + 7.0, wide, 34.0), value, 24.0, 300, k.ink, Align::Right);
                } else if k.style == Style::Number {
                    let size = if ch >= 44.0 { 24.0 } else { 19.0 };
                    let high = size * 1.3 + 9.0;
                    let top = one.1 + (ch - high) / 2.0;
                    let wide = self.wide(value, size, 600) + 4.0;
                    self.aligned((one.0, top + size * 0.16, cw - wide, size * 1.3), c.name, 12.0, 500, k.ink, Align::Left);
                    self.aligned((one.0 + cw - wide, top, wide, size * 1.3), value, size, 600, k.color, Align::Right);
                    self.level(k, c, (one.0, top + size * 1.3 + 2.0, cw, 7.0), false, Face::Plain, (3.5, ALL));
                } else {
                    let roomy = ch >= 62.0;
                    let high = if roomy { 63.0 } else { 40.0 };
                    let top = one.1 + (ch - high) / 2.0;
                    if roomy {
                        self.tight((one.0, top, cw, 25.0), value, 19.0, 600, k.ink);
                        self.level(k, c, (one.0, top + 25.0, cw, 22.0), false, Face::Line, (0.0, ALL));
                        self.tight((one.0, top + 47.0, cw, 16.0), c.name, 11.5, 400, k.dim);
                    } else {
                        self.aligned((one.0, top, cw, 18.0), c.name, 11.5, 400, k.dim, Align::Left);
                        self.aligned((one.0, top, cw, 18.0), value, 13.0, 600, k.ink, Align::Right);
                        self.level(k, c, (one.0, top + 18.0, cw, 22.0), false, Face::Line, (0.0, ALL));
                    }
                }
            }
            return;
        }
        let gap = if k.fields() { self.hair() } else { 5.0 };
        let high = (r.3 - gap * (n - 1.0)) / n;
        let high = if k.fields() { high } else { high.min(46.0) };
        let top = r.1 + (r.3 - n * high - gap * (n - 1.0)) / 2.0;
        for (i, c) in all.iter().enumerate() {
            self.level_row(k, c, tile, (r.0, top + i as f32 * (high + gap), r.2, high), true);
        }
    }

    /// One slider with its name and value in a row.
    fn level_row(&mut self, k: &Skin, c: &Control, tile: Area, r: Area, named: bool) {
        let name = if named { c.name } else { "" };
        let none = "Not Available";
        let value = if c.at.is_some() { c.value.as_str() } else { none };
        match k.style {
            Style::Ruler | Style::Ambient | Style::Rail | Style::Cells | Style::Rider | Style::Switch | Style::Fader | Style::Dots | Style::Ticket | Style::Metro => {
                let first = if named { 76.0 } else { 0.0 };
                self.aligned((r.0, r.1, first, r.3), name, 12.5, 400, k.ink, Align::Left);
                self.written(
                    (r.0 + r.2 - 50.0, r.1, 50.0, r.3),
                    if c.at.is_some() { value } else { "–" },
                    if k.style == Style::Ruler { 13.0 } else { 15.0 },
                    if k.style == Style::Dots { 700 } else { 600 },
                    k.style == Style::Dots,
                    k.ink,
                    Align::Right,
                );
                let slot = (r.0 + first, r.1, r.2 - first - 56.0, r.3);
                let (face, thick) = match k.style {
                    Style::Ruler => (Face::Ticks, if r.3 > 40.0 { 32.0 } else { 22.0 }),
                    Style::Ambient => (Face::Line, 22.0),
                    Style::Cells => (Face::Cells(1), if named { r.3.min(26.0) } else { r.3 }),
                    Style::Rider => (Face::Knob, if named { 28.0_f32.min(r.3) } else { 36.0 }),
                    Style::Switch => (Face::Handle, 24.0),
                    Style::Fader => (Face::Fader, 30.0),
                    Style::Metro => (Face::Rails, if named { 24.0 } else { 42.0 }),
                    Style::Dots => (Face::Dots, ((r.3 / 9.0).floor() * 9.0).min(36.0)),
                    Style::Ticket => (Face::Code, if named { 24.0_f32.min(r.3 - 3.0) } else { 40.0 }),
                    _ => (Face::Grip, 26.0),
                };
                self.level(k, c, middle(slot, thick), false, face, (if k.style == Style::Cells { 4.0 } else { 10.0 }, ALL));
            }
            Style::Display => {
                // the value in the letters of the screen, and marks for the level
                let size = if named { 13.5 } else { 20.0 };
                let last = if c.at.is_some() { self.wide_in("100%", size, 400, true) + 4.0 } else { 90.0 };
                let mut slot = r;
                if named {
                    let (side, h) = (30.0, r.3.min(28.0));
                    let row = middle(r, h);
                    for (x, icon, up) in [(r.0, "minus", false), (r.0 + r.2 - side, "plus", true)] {
                        self.button_in(k, (x, row.1, side, h), &key("", icon, false, c.nudge(up)), 8.0, ALL, false);
                    }
                    self.aligned((r.0 + side + 8.0, r.1, 66.0, r.3), name, 12.0, 500, k.ink, Align::Left);
                    slot = (r.0 + side + 76.0, r.1, r.2 - 2.0 * side - 84.0, r.3);
                }
                self.written((slot.0 + slot.2 - last, r.1, last, r.3), value, if c.at.is_some() { size } else { 12.0 }, 400, true, k.ink, Align::Right);
                if c.at.is_some() {
                    let bar = (slot.0, slot.1, slot.2 - last - 8.0, slot.3);
                    self.level(k, c, middle(bar, if named { 14.0 } else { 34.0 }), false, Face::Stripes, (0.0, ALL));
                }
            }
            Style::Keys => {
                let button = |icon: &'static str, up: bool| key("", icon, false, c.nudge(up));
                let side = 34.0;
                let h = r.3.min(36.0);
                let row = middle(r, h);
                self.button_in(k, (r.0, row.1, side, h), &button("minus", false), 11.0, ALL, false);
                self.button_in(k, (r.0 + r.2 - side, row.1, side, h), &button("plus", true), 11.0, ALL, false);
                let mid = (r.0 + side + 4.0, row.1, r.2 - 2.0 * side - 8.0, h);
                self.pane(mid, clear(k.ink, 0.0), 10.0, ALL, c.list());
                if named {
                    self.aligned((mid.0 + 8.0, mid.1, mid.2 - 16.0, h), name, 13.0, 400, k.ink, Align::Left);
                    self.aligned((mid.0 + 8.0, mid.1, mid.2 - 16.0, h), value, 14.0, 600, k.color, Align::Right);
                } else {
                    self.tight(mid, value, 16.0, 600, k.color);
                }
            }
            _ => {
                // filled from side to side, with the words on it
                let split = k.fields();
                let (radius, round) = if split { (k.round, corners(tile, r)) } else { (11.0, ALL) };
                self.pane(r, k.key, radius, round, None);
                self.level(k, c, r, false, Face::Plain, (radius, round));
                self.aligned((r.0 + 11.0, r.1, r.2 - 22.0, r.3), name, 12.5, 400, k.ink, Align::Left);
                self.aligned((r.0 + 11.0, r.1, r.2 - 22.0, r.3), value, 13.5, 600, k.ink, Align::Right);
            }
        }
    }

    fn level(&mut self, k: &Skin, c: &Control, r: Area, up: bool, face: Face, shape: (f32, crate::app::paint::Corners)) {
        let Some((at, low)) = c.at else {
            if face != Face::Plain || shape.0 < 5.0 {
                let thin = middle(r, if up { r.3 } else { 4.0 });
                self.pane(thin, k.track, 2.0, ALL, None);
            }
            return;
        };
        let more = if up { 0.0 } else { ((24.0 - r.3) / 2.0).max(0.0) };
        let hold = (r.0, r.1 - more, r.2, r.3 + 2.0 * more);
        let shown = if c.muted { 0 } else { at };
        let knob = match face {
            Face::Knob => Some((sign_of(c).to_string(), k.lit.0, k.lit.1)),
            Face::Rails => Some(k.train()),
            _ => None,
        };
        self.bar_in(k, (hold, hold), r, up, face, shape, (shown, low, None, 0), knob, Some(Act::Slide { device: c.id.into(), level: at, done: true }));
    }

    fn styled_sound(&mut self, k: &Skin, t: &TileView, c: &CardView, tile: Area) {
        let volumes = controls(c);
        let volume = volumes.first();
        let lists: Vec<(&str, String, Option<Act>)> = c
            .parts
            .iter()
            .filter(|p| p.0 .0 != "volume")
            .map(|(part, id, d)| {
                let d = d.as_ref().filter(|d| d.available);
                (if t.show_name { part.1 } else { "" }, d.map_or_else(|| "Not available".into(), chosen), d.map(|_| Act::List(List::Device(id.clone()))))
            })
            .collect();
        let (x, y, w, h) = tile;
        if k.fields() {
            let high = if volume.is_none() { h } else { 44.0 * lists.len() as f32 };
            if let Some(v) = volume {
                let row = (x, y, w, h - high - if lists.is_empty() { 0.0 } else { self.hair() });
                // (the keys are at the right in the style that is named after it)
                let aside = k.style == Style::SideKeys;
                let icon = (if aside { x + w - 62.0 } else { x }, y, 62.0, row.3);
                self.pane(icon, k.key, k.round, corners(tile, icon), v.mute());
                self.icon(icon.0, icon.1, icon.2, icon.3, v.icon(), 28.0, k.icon);
                self.level_row(k, v, tile, (if aside { x } else { x + 62.0 + self.hair() }, y, w - 62.0 - self.hair(), row.3), t.show_name);
            }
            let n = lists.len() as f32;
            let hair = self.hair();
            let each = (high - hair * (n - 1.0)) / n.max(1.0);
            for (i, (about, now, act)) in lists.iter().enumerate() {
                let r = (x, y + h - high + i as f32 * (each + hair), w, each);
                self.dropdown_in(k, tile, r, about, now, act.clone());
            }
            return;
        }
        let pad = match k.style {
            Style::Line => 0.0,
            Style::Display => 10.0,
            _ => 12.0,
        };
        let (mut left, mut wide) = (x + pad, w - 2.0 * pad);
        if k.style == Style::Ticket {
            // the part that is torn off is the button for the sound
            let stub = volume.is_some().then_some(Stub { top: false, at: 70.0, words: false, filled: true, until: None });
            self.ticket(k, tile, stub, None);
            if let Some(v) = volume {
                self.pane((x, y, 70.0, h), clear(k.ink, 0.0), k.round, [true, false, false, true], v.mute());
                self.icon(x, y, 70.0, h, v.icon(), 32.0, k.icon);
                (left, wide) = (left + 72.0, wide - 72.0);
            }
        }
        if k.style == Style::Line {
            // the line at the top is the slider
            match volume {
                Some(v) => self.level(k, v, (x, y, w, 5.0), false, Face::Plain, (0.0, ALL)),
                None => self.pane((x, y, w, 5.0), k.track, 0.0, ALL, None),
            }
        }
        if let (Style::Rail, Some(v), false) = (k.style, volume, lists.is_empty()) {
            let r = (x + w - 12.0 - 62.0, y + 12.0, 62.0, h - 24.0 - 20.0);
            self.level(k, v, r, true, Face::Grip, (18.0, ALL));
            self.tight((r.0, y + h - 30.0, r.2, 18.0), if v.at.is_some() { &v.value } else { "–" }, 14.0, 600, k.ink);
            let spot = (r.0 + 14.0, r.1 + r.3 - 40.0, 34.0, 34.0);
            self.pane(spot, clear(k.ink, 0.0), 17.0, ALL, v.mute());
            self.icon(spot.0, spot.1, spot.2, spot.3, v.icon(), 23.0, super::WHITE);
            let n = lists.len() as f32;
            let each = ((h - 24.0 - 8.0 * (n - 1.0)) / n).min(65.0);
            let top = y + (h - each * n - 8.0 * (n - 1.0)) / 2.0;
            for (i, (about, now, act)) in lists.iter().enumerate() {
                self.dropdown_in(k, tile, (left, top + i as f32 * (each + 8.0), wide - 74.0, each), about, now, act.clone());
            }
            return;
        }
        let first = if volume.is_some() {
            match k.style {
                Style::Number => 50.0,
                Style::Display => 52.0,
                _ => 44.0,
            }
        } else {
            0.0
        };
        let (one, gap) = (37.0, 9.0);
        let parts = lists.len() as f32 + volume.is_some() as u8 as f32;
        let mut at = y + (h - first - one * lists.len() as f32 - gap * (parts - 1.0)) / 2.0 + if k.style == Style::Line { 3.0 } else { 0.0 };
        if let Some(v) = volume {
            let row = (left, at, wide, first);
            if k.style == Style::Display {
                self.screen(row, None);
                self.pane((left + 5.0, at + 6.0, 40.0, 40.0), clear(k.ink, 0.0), 10.0, ALL, v.mute());
                self.icon(left + 5.0, at + 6.0, 40.0, 40.0, v.icon(), 24.0, k.ink);
                self.level_row(k, v, tile, (left + 50.0, at, wide - 62.0, first), false);
            } else if k.style == Style::Line {
                let value = if v.at.is_some() { v.value.as_str() } else { "–" };
                self.pane((left - 4.0, at + 6.0, 34.0, 34.0), clear(k.ink, 0.0), 8.0, ALL, v.mute());
                self.icon(left - 4.0, at + 6.0, 34.0, 34.0, v.icon(), 23.0, k.icon);
                if t.show_name {
                    self.aligned((left + 36.0, at + 6.0, 120.0, 34.0), v.name, 14.0, 600, k.ink, Align::Left);
                }
                self.aligned((left + 150.0, at - 2.0, wide - 150.0, 48.0), value, 36.0, 300, k.ink, Align::Right);
            } else if k.style == Style::Number {
                let value = if v.at.is_some() { v.value.as_str() } else { "–" };
                self.pane(row, clear(k.ink, 0.0), 8.0, ALL, v.list());
                self.pane((left - 5.0, at + 4.0, 30.0, 30.0), clear(k.ink, 0.0), 15.0, ALL, v.mute());
                self.icon(left - 5.0, at + 4.0, 30.0, 30.0, v.icon(), 20.0, k.ink);
                if t.show_name {
                    self.aligned((left + 28.0, at + 2.0, 100.0, 34.0), v.name, 13.0, 500, k.ink, Align::Left);
                }
                self.aligned((left + 100.0, at - 4.0, wide - 100.0, 42.0), value, 30.0, 600, k.color, Align::Right);
                self.level(k, v, (left, at + 41.0, wide, 8.0), false, Face::Plain, (4.0, ALL));
            } else if k.style == Style::Ticket {
                self.level_row(k, v, tile, row, false);
            } else if k.style == Style::Rider {
                self.level_row(k, v, tile, row, false);
                let shown = v.at.map_or(0, |a| if v.muted { 0 } else { a.0 });
                self.on_knob((left, at + (first - 36.0) / 2.0, wide - 56.0, 36.0), false, shown, v.mute());
            } else if is_apart(k.style) {
                let (sw, sh) = match k.style {
                    Style::Switch => (54.0, 30.0),
                    Style::Fader => (44.0, 34.0),
                    _ => (40.0, 40.0),
                };
                let lit = v.at.is_some() && !v.muted;
                self.sign_in(k, (left, at + (first - sh) / 2.0, sw, sh), v.icon(), lit, k.style == Style::Switch, v.mute());
                self.level_row(k, v, tile, (left + sw + 12.0, at, wide - sw - 12.0, first), false);
            } else {
                let spot = (left, at + (first - 42.0) / 2.0, 42.0, 42.0);
                let bare = matches!(k.style, Style::Ruler);
                self.pane(
                    spot,
                    if bare { clear(k.ink, 0.0) } else { k.key },
                    match k.style {
                        Style::Keys => 14.0,
                        Style::Cells => 10.0,
                        _ => 21.0,
                    },
                    ALL,
                    v.mute(),
                );
                self.icon(spot.0, spot.1, spot.2, spot.3, v.icon(), 24.0, if bare { k.icon } else { k.ink });
                let named = t.show_name && !matches!(k.style, Style::Ruler | Style::Ambient | Style::Cells);
                self.level_row(k, v, tile, (left + 50.0, at, wide - 50.0, first), named);
            }
            at += first + gap;
        }
        for (about, now, act) in lists {
            self.dropdown_in(k, tile, (left, at, wide, one), about, &now, act);
            at += one + gap;
        }
    }

    fn styled_power(&mut self, k: &Skin, t: &TileView, c: &CardView, tile: Area) {
        let (x, y, w, h) = tile;
        let n = c.parts.len();
        let rows = if h > 100.0 { 2 } else { 1 };
        let per = n.div_ceil(rows).max(1);
        let (pad, gap) = match k.style {
            Style::Split | Style::SideKeys => (0.0, self.hair()),
            Style::Keys => (8.0, 6.0),
            Style::Display => (6.0, 5.0),
            _ => (4.0, 2.0),
        };
        // (below the line of the style that has one)
        let (y, h) = if k.style == Style::Line {
            self.pane((x, y, w, 5.0), k.track, 0.0, ALL, None);
            (y + 5.0, h - 5.0)
        } else {
            (y, h)
        };
        let high = (h - 2.0 * pad - gap * (rows as f32 - 1.0)) / rows as f32;
        if k.style == Style::Ticket {
            self.ticket(k, tile, None, None);
        }
        let two = t.show_icon && c.parts.iter().any(|c| self.lines(c.0 .1, 11.0, 600, (w - 2.0 * pad) / per as f32 - 6.0).len() > 1);
        for (row, parts) in c.parts.chunks(per).enumerate() {
            let m = parts.len() as f32;
            // (a shorter row is as wide as the one above it where they are fields)
            let count = if k.fields() { m } else { per as f32 };
            let cell = (w - 2.0 * pad - gap * (count - 1.0)) / count;
            for (i, (part, id, d)) in parts.iter().enumerate() {
                let r = (x + pad + i as f32 * (cell + gap), y + pad + row as f32 * (high + gap), cell, high);
                let icon = d.as_ref().and_then(|d| d.icon.as_deref()).unwrap_or("power");
                let act = Some(Act::Do { device: id.clone(), action: Action::Press("run") });
                match k.style {
                    Style::Split | Style::SideKeys => self.part(k, tile, r, act),
                    Style::Display => self.key_in(k, r, k.key, 10.0, ALL, act),
                    Style::Keys => self.pane(r, k.key, 14.0, ALL, act),
                    _ => self.pane(r, clear(k.ink, 0.0), (k.round - 4.0).max(6.0), ALL, act),
                }
                if k.style == Style::Ticket && i > 0 {
                    self.put(r.0 - gap / 2.0 - 1.0, r.1 + 8.0, 2.0, high - 16.0, Draw::Dashes { color: k.line, down: true }, None);
                }
                let apart = matches!(k.style, Style::Rider | Style::Switch | Style::Fader | Style::Dots | Style::Metro);
                let color = if matches!(k.style, Style::Number | Style::Display) { k.key_ink } else { k.color };
                let round = k.disc.or(Some(k.key)).filter(|_| apart || matches!(k.style, Style::Fill | Style::Rail | Style::Cells));
                let lines = if t.show_name || !t.show_icon { self.lines(part.1, if t.show_icon { 11.0 } else { 12.0 }, 600, cell - 6.0) } else { vec![] };
                let line = if t.show_icon { 13.0 } else { 16.0 };
                let side = match (t.show_icon, lines.is_empty(), round) {
                    (false, ..) => 0.0,
                    (_, true, Some(_)) => 48.0,
                    (_, true, None) => 32.0,
                    (_, _, Some(_)) => {
                        if two {
                            30.0
                        } else {
                            36.0
                        }
                    }
                    _ => 26.0,
                };
                let space = if side > 0.0 && !lines.is_empty() { 3.0 } else { 0.0 };
                // (all icons at the same height, also beside a name on two lines)
                let room = if side > 0.0 && two && !lines.is_empty() { 2.0 } else { lines.len() as f32 };
                let top = r.1 + (high - side - space - line * room) / 2.0;
                if side > 0.0 {
                    let spot = (r.0 + (cell - side) / 2.0, top, side, side);
                    if apart {
                        let more = if k.style == Style::Fader { side * 0.14 } else { 0.0 };
                        let spot = (spot.0 - more, spot.1 + more / 2.0, side + 2.0 * more, side - more);
                        self.sign_in(k, spot, icon, k.style == Style::Metro, false, None);
                    } else {
                        if let Some(back) = round {
                            self.pane(spot, back, k.disc_round(side), ALL, None);
                        }
                        self.icon(spot.0, spot.1, side, side, icon, if round.is_some() { side * ICON } else { side }, color);
                    }
                }
                for (j, l) in lines.iter().enumerate() {
                    self.centered(r.0, top + side + space + line * j as f32 - 1.0, cell, 16.0, l, if side > 0.0 { 11.0 } else { 12.0 }, 600, k.key_ink);
                }
            }
        }
    }
}
