//! The popup as the user designed it: its pages, and which device is where on them, how big, and under
//! which name.

use crate::core::protocol::Device;
use serde::{Deserialize, Serialize};

pub const COLUMNS: std::ops::RangeInclusive<usize> = 3..=8;
pub const ROWS: std::ops::RangeInclusive<usize> = 3..=10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Size {
    /// One cell: a button.
    Small,
    /// Two on top of each other: a slider.
    Tall,
    /// Two by two: with the controls of its kind.
    Large,
    /// Four beside each other and two high: with a picture.
    Banner,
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
            Size::Banner => (4, 2),
        }
    }
}

/// A device on the popup.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tile {
    pub device: String,
    pub size: Size,
    pub col: usize,
    pub row: usize,
    /// As last seen, to show the tile before Home Assistant has answered.
    pub name: String,
    pub icon: Option<String>,
    /// What the user calls it, and the icon they picked. Empty: as in Home Assistant.
    pub own_name: String,
    pub own_icon: String,
    /// Does something risky without asking first.
    pub at_once: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    pub name: String,
    pub tiles: Vec<Tile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Layout {
    pub columns: usize,
    pub rows: usize,
    /// Always at least one.
    pub pages: Vec<Page>,
}

impl Default for Layout {
    /// About the shape of an iPhone.
    fn default() -> Self {
        Layout { columns: 4, rows: 8, pages: vec![Page::default()] }
    }
}

/// Column and row.
pub type Spot = (usize, usize);

impl Layout {
    pub fn tiles(&self) -> impl Iterator<Item = &Tile> {
        self.pages.iter().flat_map(|p| &p.tiles)
    }

    pub fn tiles_mut(&mut self) -> impl Iterator<Item = &mut Tile> {
        self.pages.iter_mut().flat_map(|p| &mut p.tiles)
    }

    pub fn is_empty(&self) -> bool {
        self.tiles().next().is_none()
    }

    pub fn tile(&self, device: &str) -> Option<&Tile> {
        self.tiles().find(|t| t.device == device)
    }

    pub fn tile_mut(&mut self, device: &str) -> Option<&mut Tile> {
        self.tiles_mut().find(|t| t.device == device)
    }

    /// The page a device is on.
    pub fn page_of(&self, device: &str) -> Option<usize> {
        self.pages.iter().position(|p| p.tiles.iter().any(|t| t.device == device))
    }

    /// The spot nearest to `at` where all of a tile is on the page.
    pub fn within(&self, size: Size, at: Spot) -> Spot {
        let (w, h) = size.cells();
        (at.0.min(self.columns.saturating_sub(w)), at.1.min(self.rows.saturating_sub(h)))
    }

    /// The widest tile needs four columns.
    fn narrow(&self, t: &mut Tile) {
        if t.size.cells().0 > self.columns {
            t.size = Size::Large;
        }
    }

    fn free(&self, page: usize, size: Size, at: Spot) -> bool {
        let (w, h) = size.cells();
        at.0 + w <= self.columns && at.1 + h <= self.rows && !self.pages[page].tiles.iter().any(|t| overlap(t, size, at))
    }

    /// A free spot on a page: the one nearest to `near`, or the first.
    fn spot(&self, page: usize, size: Size, near: Option<Spot>) -> Option<Spot> {
        let all = (0..self.rows).flat_map(|r| (0..self.columns).map(move |c| (c, r))).filter(|at| self.free(page, size, *at));
        match near {
            None => all.into_iter().next(),
            Some(n) => all.min_by_key(|at| at.0.abs_diff(n.0).pow(2) + at.1.abs_diff(n.1).pow(2)),
        }
    }

    /// Puts a tile on `page` where there is room, else on one of the pages after it, if need be a new one.
    /// Returns the page.
    pub fn settle(&mut self, mut t: Tile, page: usize, near: Option<Spot>) -> usize {
        self.narrow(&mut t);
        let mut page = page.min(self.pages.len() - 1);
        let mut near = near;
        loop {
            if let Some(at) = self.spot(page, t.size, near) {
                (t.col, t.row) = at;
                self.pages[page].tiles.push(t);
                return page;
            }
            (page, near) = (page + 1, None);
            if page == self.pages.len() {
                self.pages.push(Page::default());
            }
        }
    }

