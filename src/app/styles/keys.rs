//! What is special about the styles with keys beside the tile, and about the one that is only a line.

use super::{corners, is_slider, key, Area, Key, Skin, What, SCREEN};
use crate::app::paint::{Corners, ALL};
use crate::app::panel::{Act, Draw, Maker};
use crate::app::sheet::Face;
use windowsill::core::tiles::{Size, Style};

impl What<'_> {
    /// The keys beside a tile, in the styles that have them.
    pub(super) fn strip(&self, style: Style) -> Vec<Key> {
        use Size::*;
        if !matches!(style, Style::Display | Style::SideKeys) || !self.usable || self.t.size == Small {
            return vec![];
        }
        let (wide, tall, large) = (self.t.size == Wide, self.t.size == Tall, matches!(self.t.size, Large | Banner | High));
        if self.list() {
            return match self.t.size {
                Wide => vec![key("", "chevron-down", false, Some(self.lists()))],
                Tall => vec![],
                _ => self.few_options(),
            };
        }
        let more = self.more.as_ref().map(|(icon, color, act)| key("", if color.is_some() { "palette" } else { icon }, false, Some(act.clone())));
        // (none of them can be used while nothing plays)
        let any = |keys: Vec<Key>| if keys.iter().any(|k| k.act.is_some()) { keys } else { vec![] };
        if self.media() {
            let keys = match self.t.size {
                Wide => self.play[1..].to_vec(),
                Tall => self.play[1..2].to_vec(),
                _ => self.play.clone(),
            };
            return any(keys).into_iter().chain(more.filter(|_| large)).collect();
        }
        if tall {
            return vec![];
        }
        // plus is the upper one, or the first
        let step = |icon: &'static str, up: usize| {
            let named = self.pads.iter().find(|p| p.icon == icon).map(|p| p.act.clone());
            named.unwrap_or_else(|| self.nudges[up].clone()).map(|act| key("", icon, false, Some(act)))
        };
        let mut out: Vec<Key> = [step("plus", 1), step("minus", 0)].into_iter().flatten().collect();
        match self.kind {
            "cover" | "valve" => return any(self.keys.iter().filter(|k| !wide || k.icon != "stop").cloned().collect()),
            "vacuum" => return any(self.pads.clone()),
            "fan" if !wide && self.slide.as_ref().is_some_and(|s| s.steps > 0) && (2..=4).contains(&self.keys.len()) => {
                out = self.keys.clone();
                if style == Style::SideKeys && large {
                    // (from bottom to top, as the slider beside them)
                    out.reverse();
                }
            }
            _ if wide => {}
            "light" if out.is_empty() => return self.pads.clone(),
            "light" => out.extend(self.pads.iter().filter(|p| p.icon == "palette").cloned()),
            "humidifier" => out.push(key("", "power", self.on, self.tap.clone())),
            "climate" | "number" | "input_number" => out.extend(self.pads.iter().filter(|p| !matches!(p.icon, "plus" | "minus")).cloned()),
            "volume" => out.extend(self.pads.iter().filter(|p| p.icon == "volume-off").cloned()),
            _ => {}
        }
        if wide && out.is_empty() || large && self.kind != "light" {
            out.extend(more);
        }
        out
    }
}

impl Maker {
    /// A button, or a list that can be opened: flat, or as a key that stands out.
    pub(super) fn key_in(&mut self, k: &Skin, r: Area, color: u32, radius: f32, round: Corners, act: Option<Act>) {
        if matches!(k.style, Style::Display | Style::Fader) {
            if k.style == Style::Fader && color == k.lit.0 {
                self.put(r.0, r.1, r.2, r.3, Draw::Glow { color, radius }, None);
            }
            self.put(r.0, r.1, r.2, r.3, Draw::Raised { color, radius, lifted: false }, act);
        } else {
            self.pane(r, color, radius, round, act);
        }
    }

    /// The dark ground of what is on a screen.
    pub(super) fn screen(&mut self, r: Area, act: Option<Act>) {
        self.pane(r, SCREEN, 11.0, ALL, act);
    }

