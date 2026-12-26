//! The popup itself in the style that new tiles get: its colors, the edge of its window, the buttons above the tiles,
//! the marks of the pages below them, and the text box of the assistant with its button.

use crate::app::faces::Weave;
use crate::app::look::{self, tone, Light};
use crate::app::paint::{Corners, ALL};
use crate::app::panel::{Act, Draw, Maker};
use crate::app::styles::SCREEN;
use crate::app::text::{font, Align, Font};
use crate::app::theme::Palette;
use windows::Win32::Graphics::Dwm::{DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWCP_ROUNDSMALL, DWM_WINDOW_CORNER_PREFERENCE};
use windowsill::core::appearance::{clear, mix};
use windowsill::core::tiles::Style;

const WHITE: u32 = 0xffffff;
/// The height of a button above the tiles, and from one to the next.
const HIGH: f32 = 34.0;
pub const STEP: f32 = 38.0;
/// The text box, and the size of what is typed.
const BOX: f32 = 44.0;
pub const TYPED: f32 = 13.0;

/// The colors of the popup in this style.
pub fn palette(p: &Palette, style: Style) -> Palette {
    let q = look::popup(p);
    let pick = |night: f32, day: f32| if q.dark { night } else { day };
    let bg = match style {
        Style::Fill => mix(q.bg, q.accent, pick(0.07, 0.09)),
        Style::Ambient => mix(q.bg, 0, pick(0.34, 0.03)),
        Style::Ruler | Style::Line => mix(q.bg, if q.dark { 0 } else { WHITE }, pick(0.16, 0.6)),
        Style::Keys => mix(q.bg, 0, pick(0.24, 0.07)),
        Style::Display => mix(q.bg, 0, pick(0.32, 0.12)),
        Style::Fader => mix(q.bg, 0, pick(0.14, 0.10)),
        _ => return q,
    };
    Palette { bg, line: mix(bg, q.text, pick(0.16, 0.10)), ..q }
}

/// The colors of the top bar.
pub fn above(p: &Palette, style: Style) -> Palette {
    if style != Style::Metro {
        return *p;
    }
    // (as light as the rest is dark, and the other way round)
    let (bg, text) = if p.dark { (0xe9eef0, 0x1b2327) } else { (0x1b2327, 0xf1f5f7) };
    let to = |k: f32| mix(bg, text, k);
    let seen = |c: u32| if p.dark { mix(c, 0, 0.35) } else { mix(c, WHITE, 0.35) };
    Palette {
        dark: !p.dark,
        bg,
        text,
        text_dim: to(0.75),
        hover: to(0.13),
        pressed: to(0.2),
        card: to(0.08),
        card_hover: to(0.16),
        line: to(0.2),
        ok: seen(p.ok),
        warn: seen(p.warn),
        err: seen(p.err),
        ..*p
    }
}

/// What is behind a tile's name on a map of the metro.
fn paper(p: &Palette) -> u32 {
    if p.dark {
        mix(p.bg, 0, 0.2)
    } else {
        WHITE
    }
}

/// What the background is made of.
pub fn weave(p: &Palette, style: Style) -> Option<Weave> {
    match style {
        Style::Fader => Some(Weave::Lines(mix(p.bg, WHITE, if p.dark { 0.025 } else { 0.22 }))),
        Style::Dots => Some(Weave::Dots(mix(p.bg, p.text, if p.dark { 0.13 } else { 0.16 }))),
        _ => None,
    }
}

/// The line around the window.
pub fn edge(p: &Palette, style: Style) -> u32 {
    match style {
        Style::Fill | Style::Ambient => mix(p.bg, p.accent, 0.14),
        Style::Ruler | Style::Line => mix(p.bg, p.text, 0.42),
        Style::Keys | Style::Display | Style::Fader => mix(p.bg, 0, 0.45),
        Style::Split => mix(p.bg, p.text, 0.26),
        _ => mix(p.line, p.text, 0.06),
    }
}