    pub fn remove(&mut self, device: &str) -> Option<Tile> {
        self.pages.iter_mut().find_map(|p| p.tiles.iter().position(|t| t.device == device).map(|i| p.tiles.remove(i)))
    }

    /// Puts a tile, new or moved, at a spot of a page. What is in its way makes room: it takes the place
    /// the tile left, if it fits there, else the nearest free one.
    pub fn put(&mut self, mut t: Tile, page: usize, at: Spot) {
        self.narrow(&mut t);
        let page = page.min(self.pages.len() - 1);
        let left = self.page_of(&t.device).filter(|p| *p == page).and_then(|_| self.tile(&t.device)).map(|t| (t.col, t.row));
        self.remove(&t.device);
        let size = t.size;
        (t.col, t.row) = self.within(size, at);
        let at = (t.col, t.row);
        let (away, stay): (Vec<Tile>, Vec<Tile>) = std::mem::take(&mut self.pages[page].tiles).into_iter().partition(|o| overlap(o, size, at));
        self.pages[page].tiles = stay;
        self.pages[page].tiles.push(t);
        for o in away {
            let from = (o.col, o.row);
            let near = left.filter(|l| self.free(page, o.size, *l)).unwrap_or(from);
            self.settle(o, page, Some(near));
        }
    }

    pub fn resize(&mut self, device: &str, size: Size) {
        if let (Some(page), Some(t)) = (self.page_of(device), self.tile(device).cloned()) {
            let at = (t.col, t.row);
            self.put(Tile { size, ..t }, page, at);
        }
    }

    /// Changes the number of columns and rows. Tiles that no longer fit go to the next free spot.
    pub fn set_grid(&mut self, columns: usize, rows: usize) {
        self.columns = columns.clamp(*COLUMNS.start(), *COLUMNS.end());
        self.rows = rows.clamp(*ROWS.start(), *ROWS.end());
        self.tidy();
    }

    /// Whatever stands outside of a page, on another tile, or twice, is put right.
    pub fn tidy(&mut self) {
        self.columns = self.columns.clamp(*COLUMNS.start(), *COLUMNS.end());
        self.rows = self.rows.clamp(*ROWS.start(), *ROWS.end());
        if self.pages.is_empty() {
            self.pages.push(Page::default());
        }
        let mut seen = std::collections::HashSet::new();
        let mut homeless = vec![];
        for i in 0..self.pages.len() {
            for mut t in std::mem::take(&mut self.pages[i].tiles) {
                self.narrow(&mut t);
                if !seen.insert(t.device.clone()) {
                    continue;
                }
                if self.free(i, t.size, (t.col, t.row)) {
                    self.pages[i].tiles.push(t);
                } else {
                    homeless.push((i, t));
                }
            }
        }
        for (i, t) in homeless {
            self.settle(t, i, None);
        }
    }

    /// Takes a page away with what is on it. There is always one left.
    pub fn remove_page(&mut self, page: usize) {
        if self.pages.len() > 1 && page < self.pages.len() {
            self.pages.remove(page);
        }
    }

    /// The popup of version 0.4, which had an order and no places.
    pub fn from_order(tiles: Vec<Tile>) -> Layout {
        let mut l = Layout::default();
        for t in tiles {
            l.settle(t, 0, None);
        }
        l
    }
}

fn overlap(t: &Tile, size: Size, at: Spot) -> bool {
    let ((tw, th), (w, h)) = (t.size.cells(), size.cells());
    t.col < at.0 + w && at.0 < t.col + tw && t.row < at.1 + h && at.1 < t.row + th
}

/// Where a slider of the device stands, in percent, and its low end. None: it has no level.
pub fn level(d: &Device) -> Option<(u8, u8)> {
    let can = d.can.iter().any(|c| c == "level");
    match d.kind.as_str() {
        "light" if d.can_dim => Some(if d.on == Some(true) { (d.brightness.unwrap_or(100), 1) } else { (0, 1) }),
        "fan" if can => Some((if d.on == Some(true) { d.level.unwrap_or(0) } else { 0 }, 0)),
        "cover" | "valve" | "media_player" | "volume" if can => Some((d.level.unwrap_or(0), 0)),
        "number" | "input_number" => crate::core::home::to_level(d).map(|l| (l, 0)),
        _ => None,
    }
}

