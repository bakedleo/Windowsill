//! How the sliders of the later styles are painted, and what else only these styles have.

use crate::app::paint::G;
use crate::app::sheet::Bar;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;
use windowsill::core::appearance::mix;
use windowsill::core::glyph;

/// x, y, width, height
type Spot = (i32, i32, i32, i32);

/// What the background of a popup is made of.
#[derive(Debug, Clone, Copy)]
pub enum Weave {
    /// A small dot in each corner of the squares.
    Dots(u32),
    /// Fine lines from top to bottom, as on brushed metal.
    Lines(u32),
}

impl Weave {
    /// From `y` on, as wide as the window: a small picture again and again.
    pub fn paint(&self, dc: HDC, (y, w, h): (i32, i32, i32), bg: u32, s: f32) {
        let side = match self {
            Weave::Dots(_) => (9.0 * s).round().max(4.0) as i32,
            Weave::Lines(_) => 3,
        };
        let px: Vec<u32> = (0..side * side)
            .map(|i| {
                let (x, y) = (i % side, i / side);
                match self {
                    Weave::Lines(c) => mix(bg, *c, (x == 0) as u8 as f32),
                    Weave::Dots(c) => {
                        let far = |v: i32| v as f32 + 0.5 - side as f32 / 2.0;
                        mix(bg, *c, (1.2 * s + 0.5 - far(x).hypot(far(y))).clamp(0.0, 1.0))
                    }
                }
            })
            .collect();
        unsafe {
            let picture = CreateBitmap(side, side, 1, 32, Some(px.as_ptr() as *const _));
            let brush = CreatePatternBrush(picture);
            let _ = SetBrushOrgEx(dc, 0, 0, None);
            FillRect(dc, &RECT { left: 0, top: y, right: w, bottom: y + h }, brush);
            let _ = DeleteObject(brush);
            let _ = DeleteObject(picture);
        }
    }
}

/// The place of something along a slider: from `a` on, `len` long, and `d` wide from `c` on across it.
fn part(b: &Bar, (x, y, _, h): Spot, a: f32, len: f32, c: f32, d: f32) -> Spot {
    let (len, d) = ((len.round() as i32).max(1), (d.round() as i32).max(1));
    let (a, c) = (a.round() as i32, c.round() as i32);
    if b.across {
        (x + a, y + c, len, d)
    } else {
        (x + c, y + h - a - len, d, len)
    }
}

fn sides(b: &Bar, r: Spot) -> (f32, f32) {
    if b.across {
        (r.2 as f32, r.3 as f32)
    } else {
        (r.3 as f32, r.2 as f32)
    }
}

/// The icon rides on it. `near`: it is open in the middle, and the fill says how far.
pub fn knob(g: &G, s: f32, b: &Bar, r: Spot, (track, fill): (u32, u32), (k, near): (f32, bool)) {
    let (long, d) = sides(b, r);
    let far = long - d;
    let put = |(x, y, w, h): Spot, c: u32| g.round_rect(x, y, w, h, d / 2.0, c, 255);
    put(r, if near { fill } else { track });
    if !near {
        put(part(b, r, 0.0, d + far * k, 0.0, d), fill);
    }
    let middle = |at: f32| if b.across { (r.0 as f32 + d / 2.0 + at, r.1 as f32 + d / 2.0) } else { (r.0 as f32 + d / 2.0, (r.1 + r.3) as f32 - d / 2.0 - at) };
    let marks = (1..b.steps).map(|i| i as f32 / b.steps as f32).chain(b.middle.map(|m| m as f32 / 100.0));
    // (not where they would look out from behind the knob)
    let marks = marks.filter(|m| (m - k).abs() * far > d / 2.0 + 3.0 * s);
    g.dots(marks.map(|m| middle(far * m)), 2.5 * s, mix(track & 0xffffff, b.ink, 0.5));
    let Some((icon, back, ink)) = &b.knob else { return };
    let (cx, cy) = middle(far * k);
    g.light(cx, cy + s, d / 2.0 + 3.0 * s, 0x000000, 0.7);
    g.circle(cx, cy, d / 2.0, *back);
    if !icon.is_empty() {
        let size = (d * 0.56).min(23.0 * s).round() as i32;
        let px = glyph::premultiplied(icon, size as u32, 1.0, *ink);
        g.image(&px, size, size, (cx - size as f32 / 2.0).round() as i32, (cy - size as f32 / 2.0).round() as i32);
    }
}