/// How round the corners of the window are, for Windows and as a number.
pub fn corners(style: Style) -> (DWM_WINDOW_CORNER_PREFERENCE, f32) {
    match style {
        Style::Line => (DWMWCP_DONOTROUND, 0.0),
        Style::Ruler | Style::Cells | Style::Fader | Style::Dots | Style::Metro => (DWMWCP_ROUNDSMALL, 4.0),
        _ => (DWMWCP_ROUND, 8.0),
    }
}

/// The light behind the tiles.
pub fn light(p: &Palette, style: Style, w: f32, h: f32) -> Option<Light> {
    (style == Style::Ambient).then(|| Light { x: w / 2.0, y: h * 1.02, r: w * 1.05, color: tone(p.accent), k: if p.dark { 0.26 } else { 0.22 } })
}

/// The colors of the text box and its button.
struct Field {
    /// None: only what is behind it.
    back: Option<u32>,
    text: u32,
    /// The button when it can be pressed, and what is on it.
    button: (u32, u32),
}

fn field(p: &Palette, style: Style) -> Field {
    let a = tone(p.accent);
    let pick = |night: u32, day: u32| if p.dark { night } else { day };
    let base = Field { back: Some(p.card), text: p.text, button: (p.accent, p.on_accent) };
    match style {
        Style::Classic => Field { back: Some(pick(p.card, WHITE)), ..base },
        Style::Fill => Field { back: Some(mix(p.card, p.accent, if p.dark { 0.14 } else { 0.10 })), ..base },
        Style::Ambient => {
            let back = pick(mix(p.bg, p.card, 0.6), mix(p.bg, WHITE, 0.7));
            Field { back: Some(back), button: (mix(back, a, pick(30, 12) as f32 / 100.0), pick(WHITE, p.accent)), ..base }
        }
        Style::Ruler | Style::Line => Field { back: None, button: (clear(p.text, 0.0), p.accent), ..base },
        Style::Keys => Field { back: Some(pick(mix(p.bg, 0, 0.4), mix(p.bg, 0, 0.05))), ..base },
        Style::Fader => Field { back: Some(pick(mix(p.bg, 0, 0.55), mix(p.bg, 0, 0.13))), button: (glowing(p), 0x14191b), ..base },
        Style::Metro => Field { back: Some(paper(p)), button: (if p.dark { a } else { p.accent }, p.text), ..base },
        Style::Display => Field { back: Some(SCREEN), text: ink(p), ..base },
        _ => base,
    }
}

/// Something with light in it, on a mixing desk.
fn glowing(p: &Palette) -> u32 {
    if p.dark {
        mix(tone(p.accent), WHITE, 0.1)
    } else {
        mix(p.accent, WHITE, 0.5)
    }
}

/// What is written on a screen.
fn ink(p: &Palette) -> u32 {
    let a = tone(p.accent);
    if p.dark {
        mix(a, WHITE, 0.15)
    } else {
        mix(a, WHITE, 0.55)
    }
}

/// The text box itself: the font, the color of the words and what is behind them.
pub fn typing(p: &Palette, style: Style, s: f32) -> (Font, u32, u32) {
    let f = field(p, style);
    (Font { mono: style == Style::Display, ..font(TYPED, 400, s) }, f.text, f.back.unwrap_or(p.bg))
}

/// The buttons in the top bar are seen before the mouse is on them.
pub fn seen(style: Style) -> bool {
    matches!(style, Style::Split | Style::SideKeys | Style::Keys | Style::Display | Style::Rider | Style::Fader)
}

