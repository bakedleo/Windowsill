//! How the Patch Bay looks: the board with its cards and sockets, and what moves over it. Drawn on the pixels of a
//! picture, whose red and blue are the other way round than Windows draws them.

use crate::app::paint::G;
use crate::app::text;
use std::collections::HashMap;
use windowsill::core::appearance::mix;
use windowsill::core::glyph;
use windowsill::core::patch::{self, Is, Mark, Point, CARD};

const INK: u32 = 0x10181c;
const YES: u32 = 0x4dff9a;
const NO: u32 = 0xff4a4a;
/// On a box in which something is missing.
const WRONG: u32 = 0xa3120c;
/// How high a box on a cable is.
pub const BOX: f32 = 32.0;
/// The button on a card that tries it out: from its upper corner, and half its size.
const PLAY: f32 = 14.0;
pub const PLAY_R: f32 = 10.0;

fn turned(c: u32) -> u32 {
    (c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff
}

/// The colors of the board itself.
#[derive(Clone, Copy)]
pub struct Colors {
    pub dark: bool,
    pub board: u32,
    line: u32,
    card: u32,
    edge: u32,
    icon: u32,
    pub text: u32,
}

pub fn colors(dark: bool) -> Colors {
    match dark {
        true => Colors { dark, board: 0x1a2126, line: 0x20272c, card: 0x2c373e, edge: 0x45545d, icon: 0xe4ecef, text: 0xf1f5f6 },
        false => Colors { dark, board: 0xdde4e8, line: 0xd6dde1, card: 0xffffff, edge: 0xb3c0c7, icon: 0x26343c, text: INK },
    }
}

/// Where the button is that tries out the card with this corner.
pub fn play(corner: Point, card: f32, left: bool) -> Point {
    (if left { corner.0 + card - PLAY } else { corner.0 + PLAY }, corner.1 + PLAY)
}

/// Words and icons as they were drawn before: how much of each pixel is covered.
#[derive(Default)]
pub struct Masks {
    words: HashMap<(String, i32, u16), (i32, i32, Vec<u8>)>,
    icons: HashMap<(String, u32), Vec<u8>>,
}

pub struct Canvas<'a> {
    pub px: &'a mut [u8],
    pub w: i32,
    pub h: i32,
    /// Pixels for each unit.
    pub zoom: f32,
    pub masks: &'a mut Masks,
}

/// A card on the board.
pub struct Card<'a> {
    pub at: Point,
    pub width: f32,
    pub left: bool,
    pub title: &'a str,
    pub icon: &'a str,
    pub stripe: u32,
    /// It is so now, or it was just reached: this much of the color, 0 to 1.
    pub full: f32,
    pub chosen: bool,
    /// A cable can go here.
    pub goal: bool,
    /// The mouse is on its button.
    pub play: bool,
    pub down: bool,
    /// Something is not chosen in it yet, or is not there any more.
    pub gap: bool,
    /// All its automations are off.
    pub off: bool,
}

/// A box on a cable.
#[derive(Clone)]
pub struct Tag {
    pub mark: Mark,
    pub at: Point,
    /// Whether its condition is so now.
    pub lamp: Option<bool>,
    pub chosen: bool,
    /// Of a wait that goes on: how long it still takes, and how much of it is over.
    pub count: Option<(String, f32)>,
}