    /// Draws the keys of a tile, and says where the rest of it goes.
    pub(super) fn keys_aside(&mut self, k: &Skin, w: &What, tile: Area) -> Area {
        let screen = match k.style {
            Style::Display => true,
            Style::SideKeys => false,
            _ => return tile,
        };
        let size = w.t.size;
        let keys = w.strip(k.style);
        // (in a row the choices are as wide as their words)
        let keys: Vec<(Key, f32)> = match size {
            Size::Row if w.list() && w.usable => self.row_options(k, w),
            _ => keys.into_iter().map(|x| (x, if screen { 42.0 } else { 48.0 })).collect(),
        };
        let (edge, gap) = if screen { (if size == Size::Small { 4.0 } else { 5.0 }, 5.0) } else { (0.0, self.hair()) };
        let inner = (tile.0 + edge, tile.1 + edge, tile.2 - 2.0 * edge, tile.3 - 2.0 * edge);
        let n = keys.len() as f32;
        let across: f32 = keys.iter().map(|x| x.1).sum::<f32>() + gap * (n - 1.0);
        let (body, area) = {
            let (x, y, bw, h) = inner;
            let right = |wide: f32| ((x, y, bw - wide - gap, h), (x + bw - wide, y, wide, h));
            let below = |high: f32| ((x, y, bw, h - high - gap), (x, y + h - high, bw, high));
            match size {
                _ if keys.is_empty() => (inner, inner),
                Size::Wide if screen => right(if keys.len() == 1 { 36.0 } else { 42.0 }),
                Size::Wide => right(44.0),
                Size::Row => right(across),
                Size::Tall => below(if screen { 31.0 } else { 40.0 }),
                Size::Large if w.list() => {
                    if screen {
                        below(h - 45.0)
                    } else {
                        right(84.0)
                    }
                }
                _ if screen => below(43.0),
                _ => right(56.0),
            }
        };
        // (nothing of what is behind the keys is seen at their corners)
        if screen {
            self.screen(body, w.tap.clone());
        } else {
            self.pane(body, k.back.unwrap_or(k.key), k.round, corners(tile, body), w.tap.clone());
        }
        if keys.is_empty() {
            return body;
        }
        if screen && size == Size::Large && w.list() {
            self.options_in(k, w, tile, area);
            return body;
        }
        let down = matches!(size, Size::Wide | Size::Tall) || !screen && matches!(size, Size::Large | Size::Banner | Size::High);
        let mut at = if down { area.1 } else { area.0 };
        for (i, (x, wide)) in keys.iter().enumerate() {
            let one = if down {
                (area.0, at, area.2, (area.3 - gap * (n - 1.0)) / n)
            } else {
                // (below a screen they share all of its width)
                (at, area.1, if size == Size::Row { *wide } else { (area.2 - gap * (n - 1.0)) / n }, area.3)
            };
            self.button_in(k, one, x, if screen { k.key_round } else { k.round }, if screen { ALL } else { corners(tile, one) }, false);
            if !screen {
                let line = if down { (one.0, one.1 + one.3, one.2, gap) } else { (one.0 + one.2, one.1, gap, one.3) };
                if i + 1 < keys.len() {
                    self.pane(line, k.line, 0.0, ALL, None);
                }
            }
            at += gap + if down { one.3 } else { one.2 };
        }
        if !screen {
            let line = if size == Size::Tall { (area.0, area.1 - gap, area.2, gap) } else { (area.0 - gap, area.1, gap, area.3) };
            self.pane(line, k.line, 0.0, ALL, None);
        }
        body
    }

    /// The line of a tile that has nothing else around it: at the top, or at the right of a tall one.
    pub(super) fn edge_line(&mut self, k: &Skin, w: &What, tile: Area) {
        const THICK: f32 = 5.0;
        let (x, y, bw, h) = tile;
        let up = w.t.size == Size::Tall;
        let r = if up { (x + bw - THICK - 1.0, y, THICK + 1.0, h) } else { (x, y, bw, THICK) };
        if is_slider(w, k.style) {
            let steps = w.slide.as_ref().map_or(0, |s| s.steps);
            // (it is thin: a click near it will do)
            let near = 18.0f32.max(15.0 / self.s);
            let reach = if up { (x + bw - near - 8.0, y, near + 8.0, h) } else { (x, y, bw, near) };
            return self.slide_on(
                k,
                w,
                (tile, reach),
                r,
                up,
                if steps > 0 || w.slide.as_ref().is_some_and(|s| s.middle.is_some()) { Face::Cells(1) } else { Face::Plain },
                (0.0, ALL),
            );
        }
        self.pane(r, k.track, 0.0, ALL, None);
        let part = match &w.slide {
            Some(s) if w.t.size == Size::Small => s.level as f32 / 100.0,
            _ => 1.0,
        };
        if w.on && w.usable && part > 0.0 {
            self.pane(if up { r } else { (x, y, bw * part, THICK) }, k.fill.0, 0.0, ALL, None);
        }
    }

    /// The cover of what plays on all of a large tile, darker where the words are.
    pub(super) fn behind_words(&mut self, k: &Skin, w: &What, tile: Area, r: Area) {
        match &w.art {
            Some(art) => self.put(
                r.0,
                r.1,
                r.2,
                r.3,
                Draw::Picture { art: art.clone(), round: corners(tile, r), radius: k.round, shade: w.name.is_some() || !w.state.is_empty() },
                w.tap.clone(),
            ),
            None => self.icon(r.0, r.1, r.2, r.3 - 40.0, &w.t.icon, 46.0, k.ink),
        }
    }
}
