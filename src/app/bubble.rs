//! An answer of the assistant with controls in it: the words for what it has set.

use crate::app::look;
use crate::app::panel::LiveWord;
use crate::app::sheet::{Draw, Maker};
use crate::app::text::{font, measure};
use crate::app::theme::Palette;

const SIZE: f32 = 13.0;
const LINE: f32 = 21.0;
/// Around a word that is a control.
const PAD: f32 = 4.0;

/// A word of the text, or one of the controls.
struct Piece {
    text: String,
    live: Option<usize>,
    /// There is no space before it.
    glued: bool,
    /// Pixels, as all of this.
    x: i32,
    w: i32,
}

/// The lines these take at this width, with so much between two of them.
fn flow(all: Vec<Piece>, width: i32, gap: i32) -> Vec<Vec<Piece>> {
    let mut lines = vec![];
    let mut line: Vec<Piece> = vec![];
    let mut all = all.into_iter().peekable();
    while let Some(first) = all.next() {
        let mut unit = vec![first];
        while all.peek().is_some_and(|n| n.glued) {
            unit.extend(all.next());
        }
        let wide: i32 = unit.iter().map(|u| u.w).sum();
        let mut x = line.last().map_or(0, |l| l.x + l.w + gap);
        if x + wide > width && !line.is_empty() {
            lines.push(std::mem::take(&mut line));
            x = 0;
        }
        for u in unit {
            let w = u.w;
            line.push(Piece { x, ..u });
            x += w;
        }
    }
    lines.push(line);
    lines.retain(|l| !l.is_empty());
    lines
}

impl Maker {
    /// The bubble. `most`: how wide it may be. Returns its height.
    pub fn answer(&mut self, p: &Palette, text: &str, live: &[LiveWord], y: f32, most: f32) -> f32 {
        let (f, bold) = (font(SIZE, 400, self.s), font(SIZE, 600, self.s));
        let (width, pad, space) = (self.px(most - 26.0), self.px(PAD), measure(" ", f));
        let word = |i: usize, glued: bool| Piece { text: live[i].text.clone(), live: Some(i), glued, x: 0, w: measure(&live[i].text, bold) + 2 * pad };
        let plain = |out: &mut Vec<Piece>, part: &str| {
            let mut glued = !part.starts_with(char::is_whitespace) && !out.is_empty();
            for w in part.split_whitespace() {
                out.push(Piece { text: w.into(), live: None, glued, x: 0, w: measure(w, f) });
                glued = false;
            }
        };
        let mut lines = vec![];
        let mut from = 0;
        for part in text.split_inclusive('\n') {
            let end = from + part.len();
            let (mut all, mut at) = (vec![], from);
            for (i, w) in live.iter().enumerate() {
                let Some(r) = w.at.as_ref().filter(|r| r.start >= at && r.end <= end) else { continue };
                plain(&mut all, &text[at..r.start]);
                all.push(word(i, !all.is_empty() && !text[..r.start].ends_with(char::is_whitespace)));
                at = r.end;
            }
            plain(&mut all, &text[at..end]);
            lines.extend(flow(all, width, space));
            from = end;
        }
        // those the answer has no word for
        let mut others = vec![];
        for (i, w) in live.iter().enumerate().filter(|w| w.1.at.is_none()) {
            others.push(Piece { text: w.name.clone(), live: None, glued: false, x: 0, w: measure(&w.name, f).min(width * 2 / 3) + space });
            others.push(word(i, true));
        }
        let said = lines.len();
        lines.extend(flow(others, width, 3 * space));
        let apart = if said > 0 && said < lines.len() { 5.0 } else { 0.0 };

        let wide = lines.iter().filter_map(|l| l.last()).map(|u| u.x + u.w).max().unwrap_or(0);
        let (w, h) = ((wide as f32 / self.s + 28.0).min(most), LINE * lines.len() as f32 + apart + 14.0);
        self.put(14.0, y, w, h, Draw::Box { color: p.card, border: Some(p.line), radius: 15.0, hot: None }, None);
        for (i, line) in lines.iter().enumerate() {
            let other = i >= said;
            let top = y + 7.0 + LINE * i as f32 + if other { apart } else { 0.0 };
            for u in line {
                let (x, w) = (27.0 + u.x as f32 / self.s, u.w as f32 / self.s);
                let Some(l) = u.live.map(|i| &live[i]) else {
                    self.text(x, top, w + if other { 0.0 } else { 2.0 }, LINE, &u.text, SIZE, 400, if other { p.text_dim } else { p.text });
                    continue;
                };
                let color = look::word(p, l.hue, p.card);
                self.put(x, top + 1.0, w, LINE - 2.0, Draw::Word { color, slide: l.slide.clone(), on: l.on }, l.tap.clone());
                self.text(x + PAD, top, w - PAD, LINE, &u.text, SIZE, 600, color);
            }
        }
        h
    }
}
