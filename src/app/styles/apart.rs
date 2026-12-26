//! The styles whose icon is a button of its own beside the slider: Rider, Switch, Fader, Dots, Ticket and Metro.

use super::{main_of, Area, Main, Skin, What, WHITE};
use crate::app::paint::ALL;
use crate::app::panel::{Act, Draw, Maker};
use crate::app::sheet::Face;
use windowsill::core::appearance::{clear, mix};
use windowsill::core::protocol::Action;
use windowsill::core::tiles::{Size, Style};

/// Where a ticket is torn off: how far from its left side, or from its top.
#[derive(Clone, Copy)]
pub(super) struct Stub {
    pub top: bool,
    pub at: f32,
    /// The name is on it.
    pub words: bool,
    /// It has a color of its own. Otherwise a cover is there.
    pub filled: bool,
    /// From the top to here, if that is not all of it.
    pub until: Option<f32>,
}

pub(super) const NOTCH: f32 = 7.0;

/// The line at the top of a tile in the style of a metro map.
pub(super) const ROOF: f32 = 7.0;

pub(super) fn is_apart(style: Style) -> bool {
    matches!(style, Style::Rider | Style::Switch | Style::Fader | Style::Dots | Style::Ticket | Style::Metro)
}

/// Whether a click on it changes between two states.
pub(super) fn turns(act: &Option<Act>) -> bool {
    match act {
        Some(Act::Do { action, .. }) => match action {
            Action::On | Action::Off | Action::Mute(_) => true,
            Action::Press(name) => *name != "run",
            _ => false,
        },
        _ => false,
    }
}

impl Skin {
    /// The colors of what an icon is on, and of the icon.
    pub(super) fn sign(&self, lit: bool) -> (u32, u32) {
        if self.style == Style::Metro {
            // (the color is that of the ring)
            (if lit { self.color } else { mix(self.track, self.ink, 0.3) }, self.ink)
        } else if lit {
            self.lit
        } else {
            (self.key, if self.style == Style::Fader { self.key_ink } else { self.color })
        }
    }

    /// What the train on a slider needs to know (see `Bar::knob`).
    pub(super) fn train(&self) -> (String, u32, u32) {
        (String::new(), self.back.unwrap_or(self.key) & WHITE, if self.dark { 0x23435e } else { 0xffe9a8 })
    }

    /// The slider of these styles: how it is drawn, how thick it is, and how round.
    pub(super) fn apart_look(&self, size: Size, volume: bool, up: bool) -> (Face, f32, f32) {
        let large = size == Size::Large && !volume;
        match self.style {
            Style::Rider => (
                Face::Knob,
                match size {
                    _ if volume => 28.0,
                    Size::Small => 32.0,
                    Size::Wide => 36.0,
                    _ => 46.0,
                },
                0.0,
            ),
            Style::Switch => (Face::Handle, 26.0, 0.0),
            Style::Metro => (
                Face::Rails,
                match size {
                    Size::Tall => 30.0,
                    Size::Large | Size::Row if !volume => 42.0,
                    _ => 24.0,
                },
                0.0,
            ),
            Style::Fader => (Face::Fader, if up { 46.0 } else { 30.0 }, 0.0),
            Style::Dots => (
                Face::Dots,
                match size {
                    _ if volume => 18.0,
                    Size::Small => 9.0,
                    Size::Wide => 27.0,
                    Size::Tall => 63.0,
                    _ => 54.0,
                },
                0.0,
            ),
            _ => (
                Face::Code,
                if large {
                    100.0
                } else if volume {
                    22.0
                } else if size == Size::Wide {
                    25.0
                } else {
                    46.0
                },
                0.0,
            ),
        }
    }
}

impl Maker {
    /// How large what the icon is on is.
    pub(super) fn sign_size(&self, k: &Skin, w: &What, main: Main, high: f32) -> (f32, f32) {
        let (size, slides) = (w.t.size, main == Main::Slide);
        // (the name needs two lines)
        let tight = high > 36.0;
        let bare = high == 0.0;
        let alike = |v: f32| (v, v);
        match (k.style, size) {
            (Style::Switch, Size::Small) if turns(&w.tap) => {
                if bare {
                    (60.0, 34.0)
                } else if tight {
                    (47.0, 26.0)
                } else {
                    (54.0, 30.0)
                }
            }
            (Style::Switch, Size::Tall) if turns(&w.tap) => (54.0, 30.0),
            (Style::Switch, Size::Small | Size::Tall) => alike(if bare {
                46.0
            } else if tight {
                26.0
            } else {
                32.0
            }),
            (Style::Switch, _) if turns(&w.tap) => (34.0, 54.0),
            (Style::Switch, _) => alike(36.0),
            (Style::Fader, Size::Small) => {
                if bare {
                    (50.0, 42.0)
                } else if tight {
                    (40.0, 25.0)
                } else {
                    (40.0, 32.0)
                }
            }
            (Style::Fader, Size::Wide) if slides => (36.0, 29.0),
            (Style::Fader, Size::Wide) => (42.0, 46.0),
            (Style::Fader, Size::Tall) => (38.0, 34.0),
            (Style::Fader, Size::Large) if slides => (46.0, 34.0),
            (Style::Dots, Size::Small) if main == Main::Meter => alike(26.0),
            (Style::Dots, Size::Small) => alike(if bare {
                48.0
            } else if tight {
                26.0
            } else {
                32.0
            }),
            (Style::Dots, Size::Wide) if slides => alike(30.0),
            (Style::Dots, Size::Tall | Size::Large) => alike(36.0),
            (Style::Metro, Size::Small) if tight => alike(22.0),
            (Style::Metro, Size::Wide) if slides => alike(34.0),
            (Style::Metro, Size::Large) if slides || w.is(&["sensor", "weather"]) => alike(36.0),
            (Style::Ticket, Size::Small) if bare => alike(48.0),
            (_, Size::Small) => alike(if bare {
                48.0
            } else if tight {
                26.0
            } else {
                34.0
            }),
            (_, Size::Tall) => alike(36.0),
            _ => alike(40.0),
        }
    }