/// A slot with marks beside it, lit as far as its grip.
pub fn fader(g: &G, s: f32, b: &Bar, r: Spot, (track, fill): (u32, u32), (k, near): (f32, bool)) {
    let (long, thick) = sides(b, r);
    let put = |(x, y, w, h): Spot, r: f32, c: u32| g.round_rect(x, y, w, h, r, c, 255);
    let end = b.end(s);
    let place = |k: f32| end + (long - 2.0 * end) * k;
    // the marks: below it, or on both sides
    let (n, line) = (if b.steps > 0 { b.steps } else { 10 }, s.floor().max(1.0));
    let ticks = mix(track & 0xffffff, if b.ink & 0xff > 128 { b.ink } else { 0xffffff }, if b.ink & 0xff > 128 { 0.55 } else { 0.2 });
    for i in 0..=n {
        let at = place(i as f32 / n as f32) - line / 2.0;
        if b.across {
            put(part(b, r, at, line, thick - 5.0 * s, 5.0 * s), 0.0, ticks);
        } else {
            put(part(b, r, at, line, 0.0, 8.0 * s), 0.0, ticks);
            put(part(b, r, at, line, thick - 8.0 * s, 8.0 * s), 0.0, ticks);
        }
    }
    let wide = (6.0 * s).round();
    let mid = ((if b.across { thick - 2.0 * s } else { thick }) - wide) / 2.0;
    put(part(b, r, 3.0 * s, long - 6.0 * s, mid, wide), wide / 2.0, track);
    let from = 4.0 * s;
    let lit = if near { long - 2.0 * from } else { place(k) - from };
    if near || k > 0.0 {
        let l = part(b, r, from, lit, mid + s, wide - 2.0 * s);
        g.round_soft(l.0, l.1, l.2, l.3, wide / 2.0, fill, 5.0 * s, 0.5);
        put(l, wide / 2.0, fill);
    }
    if let Some(m) = b.middle {
        put(part(b, r, place(m as f32 / 100.0) - s, 2.0 * s, mid - 4.0 * s, wide + 8.0 * s), 0.0, b.ink);
    }
    // the grip
    let (len, high) = if b.across { (22.0 * s, 26.0 * s) } else { (20.0 * s, 30.0 * s) };
    let cap = part(b, r, place(k) - len / 2.0, len, (mid + wide / 2.0 - high / 2.0).max(0.0), high.min(thick));
    g.round_soft(cap.0, cap.1 + (2.0 * s) as i32, cap.2, cap.3, 4.0 * s, 0x000000, 4.0 * s, 0.7);
    g.metal(cap.0, cap.1, cap.2, cap.3, 4.0 * s, b.across);
    let mark = (2.0 * s).round().max(1.0) as i32;
    let m = if b.across { (cap.0 + (cap.2 - mark) / 2, cap.1, mark, cap.3) } else { (cap.0, cap.1 + (cap.3 - mark) / 2, cap.2, mark) };
    put(m, 0.0, 0x1c2428);
}

