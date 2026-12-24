//! Material Design Icons, the icons Home Assistant itself uses, so that a room has the same one here.

use ab_glyph::{Font, FontRef, Point};
use std::sync::OnceLock;

static FONT: &[u8] = include_bytes!("../../assets/mdi.ttf");
/// "name codepoint" lines, sorted by name.
static NAMES: &str = include_str!("../../assets/mdi-names.txt");

fn font() -> &'static FontRef<'static> {
    static F: OnceLock<FontRef<'static>> = OnceLock::new();
    F.get_or_init(|| FontRef::try_from_slice(FONT).expect("the icon font"))
}

/// The character of an icon ("mdi:desk" or "desk").
fn find(name: &str) -> Option<char> {
    static LIST: OnceLock<Vec<(&str, &str)>> = OnceLock::new();
    let list = LIST.get_or_init(|| NAMES.lines().filter_map(|l| l.split_once(' ')).collect());
    let name = name.strip_prefix("mdi:").unwrap_or(name);
    let i = list.binary_search_by(|(n, _)| (*n).cmp(name)).ok()?;
    char::from_u32(u32::from_str_radix(list[i].1, 16).ok()?)
}

/// `name` if there is such an icon, else `other`.
pub fn known<'a>(name: Option<&'a str>, other: &'a str) -> &'a str {
    name.filter(|n| find(n).is_some()).unwrap_or(other)
}

/// The icon as `size` x `size` coverage values. `zoom` 1: its 24 x 24 grid fills the square; most icons
/// leave a margin of 2 on it, so small ones may take a little more.
pub fn mask(name: &str, size: u32, zoom: f32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size) as usize];
    let Some(c) = find(name) else { return out };
    let f = font();
    // the font's em is the 24 x 24 grid
    let px = size as f32 * zoom;
    let units = f.units_per_em().unwrap_or(512.0);
    let scale = px * f.height_unscaled() / units;
    let glyph = f.glyph_id(c).with_scale_and_position(scale, Point { x: 0.0, y: 0.0 });
    if let Some(o) = f.outline_glyph(glyph) {
        let b = o.px_bounds();
        // the em square runs from the ascent down; its middle goes to the middle of the picture
        let top = -f.ascent_unscaled() / units * px;
        let em = f.height_unscaled() / units * px;
        let (dx, dy) = ((size as f32 - px) / 2.0, (size as f32 - em) / 2.0 - top);
        o.draw(|x, y, v| {
            let (x, y) = ((x as f32 + b.min.x + dx).round() as i32, (y as f32 + b.min.y + dy).round() as i32);
            if (0..size as i32).contains(&x) && (0..size as i32).contains(&y) {
                let p = &mut out[(y * size as i32 + x) as usize];
                *p = (*p).max((v.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        });
    }
    out
}

/// An icon in one colour (0xRRGGBB), as ARGB pixels, not premultiplied.
pub fn argb(name: &str, size: u32, zoom: f32, color: u32) -> Vec<u32> {
    mask(name, size, zoom).into_iter().map(|a| (a as u32) << 24 | color).collect()
}

/// The same, premultiplied.
pub fn premultiplied(name: &str, size: u32, zoom: f32, color: u32) -> Vec<u32> {
    let ch = |s: u32, a: u32| ((color >> s & 0xff) * a + 127) / 255 << s;
    mask(name, size, zoom).into_iter().map(|a| a as u32).map(|a| a << 24 | ch(16, a) | ch(8, a) | ch(0, a)).collect()
}

/// Names of icons with all of these words in them, those that begin with the first word first.
pub fn search(text: &str, limit: usize) -> Vec<&'static str> {
    let words: Vec<String> = text.to_lowercase().split([' ', '-']).filter(|w| !w.is_empty()).map(Into::into).collect();
    let Some(first) = words.first() else {
        return vec![];
    };
    let mut all: Vec<&str> = NAMES.lines().filter_map(|l| l.split_once(' ')).map(|l| l.0).filter(|n| words.iter().all(|w| n.contains(w.as_str()))).collect();
    all.sort_by_key(|n| (!n.starts_with(first.as_str()), n.len()));
    all.truncate(limit);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_found_and_drawn_in_the_middle() {
        assert!(NAMES.lines().map(|l| l.split(' ').next().unwrap()).is_sorted());
        assert_eq!(known(Some("mdi:desk"), "door"), "mdi:desk");
        assert_eq!(known(Some("phu:something"), "door"), "door");
        assert_eq!(known(None, "door"), "door");
        // a full circle: as far from the left as from the right, from the top as from the bottom
        let n = 48usize;
        let m = mask("circle", n as u32, 1.0);
        let on = |x: usize, y: usize| m[y * n + x] > 127;
        let xs: Vec<usize> = (0..n).filter(|x| (0..n).any(|y| on(*x, y))).collect();
        let ys: Vec<usize> = (0..n).filter(|y| (0..n).any(|x| on(x, *y))).collect();
        for v in [&xs, &ys] {
            assert!((38..=42).contains(&v.len()), "{v:?}");
            assert!(v[0].abs_diff(n - 1 - v[v.len() - 1]) <= 1, "{v:?}");
        }
        assert!(mask("no-such-icon", 16, 1.0).iter().all(|v| *v == 0));
    }
}
