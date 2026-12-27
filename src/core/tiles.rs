//! The popup as the user designed it: its pages, and which device is where on them, how big, and under
//! which name.

use crate::core::card::Card;
use crate::core::hand::{Colors, Held};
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
    /// Four beside each other.
    Row,
    /// Four beside each other and two high: with a picture.
    Banner,
    /// And three high.
    High,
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
            Size::Row => (4, 1),
            Size::Banner => (4, 2),
            Size::High => (4, 3),
        }
    }
}

/// How a tile is drawn. A new one needs its name in `STYLES` and its drawing in src/app/styles.rs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Style {
    Fill,
    Number,
    Rail,
    Split,
    Ambient,
    Ruler,
    Keys,
    Cells,
    Display,
    Line,
    SideKeys,
    Rider,
    Switch,
    Fader,
    Dots,
    Ticket,
    Metro,
    /// The first one there was. (Also for a style of a later version.)
    #[default]
    #[serde(other)]
    Classic,
}

/// All of them with their names, in the order they are offered in.
pub const STYLES: [(Style, &str); 18] = [
    (Style::Classic, "Classic"),
    (Style::Fill, "Fill"),
    (Style::Number, "Big Number"),
    (Style::Rail, "Rail"),
    (Style::Split, "Split"),
    (Style::Ambient, "Ambient"),
    (Style::Ruler, "Ruler"),
    (Style::Keys, "Keys"),
    (Style::Cells, "Cells"),
    (Style::Display, "Display"),
    (Style::Line, "Line"),
    (Style::SideKeys, "Side Keys"),
    (Style::Rider, "Rider"),
    (Style::Switch, "Switch"),
    (Style::Fader, "Fader"),
    (Style::Dots, "Dots"),
    (Style::Ticket, "Ticket"),
    (Style::Metro, "Metro"),
];

/// Before the number of a card, in place of the id of a device.
pub const CARD: &str = "card:";

/// A device on the popup, or a card with controls of this PC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tile {
    /// For a card: "card:" and its number.
    pub device: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card: Option<Card>,
    pub size: Size,
    /// None: the one of the popup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<Style>,
    pub col: usize,
    pub row: usize,
    /// As last seen, to show the tile before Home Assistant has answered.
    pub name: String,
    pub icon: Option<String>,
    /// What the user calls it, and the icon they picked. Empty: as in Home Assistant.
    pub own_name: String,
    pub own_icon: String,
    pub show_icon: bool,
    pub show_name: bool,
    /// Does something risky without asking first.
    pub at_once: bool,
}

impl Default for Tile {
    fn default() -> Self {
        let text = String::new;
        Tile {
            device: text(),
            card: None,
            size: Size::default(),
            style: None,
            col: 0,
            row: 0,
            name: text(),
            icon: None,
            own_name: text(),
            own_icon: text(),
            show_icon: true,
            show_name: true,
            at_once: false,
        }
    }
}

impl Tile {
    /// Columns and rows it takes. A card is never wider than the popup.
    pub fn cells(&self, columns: usize) -> Cells {
        let (w, h) = self.size.cells();
        (if self.card.is_some() { w.min(columns) } else { w }, h)
    }

    /// Shows its icon or its name, or no longer. With neither there would be nothing to see: one of them stays.
    pub fn show(&mut self, icon: bool, name: bool) {
        (self.show_icon, self.show_name) = match (icon, name) {
            (false, false) if self.show_icon && self.show_name => (false, true),
            (false, false) => (!self.show_icon, !self.show_name),
            both => both,
        };
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    pub name: String,
    pub tiles: Vec<Tile>,
    /// It shows its cards (see hand.rs). Its tiles wait until it shows them again: they are not on the popup.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub as_cards: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<Held>,
    #[serde(skip_serializing_if = "Colors::is_plain")]
    pub colors: Colors,
}

impl Page {
    /// The tiles that are on the popup.
    pub fn shown(&self) -> &[Tile] {
        if self.as_cards {
            &[]
        } else {
            &self.tiles
        }
    }