    /// An icon on what it is on in these styles. `turns`: it is a switch.
    pub(super) fn sign_in(&mut self, k: &Skin, r: Area, icon: &str, lit: bool, turns: bool, act: Option<Act>) {
        let (back, ink) = k.sign(lit);
        let least = r.2.min(r.3);
        let mut size = (least * 0.6).min(27.0);
        match k.style {
            Style::Switch if turns => {
                let half = least / 2.0;
                self.pane(r, if lit { back } else { k.track }, half, ALL, act);
                self.put(r.0, r.1, r.2, r.3, Draw::Outline { color: clear(0, 0.2), radius: half, width: 1.0 }, None);
                let side = least - 7.0;
                // (on is at the right, or above)
                let far = r.2.max(r.3) - side - 7.0;
                let (x, y) = if r.2 > r.3 { (if lit { far } else { 0.0 }, 0.0) } else { (0.0, if lit { 0.0 } else { far }) };
                let at = (r.0 + 3.5 + x, r.1 + 3.5 + y, side, side);
                self.put(at.0, at.1, at.2, at.3, Draw::Pane { color: if lit || !k.dark { WHITE } else { 0xe3eaed }, radius: side / 2.0, round: ALL, lifted: true }, None);
                return self.icon(at.0, at.1, side, side, icon, side * 0.72, if lit { mix(back, 0, 0.12) } else { 0x3a464c });
            }
            Style::Metro => {
                // (a large station)
                let edge = if least >= 36.0 {
                    5.0
                } else if least >= 30.0 {
                    4.0
                } else {
                    3.0
                };
                self.pane(r, back, least / 2.0, ALL, act);
                self.pane((r.0 + edge, r.1 + edge, r.2 - 2.0 * edge, r.3 - 2.0 * edge), k.back.unwrap_or(k.key) & WHITE, least / 2.0 - edge, ALL, None);
                size = least * 0.51;
            }
            Style::Fader => {
                if lit {
                    self.put(r.0, r.1, r.2, r.3, Draw::Glow { color: back, radius: 6.0 }, None);
                }
                self.put(r.0, r.1, r.2, r.3, Draw::Raised { color: back, radius: 6.0, lifted: false }, act);
            }
            Style::Dots => {
                let side = (r.0 + (r.2 - least) / 2.0, r.1 + (r.3 - least) / 2.0, least, least);
                self.pane(side, clear(k.ink, 0.0), 8.0, ALL, act);
                self.put(side.0, side.1, least, least, Draw::Ring { color: if lit { k.color } else { mix(k.track, k.key & WHITE, 0.3) }, dot: if lit { 2.1 } else { 1.3 } }, None);
                size = least * 0.53;
                return self.icon(r.0, r.1, r.2, r.3, icon, size, k.color);
            }
            Style::Ticket => {
                if act.is_some() {
                    self.pane(r, clear(k.ink, 0.0), 6.0, ALL, act);
                }
                return self.icon(r.0, r.1, r.2, r.3, icon, (least * 0.74).min(28.0), k.icon);
            }
            _ => self.pane(r, back, least / 2.0, ALL, act),
        }
        self.icon(r.0, r.1, r.2, r.3, icon, size, ink);
    }