impl Maker {
    /// Buttons beside each other in the top bar, from `x` on.
    pub fn tools(&mut self, p: &Palette, style: Style, x: f32, all: Vec<(&str, u32, Act)>) {
        let (n, joined) = (all.len(), matches!(style, Style::Split | Style::SideKeys));
        let hair = self.hair();
        let (y, w) = (11.0, STEP - 2.0);
        // (what is seen of them ends where the tiles do)
        let x = match seen(style) {
            true if x < self.w / 3.0 => x + 5.0,
            true => x - 3.0,
            false => x,
        };
        if joined && n > 0 {
            // (what is behind them all is the line between two)
            let line = mix(p.card, p.text, if p.dark { 0.3 } else { 0.18 });
            self.pane((x + 1.0, y, n as f32 * STEP - 4.0, HIGH), line, 10.0, ALL, None);
        }
        if style == Style::Rider && n > 0 {
            self.pane((x + 1.0, y, n as f32 * STEP - 4.0, HIGH), p.card, HIGH / 2.0, ALL, None);
        }
        for (i, (icon, color, act)) in all.into_iter().enumerate() {
            let at = x + i as f32 * STEP;
            let (first, last) = (i == 0, i + 1 == n);
            match style {
                Style::Split | Style::SideKeys => {
                    let back = if style == Style::Split {
                        p.card
                    } else {
                        if p.dark {
                            mix(p.card, 0, 0.2)
                        } else {
                            mix(p.card, WHITE, 0.75)
                        }
                    };
                    let (left, right) = (if first { at + 1.0 } else { at - 1.0 }, if last { at + STEP - 3.0 } else { at + STEP - 1.0 - hair });
                    self.pane((left, y, right - left, HIGH), back, 10.0, [first, last, last, first], Some(act));
                    self.icon(left, y, right - left, HIGH, icon, 19.0, color);
                    continue;
                }
                Style::Keys | Style::Display => {
                    let key = mix(p.card, p.text, if p.dark { 0.12 } else { 0.03 });
                    self.put(at + 1.0, y + 1.0, w - 2.0, HIGH - 2.0, Draw::Raised { color: key, radius: 9.0, lifted: style == Style::Keys }, Some(act));
                }
                Style::Fader => {
                    let key = mix(p.card, if p.dark { WHITE } else { p.text }, if p.dark { 0.15 } else { 0.0 });
                    self.put(at + 1.0, y + 2.0, w - 2.0, HIGH - 5.0, Draw::Raised { color: key, radius: 6.0, lifted: true }, Some(act));
                }
                Style::Rider => self.pane((at + 1.0, y, w, HIGH), clear(p.text, 0.0), HIGH / 2.0, ALL, Some(act)),
                _ => {
                    if style == Style::Ticket && !first {
                        self.put(at - 2.0, y + 6.0, 2.0, HIGH - 12.0, Draw::Dashes { color: mix(p.bg, p.text, 0.3), down: true }, None);
                    }
                    let radius = match style {
                        Style::Line | Style::Ruler | Style::Cells => 4.0,
                        Style::Ambient => HIGH / 2.0,
                        _ => 8.0,
                    };
                    self.put(at, y, w, HIGH, Draw::Box { color: p.bg, border: None, radius, hot: Some(p.hover) }, Some(act));
                }
            }
            self.icon(at, y, w, HIGH, icon, if matches!(style, Style::Keys | Style::Display | Style::Fader) { 18.0 } else { 20.0 }, color);
        }
    }

    /// What is behind all of the top bar, on every page.
    pub fn sign_all(&mut self, p: &Palette, style: Style) {
        if style == Style::Metro {
            self.pane((0.0, 0.0, self.w, 50.0), p.bg, 0.0, ALL, None);
        }
    }

    /// What is behind the name of the page: the screen of a device that has one, or a line below.
    pub fn sign(&mut self, p: &Palette, style: Style, right: f32) {
        match style {
            Style::Display => self.screen_in(p, (14.0, 11.0, right - 14.0, HIGH), 9.0),
            Style::Line => self.pane((14.0, 49.0, self.w - 28.0, self.hair()), mix(p.bg, p.text, 0.22), 0.0, ALL, None),
            _ => {}
        }
    }

    /// A dark screen in its frame.
    fn screen_in(&mut self, p: &Palette, r: (f32, f32, f32, f32), radius: f32) {
        self.pane(r, SCREEN, radius, ALL, None);
        self.put(r.0, r.1, r.2, r.3, Draw::Outline { color: mix(p.card, p.text, if p.dark { 0.12 } else { 0.03 }), radius, width: 2.0 }, None);
    }