/// The sizes a device can have on so many columns, from small to large.
pub fn sizes(d: &Device, columns: usize) -> Vec<Size> {
    let mut out = vec![Size::Small, Size::Wide];
    let tall = level(d).is_some();
    if tall {
        out.push(Size::Tall);
    }
    let large = match d.kind.as_str() {
        "media_player" | "climate" | "cover" | "valve" | "vacuum" | "humidifier" | "number" | "input_number" => true,
        "light" => tall || d.can_color || d.can_temp,
        "fan" => tall,
        "camera" => true,
        _ => false,
    };
    if large {
        out.push(Size::Large);
    }
    if matches!(d.kind.as_str(), "media_player" | "camera") && columns >= Size::Banner.cells().0 {
        out.push(Size::Banner);
    }
    out
}

/// The size a device starts with.
pub fn first_size(d: &Device) -> Size {
    match d.kind.as_str() {
        "media_player" | "climate" => Size::Large,
        "volume" => Size::Tall,
        "camera" => Size::Banner,
        "macro" | "weather" => Size::Wide,
        _ => Size::Small,
    }
}

/// Up to the next or previous `by`: what a press on plus or minus does to the grid, within what fits.
pub fn grid_step(now: usize, up: bool, range: &std::ops::RangeInclusive<usize>, most: usize) -> usize {
    let next = if up { now + 1 } else { now.saturating_sub(1) };
    // (already larger than fits: only smaller)
    next.clamp(*range.start(), (*range.end()).min(most.max(now)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Size::*;

    fn tile(device: &str, size: Size, col: usize, row: usize) -> Tile {
        Tile { device: device.into(), size, col, row, ..Default::default() }
    }

    fn at(l: &Layout, device: &str) -> (usize, usize, usize) {
        let t = l.tile(device).unwrap();
        (l.page_of(device).unwrap(), t.col, t.row)
    }

    fn whole(l: &Layout) {
        for p in &l.pages {
            for (i, a) in p.tiles.iter().enumerate() {
                let (w, h) = a.size.cells();
                assert!(a.col + w <= l.columns && a.row + h <= l.rows, "{a:?} is outside");
                assert!(!p.tiles[i + 1..].iter().any(|b| overlap(b, a.size, (a.col, a.row))), "{a:?} is covered");
            }
        }
    }

    #[test]
    fn the_old_order_becomes_places() {
        let old = [Wide, Tall, Tall, Wide, Large, Large, Small].iter().enumerate().map(|(i, s)| tile(&i.to_string(), *s, 0, 0)).collect();
        let l = Layout::from_order(old);
        let all: Vec<_> = (0..7).map(|i| at(&l, &i.to_string())).collect();
        assert_eq!(all, [(0, 0, 0), (0, 2, 0), (0, 3, 0), (0, 0, 1), (0, 0, 2), (0, 2, 2), (0, 0, 4)]);
        whole(&l);
        // more than one page
        let l = Layout::from_order((0..9).map(|i| tile(&i.to_string(), Large, 0, 0)).collect());
        assert_eq!((l.pages.len(), at(&l, "8")), (2, (1, 0, 0)));
    }

    #[test]
    fn a_tile_goes_where_it_is_dropped_and_gaps_stay() {
        let mut l = Layout::default();
        l.put(tile("a", Small, 0, 0), 0, (2, 5));
        l.put(tile("b", Large, 0, 0), 0, (3, 7));
        assert_eq!((at(&l, "a"), at(&l, "b")), ((0, 2, 5), (0, 2, 6)));
        // onto another one: they change places
        l.put(tile("c", Small, 0, 0), 0, (0, 0));
        l.put(l.tile("a").unwrap().clone(), 0, (0, 0));
        assert_eq!((at(&l, "a"), at(&l, "c")), ((0, 0, 0), (0, 2, 5)));
        // a larger one pushes what is under it aside, and only that
        l.put(tile("d", Large, 0, 0), 0, (0, 0));
        assert_eq!((at(&l, "d"), at(&l, "b"), at(&l, "c")), ((0, 0, 0), (0, 2, 6), (0, 2, 5)));
        assert_ne!(at(&l, "a"), (0, 0, 0));
        whole(&l);
        // to another page
        l.pages.push(Page::default());
        l.put(l.tile("d").unwrap().clone(), 1, (1, 1));
        assert_eq!((at(&l, "d"), l.tiles().count()), ((1, 1, 1), 4));
    }

    #[test]
    fn a_full_page_passes_on() {
        let mut l = Layout::default();
        for i in 0..32 {
            l.settle(tile(&i.to_string(), Small, 0, 0), 0, None);
        }
        assert_eq!(l.pages.len(), 1);
        l.put(tile("x", Small, 0, 0), 0, (1, 1));
        assert_eq!((at(&l, "x"), at(&l, "5")), ((0, 1, 1), (1, 0, 0)));
        l.resize("x", Large);
        assert_eq!((l.tiles().count(), l.pages[1].tiles.len()), (33, 4));
        whole(&l);
    }

    #[test]
    fn a_smaller_grid_loses_nothing() {
        let mut l = Layout::default();
        l.put(tile("a", Small, 0, 0), 0, (3, 7));
        l.put(tile("b", Large, 0, 0), 0, (2, 2));
        l.put(tile("c", Small, 0, 0), 0, (0, 0));
        l.set_grid(3, 3);
        assert_eq!((l.columns, l.rows, l.tiles().count(), at(&l, "c")), (3, 3, 3, (0, 0, 0)));
        whole(&l);
        // (the widest tile becomes a square one)
        l.set_grid(4, 3);
        l.settle(tile("w", Banner, 0, 0), 0, None);
        l.set_grid(3, 3);
        assert_eq!(l.tile("w").unwrap().size, Large);
        l.put(tile("w", Banner, 0, 0), 0, (0, 0));
        whole(&l);
        l.remove("w");
        l.set_grid(99, 0);
        assert_eq!((l.columns, l.rows), (8, 3));
        for _ in 0..3 {
            l.remove_page(0);
        }
        assert_eq!(l.pages.len(), 1);
    }

    #[test]
    fn odd_settings_are_put_right() {
        let mut l: Layout = serde_json::from_str(r#"{"columns":0,"rows":500,"pages":[]}"#).unwrap();
        l.tidy();
        assert_eq!((l.columns, l.rows, l.pages.len()), (3, 10, 1));
        l.pages[0].tiles = vec![tile("a", Wide, 2, 0), tile("a", Small, 0, 0), tile("b", Small, 1, 1), tile("c", Small, 1, 1)];
        l.tidy();
        assert_eq!(l.tiles().count(), 3);
        whole(&l);
        assert_eq!(serde_json::from_str::<Size>(r#""huge""#).unwrap(), Wide);
    }

    #[test]
    fn sizes_follow_the_kind() {
        let d = |kind: &str| Device { kind: kind.into(), ..Default::default() };
        assert_eq!(sizes(&d("scene"), 4), [Small, Wide]);
        assert_eq!(sizes(&d("light"), 4), [Small, Wide]);
        let dim = Device { can_dim: true, on: Some(true), brightness: Some(40), ..d("light") };
        assert_eq!((sizes(&dim, 4), level(&dim)), (vec![Small, Wide, Tall, Large], Some((40, 1))));
        for k in ["scene", "light", "climate", "media_player", "lock", "sensor"] {
            assert!(sizes(&d(k), 3).contains(&first_size(&d(k))));
        }
    }

    #[test]
    fn the_grid_grows_as_far_as_it_fits() {
        assert_eq!(grid_step(8, true, &ROWS, 9), 9);
        assert_eq!(grid_step(9, true, &ROWS, 9), 9);
        assert_eq!(grid_step(8, true, &ROWS, 6), 8);
        assert_eq!(grid_step(8, false, &ROWS, 6), 7);
        assert_eq!(grid_step(3, false, &ROWS, 6), 3);
    }
}