    /// Where a tile is torn off. None: it is all one piece.
    pub(super) fn stub(&self, k: &Skin, w: &What) -> Option<Stub> {
        if k.style != Style::Ticket {
            return None;
        }
        let (main, icon) = (main_of(w, k.style), w.t.show_icon);
        let one = |top: bool, at: f32| Some(Stub { top, at, words: false, filled: true, until: None });
        match w.t.size {
            Size::Row if main == Main::Options => w.name.is_some().then_some(Stub { top: false, at: 92.0, words: true, filled: true, until: None }),
            Size::Large | Size::Banner | Size::High if !w.usable => icon.then_some(Stub { top: false, at: 58.0, words: false, filled: true, until: None }),
            Size::Large if w.media() => icon.then_some(Stub { top: false, at: 57.0, words: false, filled: false, until: Some(62.0) }),
            Size::Large | Size::Banner | Size::High if !w.media() => (icon || w.name.is_some()).then_some(Stub { top: true, at: 48.0, words: true, filled: true, until: None }),
            _ if !icon => None,
            Size::Row if w.media() => Some(Stub { top: false, at: if w.art.is_some() { 78.0 } else { 68.0 }, words: false, filled: w.art.is_none(), until: None }),
            Size::Banner | Size::High => Some(Stub { top: false, at: if w.art.is_some() { 160.0 } else { 148.0 }, words: false, filled: w.art.is_none(), until: None }),
            Size::Small => {
                let lines = k.words(w);
                let high: f32 = self.settle(&lines, 68.0, 1000.0).iter().map(|l| l.size * super::LINE).sum();
                one(
                    true,
                    if lines.is_empty() {
                        return None;
                    } else if high > 36.0 {
                        28.0
                    } else {
                        35.0
                    },
                )
            }
            Size::Tall => one(true, 44.0),
            Size::Wide => one(false, 50.0),
            _ => one(false, 58.0),
        }
    }

    /// The paper of a ticket: its two parts, and the line between them.
    pub(super) fn ticket(&mut self, k: &Skin, (x, y, w, h): Area, stub: Option<Stub>, tap: Option<Act>) {
        let back = k.back.unwrap_or(k.key & WHITE);
        let none = [false; 4];
        let Some(s) = stub else {
            return self.put(x, y, w, h, Draw::Cut { color: back, radius: k.round, round: ALL, cut: none, notch: 0.0 }, tap);
        };
        let first = if s.filled { k.stub } else { back };
        let notch = if w < 100.0 { 5.5 } else { NOTCH };
        // (none below where it does not go all the way)
        let below = s.until.is_none();
        let (one, two) = if s.top {
            (((x, y, w, s.at), [true, true, false, false], [false, false, true, true]), ((x, y + s.at, w, h - s.at), [false, false, true, true], [true, true, false, false]))
        } else {
            (((x, y, s.at, h), [true, false, false, true], [false, true, below, false]), ((x + s.at, y, w - s.at, h), [false, true, true, false], [true, false, false, below]))
        };
        for ((r, round, cut), color) in [(one, first), (two, back)] {
            self.put(r.0, r.1, r.2, r.3, Draw::Cut { color, radius: k.round, round, cut, notch }, tap.clone());
        }
        let line = if s.top { (x + 10.0, y + s.at - 1.0, w - 20.0, 2.0) } else { (x + s.at - 1.0, y + 10.0, 2.0, s.until.unwrap_or(h - 9.0) - 11.0) };
        self.put(line.0, line.1, line.2, line.3, Draw::Dashes { color: k.line, down: !s.top }, None);
    }

    /// The line at the top of a tile. Returns what is left below it.
    pub(super) fn roof(&mut self, k: &Skin, (x, y, w, h): Area) -> Area {
        self.pane((x, y, w, ROOF), k.stub, k.round, [true, true, false, false], None);
        (x, y + ROOF, w, h - ROOF)
    }

    /// What plays, up to the edges of the paper.
    pub(super) fn cover_part(&mut self, k: &Skin, w: &What, tile: Area) {
        let (at, round) = match w.t.size {
            Size::Large => ((tile.0, tile.1, 52.0, 62.0), [true, false, false, false]),
            Size::Row => ((tile.0, tile.1, 68.0, tile.3), [true, false, false, true]),
            _ => ((tile.0, tile.1, 148.0, tile.3), [true, false, false, true]),
        };
        match &w.art {
            Some(art) => self.put(at.0, at.1, at.2, at.3, Draw::Picture { art: art.clone(), round, radius: k.round, shade: false }, None),
            None => {
                if w.t.size == Size::Large {
                    self.pane(at, k.stub, k.round, round, None);
                }
                self.icon(at.0, at.1, at.2, at.3, &w.t.icon, (at.2.min(at.3) * 0.5).min(60.0), k.icon);
            }
        }
    }

    /// The part of a slider where its icon is, for a click on the icon alone.
    pub(super) fn on_knob(&mut self, r: Area, up: bool, level: u8, tap: Option<Act>) {
        if tap.is_none() {
            return;
        }
        let d = r.2.min(r.3);
        let k = level.min(100) as f32 / 100.0;
        let at = if up { (r.0, r.1 + (r.3 - d) * (1.0 - k)) } else { (r.0 + (r.2 - d) * k, r.1) };
        self.put(at.0, at.1, d, d, Draw::Zone { radius: d / 2.0, round: ALL }, tap);
    }
}