    /// Its cards, if it shows cards.
    pub fn held(&self) -> Option<&[Held]> {
        self.as_cards.then_some(&self.cards[..])
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Layout {
    pub columns: usize,
    pub rows: usize,
    /// Of all tiles that have none of their own.
    pub style: Style,
    /// Always at least one.
    pub pages: Vec<Page>,
}

impl Default for Layout {
    /// About the shape of an iPhone.
    fn default() -> Self {
        Layout { columns: 4, rows: 8, style: Style::default(), pages: vec![Page::default()] }
    }
}

/// Column and row.
pub type Spot = (usize, usize);
/// So many columns, so many rows.
pub type Cells = (usize, usize);

impl Layout {
    pub fn tiles(&self) -> impl Iterator<Item = &Tile> {
        self.pages.iter().flat_map(|p| p.shown())
    }

    /// The cards of all pages that show them.
    pub fn held(&self) -> impl Iterator<Item = &Held> {
        self.pages.iter().filter_map(|p| p.held()).flatten()
    }

    pub fn tiles_mut(&mut self) -> impl Iterator<Item = &mut Tile> {
        self.pages.iter_mut().filter(|p| !p.as_cards).flat_map(|p| &mut p.tiles)
    }

    pub fn is_empty(&self) -> bool {
        self.tiles().next().is_none() && self.held().next().is_none()
    }

    pub fn tile(&self, device: &str) -> Option<&Tile> {
        self.tiles().find(|t| t.device == device)
    }

    pub fn tile_mut(&mut self, device: &str) -> Option<&mut Tile> {
        self.tiles_mut().find(|t| t.device == device)
    }

    /// The page a device is on.
    pub fn page_of(&self, device: &str) -> Option<usize> {
        self.pages.iter().position(|p| p.shown().iter().any(|t| t.device == device))
    }

    /// The spot nearest to `at` where all of a tile is on the page.
    pub fn within(&self, (w, h): Cells, at: Spot) -> Spot {
        (at.0.min(self.columns.saturating_sub(w)), at.1.min(self.rows.saturating_sub(h)))
    }

    /// The widest tiles need four columns.
    fn narrow(&self, t: &mut Tile) {
        if t.cells(self.columns).0 > self.columns {
            t.size = if t.size == Size::Row { Size::Wide } else { Size::Large };
        }
    }

    fn free(&self, page: usize, size: Cells, at: Spot) -> bool {
        let (w, h) = size;
        at.0 + w <= self.columns && at.1 + h <= self.rows && !self.pages[page].tiles.iter().any(|t| self.overlap(t, size, at))
    }

    /// A free spot on a page: the one nearest to `near`, or the first.
    fn spot(&self, page: usize, size: Cells, near: Option<Spot>) -> Option<Spot> {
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
            if let Some(at) = self.spot(page, t.cells(self.columns), near).filter(|_| !self.pages[page].as_cards) {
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
        self.pages.iter_mut().filter(|p| !p.as_cards).find_map(|p| p.tiles.iter().position(|t| t.device == device).map(|i| p.tiles.remove(i)))
    }

    /// Puts a tile, new or moved, at a spot of a page. What is in its way makes room: it takes the place
    /// the tile left, if it fits there, else the nearest free one.
    pub fn put(&mut self, mut t: Tile, page: usize, at: Spot) {
        self.narrow(&mut t);
        let page = page.min(self.pages.len() - 1);
        let left = self.page_of(&t.device).filter(|p| *p == page).and_then(|_| self.tile(&t.device)).map(|t| (t.col, t.row));
        self.remove(&t.device);
        let size = t.cells(self.columns);
        (t.col, t.row) = self.within(size, at);
        let at = (t.col, t.row);
        let (away, stay): (Vec<Tile>, Vec<Tile>) = std::mem::take(&mut self.pages[page].tiles).into_iter().partition(|o| self.overlap(o, size, at));
        self.pages[page].tiles = stay;
        self.pages[page].tiles.push(t);
        for o in away {
            let from = (o.col, o.row);
            let near = left.filter(|l| self.free(page, o.cells(self.columns), *l)).unwrap_or(from);
            self.settle(o, page, Some(near));
        }
    }

    pub fn resize(&mut self, device: &str, size: Size) {
        if let (Some(page), Some(t)) = (self.page_of(device), self.tile(device).cloned()) {
            let at = (t.col, t.row);
            self.put(Tile { size, ..t }, page, at);
        }
    }

    /// A card has another size now. What was below it moves down as it is; what no longer fits goes to the next page.
    pub fn grow(&mut self, device: &str, size: Size) {
        let Some((page, mut t)) = self.page_of(device).zip(self.tile(device).cloned()) else { return };
        t.size = size;
        self.narrow(&mut t);
        (t.col, t.row) = self.within(t.cells(self.columns), (t.col, t.row));
        let mut rest = std::mem::take(&mut self.pages[page].tiles);
        rest.retain(|o| o.device != device);
        rest.sort_by_key(|o| (o.row, o.col));
        // (what is above it stays, even if it had to go up itself)
        self.pages[page].tiles.push(t);
        let mut away = vec![];
        for mut o in rest {
            let size = o.cells(self.columns);
            match (o.row..self.rows).find(|r| self.free(page, size, (o.col, *r))) {
                Some(r) => {
                    o.row = r;
                    self.pages[page].tiles.push(o);
                }
                None => away.push(o),
            }
        }
        if !away.is_empty() && page + 1 == self.pages.len() {
            self.pages.push(Page::default());
        }
        for o in away {
            self.settle(o, page + 1, None);
        }
    }

    /// Closes the gaps of a page: everything goes up and to the left, in the order it is in.
    pub fn close_gaps(&mut self, page: usize) {
        let mut all = std::mem::take(&mut self.pages[page].tiles);
        all.sort_by_key(|t| (t.row, t.col));
        for t in all {
            self.settle(t, page, None);
        }
    }

    /// The id of a new card.
    pub fn new_card(&self) -> String {
        // (also those that wait)
        let last = self.pages.iter().flat_map(|p| &p.tiles).filter_map(|t| t.device.strip_prefix(CARD)?.parse::<u32>().ok()).max();
        format!("{CARD}{}", last.unwrap_or(0) + 1)
    }

    /// Up to 0.19 a control of this PC was a device of its own.
    fn make_cards(&mut self) {
        for (p, i) in (0..self.pages.len()).flat_map(|p| (0..self.pages[p].tiles.len()).map(move |i| (p, i))).collect::<Vec<_>>() {
            let t = &self.pages[p].tiles[i];
            if let Some(card) = Card::of_device(&t.device).filter(|_| t.card.is_none()) {
                let device = self.new_card();
                let t = &mut self.pages[p].tiles[i];
                if !card.sizes().contains(&t.size) {
                    t.size = card.first_size();
                }
                (t.device, t.card) = (device, Some(card));
            }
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
        self.make_cards();
        let mut seen = std::collections::HashSet::new();
        let mut homeless = vec![];
        for i in 0..self.pages.len() {
            let mut held = std::collections::HashSet::new();
            self.pages[i].cards.retain(|c| held.insert(c.device.clone()));
            if self.pages[i].as_cards {
                continue;
            }
            for mut t in std::mem::take(&mut self.pages[i].tiles) {
                self.narrow(&mut t);
                if !seen.insert(t.device.clone()) {
                    continue;
                }
                if self.free(i, t.cells(self.columns), (t.col, t.row)) {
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

    /// Shows the cards of a page or its tiles. What it did not show stays as it was; a device that has its tile
    /// elsewhere by now keeps that one. `new`: the cards of a page that never had any.
    pub fn show_cards(&mut self, page: usize, cards: bool, new: Vec<Held>) {
        let Some(p) = self.pages.get(page).filter(|p| p.as_cards != cards) else { return };
        let there: Vec<String> = p.tiles.iter().filter(|t| cards || self.page_of(&t.device).is_none()).map(|t| t.device.clone()).collect();
        let p = &mut self.pages[page];
        p.as_cards = cards;
        p.tiles.retain(|t| there.contains(&t.device));
        if cards && p.cards.is_empty() {
            p.cards = new;
        }
        self.tidy();
    }

    /// Nothing is left of a device, wherever it is.
    pub fn forget(&mut self, device: &str) {
        for p in &mut self.pages {
            p.tiles.retain(|t| t.device != device);
            p.cards.retain(|c| c.device != device);
        }
    }

    /// Takes a page away with what is on it. There is always one left.
    pub fn remove_page(&mut self, page: usize) {
        if self.pages.len() > 1 && page < self.pages.len() {
            self.pages.remove(page);
        }
    }

    fn overlap(&self, t: &Tile, (w, h): Cells, at: Spot) -> bool {
        let (tw, th) = t.cells(self.columns);
        t.col < at.0 + w && at.0 < t.col + tw && t.row < at.1 + h && at.1 < t.row + th
    }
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

/// The pixel that `v` is at when everything is `s` times as large. Many places are exactly between two pixels at a
/// size like 75%, and would go to either of them with how they were added up: a little before the middle none are.
pub fn whole(v: f32, s: f32) -> i32 {
    (v * s + 0.5137).floor() as i32
}

/// How wide a thin line is, and the gap that shows one: always the same number of whole pixels, at least one.
pub fn thin(s: f32) -> f32 {
    s.max(1.0).floor() / s
}

/// The level `far` from where a slider begins. A click on a fan with a few speeds never turns it off.
pub fn level_there(far: f32, long: f32, end: f32, low: u8, steps: u32) -> u8 {
    let level = ((far - end) / (long - 2.0 * end).max(1.0) * 100.0).round().clamp(0.0, 100.0) as u8;
    let least = if steps > 0 { (100.0 / steps as f32).round() as u8 } else { low };
    level.max(least)
}

/// Where on its slider a cover is open, if that is not at the end: it closes both ways from there.
pub fn middle(d: &Device) -> Option<u8> {
    d.only_tilt().map(|t| t.open).filter(|at| *at < 100)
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
        "camera" | "weather" => true,
        "select" | "input_select" => !d.modes.is_empty(),
        "sensor" => counts(d),
        _ => false,
    };
    if large {
        out.push(Size::Large);
    }
    let full = columns >= Size::Row.cells().0;
    if full && (tall || matches!(d.kind.as_str(), "media_player" | "climate" | "select" | "input_select")) {
        out.push(Size::Row);
    }
    if full && matches!(d.kind.as_str(), "media_player" | "camera" | "weather") {
        out.push(Size::Banner);
    }
    out
}

/// Whether a sensor is a number at all, even while there is none. (Home Assistant remembers its last day.)
pub fn counts(d: &Device) -> bool {
    d.kind == "sensor" && (crate::core::home::value(d).is_some() || d.unit.is_some())
}

/// The size a device starts with.
pub fn first_size(d: &Device) -> Size {
    match d.kind.as_str() {
        "media_player" | "climate" => Size::Large,
        "camera" => Size::Banner,
        "macro" | "weather" | "select" | "input_select" => Size::Wide,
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
                let (w, h) = a.cells(l.columns);
                assert!(a.col + w <= l.columns && a.row + h <= l.rows, "{a:?} is outside");
                assert!(!p.tiles[i + 1..].iter().any(|b| l.overlap(b, a.cells(l.columns), (a.col, a.row))), "{a:?} is covered");
            }
        }
    }

    #[test]
    fn each_new_tile_finds_a_place() {
        let settled = |tiles: Vec<Tile>| {
            let mut l = Layout::default();
            for t in tiles {
                l.settle(t, 0, None);
            }
            l
        };
        let l = settled([Wide, Tall, Tall, Wide, Large, Large, Small].iter().enumerate().map(|(i, s)| tile(&i.to_string(), *s, 0, 0)).collect());
        let all: Vec<_> = (0..7).map(|i| at(&l, &i.to_string())).collect();
        assert_eq!(all, [(0, 0, 0), (0, 2, 0), (0, 3, 0), (0, 0, 1), (0, 0, 2), (0, 2, 2), (0, 0, 4)]);
        whole(&l);
        // more than one page
        let l = settled((0..9).map(|i| tile(&i.to_string(), Large, 0, 0)).collect());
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
    fn a_card_that_grows_moves_the_page_down() {
        let mut l = Layout::default();
        l.set_grid(4, 5);
        l.settle(tile("above", Row, 0, 0), 0, None);
        l.put(tile("x", Row, 0, 0), 0, (0, 1));
        l.put(tile("a", Large, 0, 0), 0, (0, 2));
        l.put(tile("b", Small, 0, 0), 0, (3, 4));
        l.grow("x", Banner);
        assert_eq!((at(&l, "above"), at(&l, "x"), at(&l, "a"), at(&l, "b")), ((0, 0, 0), (0, 0, 1), (0, 0, 3), (0, 3, 4)));
        l.grow("x", High);
        assert_eq!((at(&l, "x"), at(&l, "a"), at(&l, "b")), ((0, 0, 1), (1, 0, 0), (0, 3, 4)));
        whole(&l);
        l.grow("x", Row);
        l.close_gaps(0);
        assert_eq!((at(&l, "x"), at(&l, "b")), ((0, 0, 1), (0, 0, 2)));
    }

    #[test]
    fn controls_of_this_pc_become_cards() {
        let mut l = Layout::default();
        l.pages[0].tiles = vec![tile("pc:volume", Tall, 0, 0), tile("pc:lock", Small, 1, 0), tile("pc:nvidia:gamma:a", Large, 2, 0), tile("pc:media", Large, 0, 2)];
        l.tidy();
        let all: Vec<_> = l.tiles().map(|t| (t.device.as_str(), t.size, t.card.as_ref().and_then(|c| c.single()))).collect();
        assert_eq!(all, [("card:1", Tall, Some("volume")), ("card:2", Small, Some("lock")), ("card:3", Wide, Some("gamma")), ("pc:media", Large, None)]);
        whole(&l);
        let same = l.clone();
        l.tidy();
        assert_eq!((l == same, l.new_card().as_str()), (true, "card:4"));
        // (it is as wide as the popup)
        l.set_grid(3, 5);
        l.settle(Tile { card: Card::new("Sound", None, None), ..tile("card:9", Banner, 0, 0) }, 0, None);
        assert_eq!(l.tile("card:9").unwrap().cells(3), (3, 2));
        whole(&l);
    }

    #[test]
    fn something_of_a_tile_is_always_seen() {
        let mut t = tile("a", Small, 0, 0);
        for ((icon, name), now) in [((false, true), (false, true)), ((false, false), (true, false)), ((false, false), (false, true)), ((true, true), (true, true))] {
            t.show(icon, name);
            assert_eq!((t.show_icon, t.show_name), now);
        }
    }

    #[test]
    fn sizes_follow_the_kind() {
        let d = |kind: &str| Device { kind: kind.into(), ..Default::default() };
        assert_eq!(sizes(&d("scene"), 4), [Small, Wide]);
        assert_eq!(sizes(&d("light"), 4), [Small, Wide]);
        let dim = Device { can_dim: true, on: Some(true), brightness: Some(40), ..d("light") };
        assert_eq!((sizes(&dim, 4), level(&dim)), (vec![Small, Wide, Tall, Large, Row], Some((40, 1))));
        // with a graph, with the forecast, with a list
        let number = Device { unit: Some("°F".into()), ..d("sensor") };
        assert_eq!((sizes(&number, 4), sizes(&d("sensor"), 4)), (vec![Small, Wide, Large], vec![Small, Wide]));
        assert_eq!((sizes(&d("weather"), 4), sizes(&d("weather"), 3)), (vec![Small, Wide, Large, Banner], vec![Small, Wide, Large]));
        let list = Device { modes: vec![Default::default()], ..d("select") };
        assert_eq!(sizes(&list, 4), [Small, Wide, Large, Row]);
        for k in ["scene", "light", "climate", "media_player", "lock", "sensor"] {
            assert!(sizes(&d(k), 3).contains(&first_size(&d(k))));
        }
    }

    #[test]
    fn a_tile_has_the_style_of_the_popup_or_its_own() {
        // (as written before there were styles)
        let l: Layout = serde_json::from_str(r#"{"columns":4,"rows":8,"pages":[{"name":"","tiles":[{"device":"a","size":"small"}]}]}"#).unwrap();
        assert_eq!((l.style, l.tile("a").unwrap().style), (Style::Classic, None));
        assert!(!serde_json::to_string(l.tile("a").unwrap()).unwrap().contains("style"));
        let t = Tile { style: Some(Style::Split), ..tile("a", Small, 0, 0) };
        assert_eq!(serde_json::from_str::<Tile>(&serde_json::to_string(&t).unwrap()).unwrap(), t);
        assert_eq!(serde_json::from_str::<Style>(r#""marble""#).unwrap(), Style::Classic);
        // each once, the usual one first
        assert_eq!(STYLES[0].0, Style::default());
        assert!((1..STYLES.len()).all(|i| !STYLES[..i].iter().any(|s| s.0 == STYLES[i].0)));
    }

    #[test]
    fn a_click_sets_the_level_that_is_there() {
        assert_eq!(level_there(50.0, 100.0, 0.0, 1, 0), 50);
        assert_eq!(level_there(0.5, 162.0, 0.0, 1, 0), 1);
        assert_eq!(level_there(0.5, 162.0, 0.0, 0, 0), 0);
        assert_eq!(level_there(161.5, 162.0, 0.0, 0, 0), 100);
        // a knob does not go all the way
        assert_eq!(level_there(5.0, 100.0, 9.0, 0, 0), 0);
        assert_eq!(level_there(50.0, 100.0, 9.0, 0, 0), 50);
        assert_eq!(level_there(95.0, 100.0, 9.0, 0, 0), 100);
        // and a fan stays on
        assert_eq!(level_there(2.0, 100.0, 0.0, 0, 3), 33);
        assert_eq!(level_there(60.0, 100.0, 0.0, 0, 3), 60);
    }

    #[test]
    fn a_page_shows_tiles_or_cards() {
        let t = |id: &str| Tile { device: id.into(), size: Size::Small, ..Default::default() };
        let c = |id: &str| Held { device: id.into(), ..Default::default() };
        let mut l = Layout::default();
        l.settle(t("a"), 0, None);
        l.settle(t("b"), 0, None);
        l.show_cards(0, true, vec![c("a"), c("a")]);
        assert_eq!((l.tiles().count(), l.held().count(), l.page_of("a"), l.is_empty()), (0, 1, None, false));
        // nothing goes under the cards, and a tile that is elsewhere now stays there
        assert_eq!(l.settle(t("a"), 0, None), 1);
        l.tidy();
        assert_eq!(l.pages[0].tiles.len(), 2);
        let text = serde_json::to_string(&l).unwrap();
        assert_eq!(serde_json::from_str::<Layout>(&text).unwrap(), l);
        l.show_cards(0, false, vec![]);
        assert_eq!((l.page_of("a"), l.page_of("b"), l.held().count()), (Some(1), Some(0), 0));
        // and the cards are there again as they were
        l.show_cards(0, true, vec![c("x")]);
        assert_eq!(l.held().map(|c| c.device.as_str()).collect::<Vec<_>>(), ["a"]);
        l.forget("a");
        assert_eq!((l.held().count(), l.page_of("a")), (0, None));
        assert!(!serde_json::to_string(&Layout::default()).unwrap().contains("ards"));
    }

    #[test]
    fn the_grid_grows_as_far_as_it_fits() {
        assert_eq!(grid_step(8, true, &ROWS, 9), 9);
        assert_eq!(grid_step(9, true, &ROWS, 9), 9);
        assert_eq!(grid_step(8, true, &ROWS, 6), 8);
        assert_eq!(grid_step(8, false, &ROWS, 6), 7);
        assert_eq!(grid_step(3, false, &ROWS, 6), 3);
    }

    #[test]
    fn thin_lines_are_as_wide_everywhere() {
        for screen in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5] {
            for percent in (60..=130).step_by(5) {
                let s = screen * (percent as f32 / 100.0);
                let line = s.max(1.0).floor() as i32;
                // (the places as tiles have them: after other lines, in halves and quarters)
                for part in [1.0, 0.5, 0.25] {
                    for lines in 0..4 {
                        for i in 0..1200 {
                            let at = 14.0 + i as f32 * part + lines as f32 * super::thin(s);
                            assert_eq!(super::whole(at + super::thin(s), s) - super::whole(at, s), line, "{at} at {s}");
                        }
                    }
                }
            }
        }
    }
}
