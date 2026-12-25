//! Fonts and text measuring for what is drawn with GDI.

use crate::app::paint::G;
use crate::app::sys::wide;
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Gdi::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Font {
    /// Cell height in pixels.
    pub px: i32,
    pub weight: u16,
}

/// Segoe UI at `size` (as in CSS px) and display scale `s`.
pub fn font(size: f32, weight: u16, s: f32) -> Font {
    Font { px: (size * 1.33 * s).round().max(6.0) as i32, weight }
}

/// Fonts for what lies over video: `smooth`, as a video has no colored edges.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Face {
    Plain,
    Smooth,
    /// Windows' own symbols, as Porchlight has them.
    Symbols,
}

/// "Segoe Fluent Icons" is part of Windows 11, "Segoe MDL2 Assets" of Windows 10. Both have the same symbols.
fn symbols() -> &'static str {
    static FLUENT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    const FONTS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";
    let fluent = || crate::app::sys::reg_string(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, FONTS, "Segoe Fluent Icons (TrueType)").is_some();
    if *FLUENT.get_or_init(fluent) {
        "Segoe Fluent Icons"
    } else {
        "Segoe MDL2 Assets"
    }
}

pub fn colorref(c: u32) -> COLORREF {
    COLORREF((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff))
}

pub fn handle(f: Font) -> HFONT {
    handle_of(f, Face::Plain)
}