    /// How the name of the page is written.
    pub fn title(style: Style, p: &Palette) -> (f32, u16, bool, u32) {
        match style {
            Style::Number => (20.0, 700, false, p.text),
            Style::Line => (16.0, 400, false, p.text),
            Style::Display => (14.0, 600, true, ink(p)),
            Style::Dots => (14.0, 700, true, p.text),
            _ => (15.0, 600, false, p.text),
        }
    }

    /// The light that says whether it is connected.
    pub fn lamp(&mut self, style: Style, color: u32) {
        match style {
            Style::Rail => self.pane((18.0, 19.0, 5.0, 19.0), color, 2.5, ALL, None),
            Style::Cells => self.pane((17.0, 23.5, 10.0, 10.0), color, 2.5, ALL, None),
            Style::Ruler | Style::Line => self.put(17.0, 24.0, 9.0, 9.0, Draw::Outline { color, radius: 4.5, width: 2.0 }, None),
            Style::Switch => {
                self.pane((15.0, 22.0, 24.0, 14.0), color, 7.0, ALL, None);
                self.put(27.0, 24.0, 10.0, 10.0, Draw::Dot { color: WHITE }, None);
            }
            Style::Fader => {
                self.put(18.0, 24.0, 9.0, 9.0, Draw::Glow { color, radius: 4.5 }, None);
                self.put(18.0, 24.0, 9.0, 9.0, Draw::Dot { color: mix(color, WHITE, 0.25) }, None);
            }
            Style::Display => self.put(22.0, 24.0, 8.0, 8.0, Draw::Dot { color: mix(color, WHITE, 0.3) }, None),
            _ => self.put(17.0, 24.0, 9.0, 9.0, Draw::Dot { color }, None),
        }
    }