/// Small dots, large ones as far as it is.
pub fn dots(g: &G, s: f32, b: &Bar, r: Spot, (track, fill): (u32, u32), (k, near): (f32, bool)) {
    let (long, thick) = sides(b, r);
    let step = (9.0 * s).round().max(4.0);
    let (n, rows) = (((long / step + 0.02).floor() as i32).max(1), ((thick / step + 0.02).floor() as i32).max(1));
    // (what is left over is at the end, or on both sides of one that is upright)
    let aside = if b.across { 0.0 } else { ((thick - rows as f32 * step) / 2.0).floor() };
    let at = |i: i32, j: i32| {
        let (a, c) = ((i as f32 + 0.5) * step, aside + (j as f32 + 0.5) * step);
        if b.across {
            (r.0 as f32 + a, r.1 as f32 + c)
        } else {
            (r.0 as f32 + c, (r.1 + r.3) as f32 - a)
        }
    };
    let all = |from: i32, to: i32| (from..to).flat_map(move |i| (0..rows).map(move |j| (i, j))).map(|(i, j)| at(i, j));
    let lit = ((k * n as f32 - 0.01).ceil() as i32).clamp(0, n);
    let (small, large) = ((1.5 * s).max(0.9), 3.5 * s);
    if near {
        let one = |k: f32| ((k * n as f32 - 0.01).ceil() as i32 - 1).clamp(0, n - 1);
        g.dots(all(0, n), 2.8 * s, fill);
        let open = one(b.middle.unwrap_or(0) as f32 / 100.0);
        g.dots(all(open, open + 1), 1.2 * s, b.ink);
        let now = one(k);
        return g.dots(all(now, now + 1), large, b.ink);
    }
    g.dots(all(0, lit), large, fill);
    g.dots(all(lit, n), small, track);
}

/// The bars of a barcode: from where to where, in each 30 pixels.
const BARS: [(f32, f32); 7] = [(0.0, 2.0), (4.0, 5.0), (8.0, 11.0), (13.0, 14.0), (16.0, 20.0), (22.0, 23.0), (25.0, 27.0)];

pub fn code(g: &G, s: f32, b: &Bar, r: Spot, (track, fill): (u32, u32), (k, near): (f32, bool)) {
    let (long, thick) = sides(b, r);
    let end = if near { long } else { (long * k).round() };
    let put = |from: f32, to: f32, c: u32| {
        let (x, y, w, h) = part(b, r, from, to - from, 0.0, thick);
        g.round_rect(x, y, w, h, 0.0, c, 255);
    };
    for i in 0..(long / (30.0 * s)).ceil() as i32 {
        for (from, to) in BARS {
            let at = |v: f32| ((i as f32 * 30.0 + v) * s).round();
            let (from, to) = (at(from), at(to).max(at(from) + 1.0).min(long));
            if from >= long {
                break;
            }
            if from < end {
                put(from, to.min(end), fill);
            }
            if to > end {
                put(from.max(end), to, track);
            }
        }
    }
    if near {
        let mark = |k: f32, wide: f32| put((long * k - wide / 2.0).clamp(0.0, long - wide), (long * k + wide / 2.0).clamp(wide, long), b.ink);
        mark(b.middle.unwrap_or(0) as f32 / 100.0, 2.0 * s);
        mark(k, 6.0 * s);
    }
}

/// Short lines one after the other.
pub fn dashes(g: &G, s: f32, (x, y, w, h): Spot, color: u32, down: bool) {
    let (long, dash, gap) = (if down { h } else { w }, (5.0 * s).round() as i32, (4.0 * s).round().max(1.0) as i32);
    let mut at = 0;
    while at < long {
        let len = dash.min(long - at);
        let r = if down { (x, y + at, w, len) } else { (x + at, y, len, h) };
        g.round_rect(r.0, r.1, r.2, r.3, 0.0, color, 255);
        at += dash + gap;
    }
}

/// Dots on a square, but not in a circle in its middle.
pub fn ring(g: &G, s: f32, (x, y, w, h): Spot, color: u32, dot: f32) {
    let side = w.min(h) as f32;
    let n = (side / (5.2 * s)).round().max(3.0) as i32;
    let step = side / n as f32;
    let middle = side / 2.0;
    let all = (0..n * n).map(|i| ((i % n) as f32 * step + step / 2.0, (i / n) as f32 * step + step / 2.0));
    let there = all.filter(|p| (p.0 - middle).hypot(p.1 - middle) > middle * 0.68);
    g.dots(there.map(|p| (x as f32 + p.0, y as f32 + p.1)), dot * s, color);
}
