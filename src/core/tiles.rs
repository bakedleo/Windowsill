//! The tiles of the popup: which devices are on it, how big, and where each goes.

use crate::core::protocol::Device;
use serde::{Deserialize, Serialize};

pub const COLUMNS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Size {
    /// One cell: a button.
    Small,
    /// Two on top of each other: a slider.
    Tall,
    /// Two by two: with the controls of its kind.
    Large,
    /// Two beside each other: icon, name and state. (Also for a size of a later version.)
    #[default]
    #[serde(other)]
    Wide,
}

impl Size {
    /// Columns and rows.
    pub fn cells(self) -> (usize, usize) {
        match self {
            Size::Small => (1, 1),
            Size::Wide => (2, 1),
            Size::Tall => (1, 2),
            Size::Large => (2, 2),
        }
    }
}

/// A device on the popup.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tile {
    pub device: String,
    pub size: Size,
    /// As last seen, to show the tile before Home Assistant has answered.
    pub name: String,
    pub icon: Option<String>,
}

/// Where a slider of the device stands, in percent, and its low end. None: it has no level.
pub fn level(d: &Device) -> Option<(u8, u8)> {
    let can = d.can.iter().any(|c| c == "level");
    match d.kind.as_str() {
        "light" if d.can_dim => Some(if d.on == Some(true) { (d.brightness.unwrap_or(100), 1) } else { (0, 1) }),
        "fan" if can => Some((if d.on == Some(true) { d.level.unwrap_or(0) } else { 0 }, 0)),
        "cover" | "valve" | "media_player" if can => Some((d.level.unwrap_or(0), 0)),
        "number" | "input_number" => crate::core::home::to_level(d).map(|l| (l, 0)),
        _ => None,
    }
}

/// The sizes a device can have. The first is what it starts with.
pub fn sizes(d: &Device) -> Vec<Size> {
    use Size::*;
    let tall = level(d).is_some();
    let mut out = match d.kind.as_str() {
        "scene" | "script" | "button" | "input_button" => vec![Small, Wide],
        "media_player" | "climate" => vec![Large, Wide, Small],
        "light" if tall || d.can_color || d.can_temp => vec![Wide, Large, Small],
        "fan" if tall => vec![Wide, Large, Small],
        "cover" | "valve" | "vacuum" | "humidifier" | "number" | "input_number" => vec![Wide, Large, Small],
        _ => vec![Wide, Small],
    };
    if tall {
        out.push(Tall);
    }
    out
}

/// The size after `now`.
pub fn next_size(d: &Device, now: Size) -> Size {
    let all = sizes(d);
    let i = all.iter().position(|s| *s == now).map_or(0, |i| (i + 1) % all.len());
    all[i]
}

/// Puts each tile, in their order, in the first place it fits. Returns column and row of each, and the
/// number of rows.
pub fn pack(sizes: &[Size]) -> (Vec<(usize, usize)>, usize) {
    let mut taken: Vec<[bool; COLUMNS]> = vec![];
    let mut out = vec![];
    for (w, h) in sizes.iter().map(|s| s.cells()) {
        let free = |x: usize, y: usize| (y..y + h).all(|r| (x..x + w).all(|c| taken.get(r).is_none_or(|t| !t[c])));
        let (x, y) = (0..).find_map(|y| (0..=COLUMNS - w).find(|x| free(*x, y)).map(|x| (x, y))).expect("there is always a next row");
        if taken.len() < y + h {
            taken.resize(y + h, [false; COLUMNS]);
        }
        taken[y..y + h].iter_mut().for_each(|r| r[x..x + w].fill(true));
        out.push((x, y));
    }
    (out, taken.len())
}

/// The place in the order that brings tile `from` closest to where it is held: `at` is the middle of it,
/// in cells.
pub fn nearest(sizes: &[Size], from: usize, at: (f32, f32)) -> usize {
    let (w, h) = sizes[from].cells();
    let away = |to: usize| {
        let mut order = sizes.to_vec();
        let s = order.remove(from);
        order.insert(to, s);
        let (x, y) = pack(&order).0[to];
        (x as f32 + w as f32 / 2.0 - at.0).hypot(y as f32 + h as f32 / 2.0 - at.1)
    };
    // (its present place wins a draw, so that it does not jump about)
    let mut best = (from, away(from) - 0.01);
    for to in (0..sizes.len()).filter(|i| *i != from) {
        let d = away(to);
        if d < best.1 {
            best = (to, d);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use Size::*;

    #[test]
    fn tiles_fill_the_gaps() {
        let (at, rows) = pack(&[Wide, Tall, Tall, Wide, Large, Large, Small]);
        assert_eq!(at, [(0, 0), (2, 0), (3, 0), (0, 1), (0, 2), (2, 2), (0, 4)]);
        assert_eq!(rows, 5);
        assert_eq!(pack(&[]).1, 0);
        // a small one goes back to where there is still room
        assert_eq!(pack(&[Small, Wide, Large, Small]).0, [(0, 0), (1, 0), (0, 1), (3, 0)]);
    }

    #[test]
    fn a_held_tile_goes_where_it_is_held() {
        let all = [Small, Small, Small, Small];
        assert_eq!(nearest(&all, 0, (2.5, 0.5)), 2);
        assert_eq!(nearest(&all, 3, (0.4, 0.6)), 0);
        assert_eq!(nearest(&all, 1, (1.6, 0.5)), 1);
        // far below everything: the end
        assert_eq!(nearest(&[Wide, Wide, Wide], 0, (1.0, 5.0)), 2);
    }

    #[test]
    fn sizes_follow_the_kind() {
        let d = |kind: &str| Device { kind: kind.into(), ..Default::default() };
        assert_eq!(sizes(&d("scene")), [Small, Wide]);
        assert_eq!(sizes(&d("light")), [Wide, Small]);
        let dim = Device { can_dim: true, on: Some(true), brightness: Some(40), ..d("light") };
        assert_eq!((sizes(&dim), level(&dim)), (vec![Wide, Large, Small, Tall], Some((40, 1))));
        let mut s = Wide;
        for want in [Large, Small, Tall, Wide] {
            s = next_size(&dim, s);
            assert_eq!(s, want);
        }
        // it had a slider once, and has none now
        assert_eq!(next_size(&d("switch"), Tall), Wide);
        assert_eq!(serde_json::from_str::<Size>(r#""huge""#).unwrap(), Wide);
    }
}