    /// The pages, each a click away: `page` is the one that is shown.
    pub fn page_marks(&mut self, p: &Palette, style: Style, y: f32, page: usize, pages: usize) {
        let left = (self.w - pages as f32 * 20.0) / 2.0;
        let rest = mix(p.bg, p.text, 0.28);
        let a = if p.dark { tone(p.accent) } else { p.accent };
        let hair = self.hair();
        if style == Style::Rider {
            self.pane((left - 1.0, y + 5.0, pages as f32 * 20.0 + 2.0, 14.0), mix(p.card, p.text, 0.13), 7.0, ALL, None);
        }
        if style == Style::Metro {
            self.pane((left + 10.0, y + 10.0, (pages - 1) as f32 * 20.0, 4.0), rest, 0.0, ALL, None);
        }
        for i in 0..pages {
            let (x, on) = (left + i as f32 * 20.0, i == page);
            let (first, last) = (i == 0, i + 1 == pages);
            self.pane((x, y, 20.0, 24.0), clear(p.bg, 0.0), 0.0, ALL, Some(Act::Flip(i)));
            let pick = |on_: u32, off: u32| if on { on_ } else { off };
            let mid = y + 12.0;
            match style {
                Style::Classic => self.put(x + 6.0, y + 8.0, 8.0, 8.0, Draw::Dot { color: pick(p.text, rest) }, None),
                Style::Fill => {
                    let w = if on { 18.0 } else { 8.0 };
                    self.pane((x + 10.0 - w / 2.0, mid - 4.0, w, 8.0), pick(a, rest), 4.0, ALL, None);
                }
                Style::Number => self.centered(x, y, 20.0, 24.0, &(i + 1).to_string(), if on { 16.0 } else { 12.0 }, if on { 700 } else { 400 }, pick(p.text, p.text_dim)),
                Style::Rail => {
                    let h = if on { 16.0 } else { 8.0 };
                    self.pane((x + 7.5, mid - h / 2.0, 5.0, h), pick(a, rest), 2.5, ALL, None);
                }
                Style::Split | Style::SideKeys => {
                    let (back, h) = if style == Style::Split { (rest, 8.0) } else { (mix(p.card, p.accent, 0.34), 10.0) };
                    self.pane((x, mid - h / 2.0, 20.0 - if last { 0.0 } else { hair }, h), pick(a, back), h / 2.0, [first, last, last, first], None);
                }
                Style::Ambient => {
                    if on {
                        self.put(x + 3.0, mid - 7.0, 14.0, 14.0, Draw::Dot { color: mix(p.bg, a, 0.35) }, None);
                    }
                    self.put(x + 6.0, mid - 4.0, 8.0, 8.0, Draw::Dot { color: pick(mix(a, WHITE, if p.dark { 0.5 } else { 0.0 }), rest) }, None);
                }
                Style::Ruler => {
                    let h = if on { 16.0 } else { 8.0 };
                    self.pane((x + 10.0, mid + 6.0 - h, if on { 2.0 } else { hair }, h), pick(a, mix(p.bg, p.text, 0.5)), 0.0, ALL, None);
                }
                Style::Keys => {
                    let key = mix(p.card, p.text, if p.dark { 0.12 } else { 0.03 });
                    self.put(x + 2.0, mid - 5.0, 16.0, 10.0, Draw::Raised { color: pick(p.accent, key), radius: 3.5, lifted: false }, None);
                }
                Style::Cells => self.pane((x + 1.5, mid - 4.0, 17.0, 8.0), pick(a, rest), 2.5, ALL, None),
                Style::Display => {
                    if on {
                        self.put(x + 4.0, mid - 6.0, 12.0, 12.0, Draw::Dot { color: mix(p.bg, a, 0.4) }, None);
                    }
                    self.put(x + 6.5, mid - 3.5, 7.0, 7.0, Draw::Dot { color: pick(if p.dark { ink(p) } else { a }, if p.dark { rest } else { mix(p.bg, 0, 0.45) }) }, None);
                }
                Style::Rider => {
                    let d = if on { 18.0 } else { 5.0 };
                    self.put(x + 10.0 - d / 2.0, mid - d / 2.0, d, d, Draw::Dot { color: pick(p.accent, mix(p.card, p.text, 0.5)) }, None);
                }
                Style::Switch if on => {
                    self.pane((x - 1.0, mid - 6.5, 22.0, 13.0), p.accent, 6.5, ALL, None);
                    self.put(x + 10.0, mid - 4.5, 9.0, 9.0, Draw::Dot { color: WHITE }, None);
                }
                Style::Switch => self.pane((x + 4.0, mid - 4.0, 12.0, 8.0), rest, 4.0, ALL, None),
                Style::Fader => {
                    let r = (x + 2.5, mid - 3.0, 15.0, 6.0);
                    if on {
                        self.put(r.0, r.1, r.2, r.3, Draw::Glow { color: glowing(p), radius: 2.0 }, None);
                    }
                    self.pane(r, pick(glowing(p), mix(p.bg, if p.dark { p.text } else { 0 }, 0.3)), 2.0, ALL, None);
                }
                Style::Dots => {
                    let d = if on { 10.0 } else { 5.0 };
                    self.put(x + 10.0 - d / 2.0, mid - d / 2.0, d, d, Draw::Dot { color: pick(a, mix(p.bg, p.text, 0.42)) }, None);
                }
                // (the train is at one of the stations)
                Style::Metro if on => {
                    let body = |more: f32| (x - 1.0 - more, mid - 6.0 - more, 22.0 + 2.0 * more, 12.0 + 2.0 * more);
                    self.pane(body(2.0), p.bg, 6.0, ALL, None);
                    self.pane(body(0.0), p.text, 4.0, ALL, None);
                    for i in 0..3 {
                        self.pane((x + 2.0 + i as f32 * 6.0, mid - 2.5, 4.0, 5.0), if p.dark { 0x23435e } else { 0xffe9a8 }, 1.0, ALL, None);
                    }
                }
                Style::Metro => {
                    self.put(x + 5.0, mid - 5.0, 10.0, 10.0, Draw::Dot { color: mix(p.bg, p.text, 0.5) }, None);
                    self.put(x + 7.0, mid - 3.0, 6.0, 6.0, Draw::Dot { color: p.bg }, None);
                }
                Style::Ticket => {
                    let w = if on { 9.0 } else { 3.0 };
                    self.pane((x + 10.0 - w / 2.0, mid - 6.0, w, 12.0), pick(a, mix(p.bg, p.text, 0.38)), 0.0, ALL, None);
                }
                Style::Line => {
                    let h = if on { 3.0 } else { hair };
                    self.pane((x + 2.0, mid - h / 2.0, 16.0, h), pick(a, mix(p.bg, p.text, 0.45)), 0.0, ALL, None);
                }
            }
        }
    }