fn handle_of(f: Font, kind: Face) -> HFONT {
    thread_local!(static FONTS: RefCell<HashMap<(Font, Face), HFONT>> = RefCell::new(HashMap::new()));
    FONTS.with(|m| {
        *m.borrow_mut().entry((f, kind)).or_insert_with(|| {
            let face = wide(if kind == Face::Symbols { symbols() } else { "Segoe UI" });
            let quality = if kind == Face::Plain { CLEARTYPE_QUALITY } else { ANTIALIASED_QUALITY };
            unsafe {
                CreateFontW(
                    f.px,
                    0,
                    0,
                    0,
                    f.weight as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET.0 as u32,
                    OUT_DEFAULT_PRECIS.0 as u32,
                    CLIP_DEFAULT_PRECIS.0 as u32,
                    quality.0 as u32,
                    (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                    PCWSTR(face.as_ptr()),
                )
            }
        })
    })
}

/// Width of `text`, in pixels.
pub fn measure(text: &str, f: Font) -> i32 {
    if text.is_empty() {
        return 0;
    }
    unsafe {
        let dc = GetDC(None);
        let old = SelectObject(dc, handle(f));
        let w: Vec<u16> = text.encode_utf16().collect();
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
        SelectObject(dc, old);
        ReleaseDC(None, dc);
        sz.cx
    }
}

/// The lines a text takes at this width, `most` at most; the last one may be too long, and is cut off
/// when it is drawn.
pub fn wrap(text: &str, f: Font, width: i32, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for part in text.lines() {
        let mut line = String::new();
        for word in part.split_whitespace() {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if line.is_empty() || measure(&longer, f) <= width {
                line = longer;
            } else {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.len() > most {
        let rest = lines.split_off(most).join(" ");
        if let Some(l) = lines.last_mut() {
            *l = format!("{l} {rest}");
        }
    }
    lines
}

/// A few characters as large as they fit into a square of `size` pixels, as coverage values. They are drawn
/// large and then made smaller: what is too wide becomes narrower first, and only then smaller.
pub fn fitted(text: &str, size: u32) -> Vec<u8> {
    const MORE: i32 = 8;
    let n = size as i32;
    // (digits are about half as high as the cell of the font)
    let f = Font { px: n * MORE, weight: 700 };
    let (w, h) = (measure(text, f).max(1) + 2 * MORE, n * MORE);
    let px = crate::app::gdi::pixels(w, h, |dc| {
        crate::app::gdi::fill(dc, RECT { left: 0, top: 0, right: w, bottom: h }, COLORREF(0));
        draw(dc, RECT { left: 0, top: 0, right: w, bottom: h }, text, f, 0xffffff, Align::Center);
    });
    let lit = |x: i32, y: i32| px[(y * w + x) as usize] >> 8 & 0xff;
    let xs: Vec<i32> = (0..w).filter(|x| (0..h).any(|y| lit(*x, y) > 60)).collect();
    let ys: Vec<i32> = (0..h).filter(|y| (0..w).any(|x| lit(x, *y) > 60)).collect();
    let (Some(l), Some(r), Some(t), Some(b)) = (xs.first(), xs.last(), ys.first(), ys.last()) else {
        return vec![0; (size * size) as usize];
    };
    let (tw, th) = ((r - l + 1) as f32, (b - t + 1) as f32);
    let n = n as f32;
    let high = (n * 0.72 / th).min(n / tw / 0.68);
    let wide = high.min(n / tw);
    let (left, top) = ((n - tw * wide) / 2.0, (n - th * high) / 2.0);
    // (the average of what falls on a pixel)
    let mut out = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let from = |v: u32, at: f32, k: f32, o: i32| ((v as f32 - at) / k + o as f32, (v as f32 + 1.0 - at) / k + o as f32);
            let ((x0, x1), (y0, y1)) = (from(x, left, wide, *l), from(y, top, high, *t));
            let (mut sum, mut all) = (0u32, 0u32);
            for sy in y0.round() as i32..(y1.round() as i32).max(y0.round() as i32 + 1) {
                for sx in x0.round() as i32..(x1.round() as i32).max(x0.round() as i32 + 1) {
                    all += 1;
                    if (0..w).contains(&sx) && (0..h).contains(&sy) {
                        sum += lit(sx, sy);
                    }
                }
            }
            out.push((sum / all) as u8);
        }
    }
    out
}

/// One line over video, as Porchlight's video player draws it: with smooth edges, and with a soft shadow where it
/// has no ground of its own.
pub fn over(g: &G, r: RECT, text: &str, f: Font, color: u32, align: Align, shadow: bool) {
    draw_over(g, r, text, f, Face::Smooth, color, align, shadow);
}

/// One of Windows' symbols in the middle of `r`, `px` high.
pub fn symbol(g: &G, r: RECT, sign: &str, px: i32, color: u32) {
    draw_over(g, r, sign, Font { px, weight: 400 }, Face::Symbols, color, Align::Center, false);
}

#[allow(clippy::too_many_arguments)]
fn draw_over(g: &G, r: RECT, text: &str, f: Font, face: Face, color: u32, align: Align, shadow: bool) {
    let reach = if shadow { (f.px / 6).max(2) } else { 0 };
    let (tw, th) = (r.right - r.left, r.bottom - r.top);
    if text.is_empty() || tw <= 0 || th <= 0 {
        return;
    }
    let (w, h) = (tw + 2 * reach, th + 2 * reach);
    // (drawn larger and made smaller: Windows bends small letters to whole pixels, a video player does not)
    const K: i32 = 4;
    let px = crate::app::gdi::pixels(w * K, h * K, |dc| {
        crate::app::gdi::fill(dc, RECT { left: 0, top: 0, right: w * K, bottom: h * K }, COLORREF(0));
        let inner = RECT { left: reach * K, top: reach * K, right: (reach + tw) * K, bottom: (reach + th) * K };
        draw_with(dc, inner, text, handle_of(Font { px: f.px * K, ..f }, face), 0xffffff, align);
    });
    let mut ink = vec![0.0f32; (w * h) as usize];
    for (i, p) in px.iter().enumerate() {
        let (x, y) = (i as i32 % (w * K) / K, i as i32 / (w * K) / K);
        ink[(y * w + x) as usize] += (p >> 8 & 0xff) as f32 / (255 * K * K) as f32;
    }
    let dark = if shadow { blurred(&ink, w as usize, h as usize, reach as usize / 2) } else { vec![] };
    let part = |shift: u32| (color >> shift & 0xff) as f32;
    let out: Vec<u32> = ink
        .iter()
        .enumerate()
        .map(|(i, a)| {
            // (the shadow is black: it adds only to how much is covered)
            let all = a + (1.0 - a) * dark.get(i).map_or(0.0, |d| (d * 1.6).min(1.0) * 0.56);
            ((all * 255.0).round() as u32) << 24 | ((part(16) * a).round() as u32) << 16 | ((part(8) * a).round() as u32) << 8 | (part(0) * a).round() as u32
        })
        .collect();
    g.image(&out, w, h, r.left - reach, r.top - reach);
}

/// The average of what is up to `by` away, twice.
fn blurred(v: &[f32], w: usize, h: usize, by: usize) -> Vec<f32> {
    let line = |v: &[f32], n: usize, m: usize, step: usize, next: usize| {
        let mut out = vec![0.0; v.len()];
        for j in 0..m {
            for i in 0..n {
                let (a, b) = (i.saturating_sub(by), (i + by).min(n - 1));
                out[j * next + i * step] = (a..=b).map(|k| v[j * next + k * step]).sum::<f32>() / (2 * by + 1) as f32;
            }
        }
        out
    };
    let mut v = v.to_vec();
    for _ in 0..2 {
        v = line(&line(&v, w, h, 1, w), h, w, w, 1);
    }
    v
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One line, centred top to bottom, with "..." when it is too long.
pub fn draw(dc: HDC, r: RECT, text: &str, f: Font, color: u32, align: Align) {
    // (Windows reads the first character even of a text of length 0)
    if text.is_empty() {
        return;
    }
    draw_with(dc, r, text, handle(f), color, align);
}

fn draw_with(dc: HDC, r: RECT, text: &str, f: HFONT, color: u32, align: Align) {
    let flags = match align {
        Align::Left => DT_LEFT,
        Align::Center => DT_CENTER,
        Align::Right => DT_RIGHT,
    };
    unsafe {
        let old = SelectObject(dc, f);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, colorref(color));
        let mut w: Vec<u16> = text.encode_utf16().collect();
        let mut r = r;
        DrawTextW(dc, &mut w, &mut r, flags | DT_END_ELLIPSIS | DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER);
        SelectObject(dc, old);
    }
}
