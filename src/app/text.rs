//! Fonts and text measuring for what is drawn with GDI.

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

pub fn colorref(c: u32) -> COLORREF {
    COLORREF((c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff))
}

pub fn handle(f: Font) -> HFONT {
    thread_local!(static FONTS: RefCell<HashMap<Font, HFONT>> = RefCell::new(HashMap::new()));
    FONTS.with(|m| {
        *m.borrow_mut().entry(f).or_insert_with(|| {
            let face = wide("Segoe UI");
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
                    CLEARTYPE_QUALITY.0 as u32,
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
    let flags = match align {
        Align::Left => DT_LEFT,
        Align::Center => DT_CENTER,
        Align::Right => DT_RIGHT,
    };
    unsafe {
        let old = SelectObject(dc, handle(f));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, colorref(color));
        let mut w: Vec<u16> = text.encode_utf16().collect();
        let mut r = r;
        DrawTextW(dc, &mut w, &mut r, flags | DT_END_ELLIPSIS | DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER);
        SelectObject(dc, old);
    }
}