    /// The text box, and its button with `icon`. `lit`: other colors for the button, while it listens. `act`: None if
    /// it cannot be pressed.
    #[allow(clippy::too_many_arguments)]
    pub fn typing(&mut self, p: &Palette, style: Style, y: f32, icon: &str, lit: Option<(u32, u32)>, act: Option<Act>) {
        let (f, w, hair) = (field(p, style), self.w, self.hair());
        let joined = matches!(style, Style::Split | Style::SideKeys);
        let ticket = style == Style::Ticket;
        let (left, bw) = if joined || ticket { (w - 14.0 - 52.0, 52.0) } else { (w - 14.0 - BOX, BOX) };
        let wide = match style {
            // (its button is in the box)
            Style::Rider => w - 28.0,
            Style::Ticket => left - 14.0,
            _ if joined => left - hair - 14.0,
            _ => left - 8.0 - 14.0,
        };
        let (round, button_round) = match style {
            Style::Number => (16.0, 16.0),
            Style::Split => (14.0, 14.0),
            Style::Fill | Style::Rail => (18.0, 18.0),
            Style::Ruler => (12.0, 12.0),
            Style::Keys => (14.0, 13.0),
            Style::Cells => (14.0, 8.0),
            Style::Display => (11.0, 10.0),
            Style::SideKeys => (15.0, 15.0),
            Style::Line => (0.0, 8.0),
            Style::Classic | Style::Ambient => (BOX / 2.0, BOX / 2.0),
            Style::Rider => (BOX / 2.0, 18.0),
            Style::Switch => (10.0, 10.0),
            Style::Fader => (6.0, 6.0),
            Style::Dots | Style::Ticket => (8.0, 8.0),
            Style::Metro => (4.0, BOX / 2.0),
        };
        // the box
        let at = (14.0, y, wide, BOX);
        match style {
            Style::Classic => {
                self.put(at.0, at.1, at.2, at.3, Draw::Box { color: f.back.unwrap_or(p.bg), border: Some(mix(p.line, p.text, 0.12)), radius: round, hot: None }, None);
            }
            Style::Ruler => self.put(at.0, at.1, at.2, at.3, Draw::Outline { color: mix(p.bg, p.text, if p.dark { 0.28 } else { 0.42 }), radius: round, width: 1.0 }, None),
            Style::Line => self.pane((14.0, y + BOX - 4.0, w - 28.0, hair), mix(p.bg, p.text, if p.dark { 0.4 } else { 0.45 }), 0.0, ALL, None),
            Style::Display => self.screen_in(p, at, round),
            Style::Fader => {
                self.pane(at, f.back.unwrap_or(p.bg), round, ALL, None);
                self.put(at.0, at.1, at.2, at.3, Draw::Outline { color: mix(p.bg, 0, if p.dark { 0.6 } else { 0.2 }), radius: round, width: 1.0 }, None);
            }
            Style::Ticket => {
                let cut = Draw::Cut { color: f.back.unwrap_or(p.bg), radius: round, round: [true, false, false, true], cut: [false, true, true, false], notch: 5.5 };
                self.put(at.0, at.1, at.2, at.3, cut, None);
            }
            _ => {
                if joined {
                    let line = mix(p.card, p.text, if p.dark { 0.3 } else { 0.18 });
                    self.pane((14.0, y, w - 28.0, BOX), line, round, ALL, None);
                }
                self.pane(at, f.back.unwrap_or(p.bg), round, if joined { [true, false, false, true] } else { ALL }, None);
                if style == Style::Keys {
                    self.put(at.0, at.1, at.2, at.3, Draw::Outline { color: mix(p.bg, 0, if p.dark { 0.6 } else { 0.16 }), radius: round, width: 1.0 }, None);
                }
                if style == Style::Rail {
                    self.pane((at.0 + 10.0, y + 11.0, 5.0, BOX - 22.0), p.accent, 2.5, ALL, None);
                }
            }
        }
        let inset = match style {
            Style::Line => 4.0,
            Style::Rail => 24.0,
            _ => 16.0,
        };
        let room = if style == Style::Rider { BOX - 6.0 } else { 0.0 };
        self.put(at.0 + inset, y + 12.0, at.2 - inset - 16.0 - room, 20.0, Draw::Field, None);
        // its button
        let can = act.is_some();
        let bare = matches!(style, Style::Ruler | Style::Line);
        let (back, color) = match lit {
            Some(c) => c,
            None if can => f.button,
            None if bare => (f.button.0, p.text_faint),
            None if joined || ticket => (p.card, p.text_faint),
            None => (clear(p.text, 0.08), p.text_faint),
        };
        // (in the end of the box)
        let (left, y, bw, high) = if style == Style::Rider { (left + 4.0, y + 4.0, 36.0, 36.0) } else { (left, y, bw, BOX) };
        if lit.is_some() {
            self.put(left, y, bw, high, Draw::Halo { color: back, radius: button_round }, None);
        }
        let corner: Corners = if joined { [false, true, true, false] } else { ALL };
        match style {
            Style::Classic => self.put(left, y, bw, BOX, Draw::Box { color: back, border: None, radius: button_round, hot: Some(mix(back, p.text, 0.12)) }, act),
            Style::Keys | Style::Display => {
                let key = if can { back } else { mix(p.card, p.text, if p.dark { 0.12 } else { 0.03 }) };
                self.put(left, y, bw, BOX, Draw::Raised { color: key, radius: button_round, lifted: true }, act);
            }
            Style::Fader => {
                if can {
                    self.put(left, y, bw, BOX, Draw::Glow { color: back, radius: button_round }, None);
                }
                let key = if can { back } else { mix(p.card, p.text, if p.dark { 0.12 } else { 0.03 }) };
                self.put(left, y, bw, BOX, Draw::Raised { color: key, radius: button_round, lifted: true }, act);
            }
            Style::Ticket => {
                let cut = Draw::Cut { color: back, radius: button_round, round: [false, true, true, false], cut: [true, false, false, true], notch: 5.5 };
                self.put(left, y, bw, BOX, cut, act);
                self.put(left - 1.0, y + 9.0, 2.0, BOX - 18.0, Draw::Dashes { color: clear(0, if p.dark { 0.5 } else { 0.28 }), down: true }, None);
            }
            Style::Metro => {
                // (a station, as the icons are)
                self.pane((left, y, BOX, BOX), if can || lit.is_some() { back } else { mix(p.bg, p.text, 0.3) }, button_round, ALL, act);
                if lit.is_none() {
                    self.pane((left + 5.0, y + 5.0, BOX - 10.0, BOX - 10.0), paper(p), button_round - 5.0, ALL, None);
                }
            }
            _ => self.pane((left, y, bw, high), back, button_round, corner, act),
        }
        if style == Style::Ambient && can && lit.is_none() {
            self.put(left, y, bw, BOX, Draw::Shine { color: tone(p.accent), radius: button_round, strength: if p.dark { 0.8 } else { 0.35 } }, None);
        }
        if style == Style::Ruler {
            let c = if can { color } else { mix(p.bg, p.text, 0.28) };
            self.put(left, y, bw, BOX, Draw::Outline { color: c, radius: button_round, width: if can { 1.5 } else { 1.0 } }, None);
        }
        self.icon(left, y, bw, high, icon, if style == Style::Rider { 20.0 } else { 22.0 }, color);
    }

    /// Words where the text box is, for a picture of the popup.
    pub fn hint_for_typing(&mut self, p: &Palette, style: Style) {
        let (f, color, back) = typing(p, style, self.s);
        for e in self.els.iter_mut().filter(|e| matches!(e.draw, Draw::Field)) {
            e.draw = Draw::Text { text: crate::app::field::HINT.into(), font: f, color: crate::app::field::hint_color(color, back), align: Align::Left };
        }
    }
}