impl Canvas<'_> {
    fn g(&mut self) -> G {
        G::on(self.px, self.w, self.h, 1.0)
    }

    fn at(&self, v: f32) -> i32 {
        (v * self.zoom).round() as i32
    }

    /// Lays a color on it through a mask, which begins here.
    fn lay(&mut self, mask: &[u8], (mw, mh): (i32, i32), (x, y): (i32, i32), color: u32, alpha: f32) {
        let c = [color >> 16 & 0xff, color >> 8 & 0xff, color & 0xff, 255];
        for my in (-y).max(0)..mh.min(self.h - y) {
            for mx in (-x).max(0)..mw.min(self.w - x) {
                let a = (mask[(my * mw + mx) as usize] as f32 * alpha) as u32;
                if a > 0 {
                    let i = (((y + my) * self.w + x + mx) * 4) as usize;
                    for (p, c) in self.px[i..i + 4].iter_mut().zip(c) {
                        *p = ((c * a + *p as u32 * (255 - a)) / 255) as u8;
                    }
                }
            }
        }
    }

    /// An icon around this place.
    fn icon(&mut self, name: &str, at: Point, size: f32, color: u32) {
        let px = self.at(size).max(4);
        let key = (name.to_string(), px as u32);
        let mask = std::mem::take(self.masks.icons.entry(key.clone()).or_insert_with(|| glyph::mask(name, px as u32, 1.0)));
        self.lay(&mask, (px, px), (self.at(at.0) - px / 2, self.at(at.1) - px / 2), color, 1.0);
        self.masks.icons.insert(key, mask);
    }

    /// A line of text whose middle is here.
    fn words(&mut self, t: &str, at: Point, size: f32, weight: u16, color: u32) {
        let f = text::font(size, weight, self.zoom);
        let key = (t.to_string(), f.px, f.weight);
        let m = std::mem::take(self.masks.words.entry(key.clone()).or_insert_with(|| text::mask(t, f)));
        self.lay(&m.2, (m.0, m.1), (self.at(at.0) - m.0 / 2, self.at(at.1) - m.1 / 2), color, 1.0);
        self.masks.words.insert(key, m);
    }

    fn plate(&mut self, (x, y, w, h): (f32, f32, f32, f32), r: f32, color: u32, edge: Option<(u32, f32)>) {
        let (x0, y0, x1, y1) = (self.at(x), self.at(y), self.at(x + w), self.at(y + h));
        let r = r * self.zoom;
        let zoom = self.zoom;
        let g = self.g();
        g.round_rect(x0, y0, x1 - x0, y1 - y0, r, turned(color), 255);
        if let Some((c, wide)) = edge {
            g.round_outline(x0, y0, x1 - x0, y1 - y0, r, turned(c), wide * zoom);
        }
    }

    /// `z`: pixels for each unit of its lines, which stay as they are when the board is made smaller.
    pub fn back(&mut self, c: &Colors, z: f32) {
        let w = self.w as usize * 4;
        let bytes = |c: u32| [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255];
        for (y, row) in self.px.chunks_exact_mut(w).enumerate() {
            let on = (y as f32 / z) as i32 % 4 == 0;
            let c = bytes(if on { c.line } else { c.board });
            row.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&c));
        }
    }

    pub fn socket(&mut self, at: Point, dark: bool, goal: bool) {
        let z = self.zoom;
        let (x, y) = (at.0 * z, at.1 * z);
        let g = self.g();
        if goal {
            g.light(x, y, 34.0 * z, turned(0xffffff), if dark { 0.5 } else { 0.95 });
        }
        g.circle(x, y, 16.5 * z, turned(if dark { 0x0a0e10 } else { 0x8b979d }));
        g.circle(x, y, 13.0 * z, turned(if dark { 0x3e4b53 } else { 0xeef2f4 }));
        g.circle(x, y, 7.5 * z, turned(0x0a0e10));
    }

    /// The light around a card that is so now. It lies below all cards.
    pub fn glow(&mut self, k: &Card) {
        let z = self.zoom;
        if k.full > 0.0 && !k.off {
            self.g().light((k.at.0 + k.width / 2.0) * z, (k.at.1 + CARD / 2.0) * z, k.width * 0.66 * z, turned(k.stripe), 0.5 * k.full);
        }
    }

    pub fn card(&mut self, k: &Card, c: &Colors) {
        let z = self.zoom;
        let (x, y) = (k.at.0, k.at.1 + if k.down { 2.0 } else { 0.0 });
        let lit = k.full > 0.5;
        let back = |color: u32| if k.off && !k.chosen { mix(color, c.board, 0.62) } else { color };
        let c = &Colors { card: back(c.card), edge: back(c.edge), icon: back(c.icon), text: if k.chosen { c.text } else { back(c.text) }, ..*c };
        let stripe = back(k.stripe);
        let fill = mix(c.card, stripe, k.full);
        let edge = if k.goal || k.chosen { (c.text, 2.2) } else { (c.edge, 1.2) };
        self.plate((x, y, k.width, CARD), 11.0, fill, Some(edge));
        if !lit {
            let (px, r) = (if k.left { x } else { x + k.width - 5.5 }, 2.5);
            self.plate((px + if k.left { 0.5 } else { 0.0 }, y + 15.0, 5.0, CARD - 30.0), r, stripe, None);
        }
        let ink = if lit { INK } else { c.icon };
        let f = text::font(12.0, 600, z);
        let lines = text::wrap(k.title, f, ((k.width - 18.0) * z) as i32, 2);
        let two = lines.len() > 1;
        let mid = x + k.width / 2.0;
        self.icon(k.icon, (mid, y + if two { 17.0 } else { 22.0 }), 23.0, ink);
        for (i, l) in lines.iter().enumerate() {
            let l = fitted(l, f, ((k.width - 14.0) * z) as i32);
            self.words(&l, (mid, y + if two { 37.0 + i as f32 * 14.5 } else { 45.0 }), 12.0, 600, if lit { INK } else { c.text });
        }
        // the button that tries it out
        let at = play((x, y), k.width, k.left);
        let ground = if k.play { stripe } else { mix(fill, if lit { INK } else { c.text }, 0.11) };
        let g = self.g();
        g.circle(at.0 * z, at.1 * z, PLAY_R * z, turned(ground));
        drop(g);
        self.icon("play", at, 14.5, if k.play || lit { INK } else { c.text });
        if k.gap {
            let at = (if k.left { x + PLAY } else { x + k.width - PLAY }, y + PLAY);
            self.icon("alert-circle", at, 16.0, if c.dark { 0xff8f85 } else { 0xb3261e });
        }
    }

    /// Several cables one over the other, each with its points, its color, and whether it is chosen.
    pub fn ropes(&mut self, all: &[(Vec<Vec<Point>>, u32, bool)], c: &Colors) {
        let z = self.zoom;
        let g = self.g();
        for (ropes, color, chosen) in all {
            let ropes: Vec<Vec<Point>> = ropes.iter().map(|r| r.iter().map(|p| (p.0 * z, p.1 * z)).collect()).collect();
            let edge = if *chosen { c.text } else { mix(c.board, 0x000000, 0.38) };
            for (color, wide) in [(edge, if *chosen { 13.5 } else { 11.0 }), (*color, 8.0), (mix(*color, 0xffffff, 0.42), 2.0)] {
                ropes.iter().for_each(|r| g.rope(r, turned(color), wide * z));
            }
        }
    }

    pub fn plug(&mut self, at: Point, color: u32) {
        let z = self.zoom;
        let g = self.g();
        g.circle(at.0 * z, at.1 * z, 11.0 * z, turned(color));
        g.circle((at.0 - 2.8) * z, (at.1 - 3.4) * z, 3.0 * z, turned(mix(color, 0xffffff, 0.6)));
    }

    pub fn tag(&mut self, t: &Tag, c: &Colors) {
        let (m, at, lamp) = (&t.mark, t.at, t.lamp);
        let w = patch::wide(m);
        let (x, y) = (at.0 - w / 2.0, at.1 - BOX / 2.0);
        let edge = match t.chosen {
            true if c.dark => (0xffffff, 2.4),
            true => (INK, 3.0),
            _ => (INK, 1.6),
        };
        self.plate((x, y + 3.0, w, BOX), 9.0, mix(c.board, 0x000000, 0.35), None);
        // (what a wait asks stands beside it, in the same box)
        let w = match &m.own {
            Some(own) => {
                self.plate((x, y, w, BOX), 9.0, own.color, Some(edge));
                let mid = x + w - patch::OWN / 2.0;
                self.icon(&own.icon, (mid - 9.0, at.1), 19.0, INK);
                self.lamp((mid + 11.0, at.1), lamp == Some(true));
                w - patch::OWN
            }
            None => w,
        };
        self.plate((x, y, w, BOX), 9.0, m.color, Some(edge));
        if m.is == Is::Condition && m.parts.len() == 1 {
            self.icon(&m.icon, (x + 17.0, at.1), 18.0, INK);
            self.words(&m.label, (x + 29.0 + (w - 56.0) / 2.0, at.1), 12.0, 600, INK);
            match m.gap {
                true => self.icon("alert-circle", (x + w - 15.0, at.1), 17.0, WRONG),
                _ => self.lamp((x + w - 15.0, at.1), lamp == Some(true)),
            }
            return;
        }
        let (icon, ink) = if m.gap { ("alert-circle", WRONG) } else { (m.icon.as_str(), INK) };
        self.icon(icon, (x + 17.0, at.1), 18.0, ink);
        let label = t.count.as_ref().map_or(m.label.as_str(), |n| n.0.as_str());
        let up = if t.count.is_some() { 2.0 } else { 0.0 };
        self.words(label, (x + 29.0 + (w - 38.0) / 2.0, at.1 - up), 12.0, 600, INK);
        if let Some((_, done)) = t.count {
            // what is left of it gets shorter
            let (x, y, w) = (x + 8.0, at.1 + 9.0, w - 16.0);
            self.plate((x, y, w, 3.5), 1.7, mix(m.color, INK, 0.3), None);
            self.plate((x, y, (w * (1.0 - done.clamp(0.0, 1.0))).max(3.5), 3.5), 1.7, INK, None);
        }
    }

    fn lamp(&mut self, at: Point, on: bool) {
        let z = self.zoom;
        let g = self.g();
        if on {
            g.circle(at.0 * z, at.1 * z, 8.0 * z, turned(INK));
            drop(g);
            return self.icon("check", at, 13.0, YES);
        }
        g.circle(at.0 * z, at.1 * z, 7.0 * z, turned(mix(patch::IF_COLOR, INK, 0.55)));
        g.circle(at.0 * z, at.1 * z, 5.0 * z, turned(patch::IF_COLOR));
    }

    /// Everything that is there steps back.
    pub fn veil(&mut self, much: f32, c: &Colors) {
        let a = (much.clamp(0.0, 1.0) * 255.0) as u32;
        let to = [c.board >> 16 & 0xff, c.board >> 8 & 0xff, c.board & 0xff, 255].map(|t| t * a);
        for p in self.px.chunks_exact_mut(4) {
            for (p, t) in p.iter_mut().zip(to) {
                *p = ((t + *p as u32 * (255 - a)) / 255) as u8;
            }
        }
    }

    /// A few words on the board itself.
    pub fn note(&mut self, t: &str, at: Point, c: &Colors) {
        self.words(t, at, 12.0, 600, mix(c.text, c.board, 0.35));
    }

    /// Where triggers meet: how they belong together.
    pub fn join(&mut self, word: &str, at: Point, color: u32, over: bool, c: &Colors) {
        let (w, h) = (46.0, 28.0);
        self.plate((at.0 - w / 2.0, at.1 - h / 2.0 + 2.5, w, h), 14.0, mix(c.board, 0x000000, 0.35), None);
        self.plate((at.0 - w / 2.0, at.1 - h / 2.0, w, h), 14.0, if over { mix(INK, 0xffffff, 0.16) } else { INK }, Some((color, 2.4)));
        self.words(word, at, 12.0, 700, 0xffffff);
    }

    /// What a box is, on a small plate below it.
    pub fn tip(&mut self, t: &str, at: Point, c: &Colors) {
        let f = text::font(12.0, 400, self.zoom);
        let w = text::measure(t, f) as f32 / self.zoom + 18.0;
        let wide = self.w as f32 / self.zoom;
        let x = at.0.clamp(w / 2.0 + 4.0, (wide - w / 2.0 - 4.0).max(w / 2.0 + 4.0));
        // (above it, where the board ends)
        let y = if (at.1 + 50.0) * self.zoom > self.h as f32 { at.1 - 46.0 } else { at.1 + 22.0 };
        self.plate((x - w / 2.0, y, w, 24.0), 6.0, c.text, None);
        self.words(t, (x, y + 12.0), 12.0, 400, c.board);
    }

    /// Where a box would go.
    pub fn goal(&mut self, at: Point, c: &Colors) {
        let z = self.zoom;
        self.g().dashes(at.0 * z, at.1 * z, 23.0 * z, turned(c.text), 2.6 * z);
    }

    pub fn spark(&mut self, at: Point) {
        let z = self.zoom;
        let g = self.g();
        g.light(at.0 * z, at.1 * z, 36.0 * z, turned(0xfff3c0), 0.95);
        g.circle(at.0 * z, at.1 * z, 7.0 * z, turned(0xffffff));
    }

    pub fn dot(&mut self, at: Point) {
        let z = self.zoom;
        self.g().circle(at.0 * z, at.1 * z, 7.0 * z, turned(NO));
    }
}

/// As much of it as there is room for.
fn fitted(t: &str, f: text::Font, width: i32) -> String {
    if text::measure(t, f) <= width {
        return t.into();
    }
    let mut n = t.chars().count();
    loop {
        n -= 1;
        let cut = format!("{}…", t.chars().take(n).collect::<String>().trim_end());
        if n < 2 || text::measure(&cut, f) <= width {
            return cut;
        }
    }
}

/// A box by itself, for the hand: its pixels, and how large it is.
pub fn alone(m: &Mark, lamp: Option<bool>, zoom: f32, dark: bool, masks: &mut Masks) -> (i32, i32, Vec<u8>) {
    let (w, h) = (patch::wide(m) + 6.0, BOX + 8.0);
    let (pw, ph) = ((w * zoom).ceil() as i32, (h * zoom).ceil() as i32);
    let mut px = vec![0; (pw * ph * 4) as usize];
    let c = colors(dark);
    let t = Tag { mark: m.clone(), at: (w / 2.0, h / 2.0 - 1.5), lamp, chosen: false, count: None };
    Canvas { px: &mut px, w: pw, h: ph, zoom, masks }.tag(&t, &c);
    (pw, ph, px)
}
