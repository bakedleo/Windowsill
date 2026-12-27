//! A page of cards on the popup: how it looks, and what playing a card does. The rules are in core::hand.

use crate::app::cards;
use crate::app::cards::Face as Key;
use crate::app::gdi::stamp;
use crate::app::look::hues;
use crate::app::paint::G;
use crate::app::panel::{self, Act};
use crate::app::sheet::{Draw, El, Maker, Sheet, Zone};
use crate::app::state::App;
use crate::app::theme::Palette;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::Win32::Graphics::Gdi::HDC;
use windowsill::core::appearance::mix;
use windowsill::core::button::{Button, MOST_STEPS};
use windowsill::core::glyph;
use windowsill::core::hand::{self, Colors, Held, Lies, Spot, Table, CARD, ICON};
use windowsill::core::home::short_name;
use windowsill::core::pc::is_own;
use windowsill::core::protocol::{Action, Device};
use windowsill::core::tiles;

/// How long a card takes to its place.
pub const FLY_MS: u64 = 300;
/// How long it takes until a card is lifted, and lies again.
const LIFT_MS: u64 = 130;
/// Pictures of cards that are kept.
const KEPT: usize = 120;

#[derive(Debug, Clone, PartialEq)]
pub struct CardView {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// None: it was not heard of yet, or is no longer shared.
    pub device: Option<Device>,
    pub across: Option<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hand {
    pub cards: Vec<CardView>,
    /// The table is not as a card laid it out: it can be saved as one.
    pub save: bool,
    pub colors: Colors,
    /// The card that the mouse holds: the others close its gap.
    pub held: Option<String>,
}

/// All that is seen of a card.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Face {
    name: String,
    icon: String,
    word: String,
    /// Its frame, and what its icon stands on.
    color: u32,
    disc: u32,
    /// The card, and what is written on it.
    paper: (u32, u32),
    scene: bool,
}

/// A card that is held with the mouse.
pub struct Carry {
    pub id: String,
    /// Where the mouse took it, and where its middle was then and is now, in pixels.
    pub from: (i32, i32),
    pub was: (f32, f32),
    pub at: Spot,
    /// Until it moved it is only a click. When it did first.
    pub moved: Option<u64>,
    pub face: Face,
}

impl Hand {
    /// How many speeds the devices have that have only a few.
    fn speeds(&self) -> impl Iterator<Item = (&str, u32)> {
        self.cards.iter().filter_map(|c| Some((c.id.as_str(), hand::few(c.device.as_ref()?).filter(|n| *n > 1)?)))
    }

    pub fn table(&self, w: f32, h: f32) -> Table {
        Table { w, h, marked: self.speeds().next().is_some() }
    }
}

impl CardView {
    pub fn is_scene(&self) -> bool {
        self.device.as_ref().is_some_and(|d| hand::is_scene(&self.id, d))
    }

    fn lies(&self) -> Lies {
        self.device.as_ref().filter(|_| !self.is_scene()).map_or(Lies::Hand, hand::lies)
    }

    /// How it looks where it lies, or would lie.
    pub fn face(&self, p: &Palette, colors: &Colors, lies: Lies) -> Face {
        let color = colors.icons.unwrap_or_else(|| {
            self.device.as_ref().map_or(0x9fadb3, |d| {
                let (light, deep) = hues(p, &self.id, d);
                mix(light, deep, 0.35)
            })
        });
        let scene = self.is_scene();
        let word = self.device.as_ref().filter(|_| !scene).map(|d| hand::word(d, lies)).unwrap_or_default();
        let lit = scene || lies != Lies::Hand;
        let paper = colors.paper(lit);
        let disc = if lit { color } else { mix(paper.0, 0x4a5a62, 0.42) };
        Face { name: self.name.clone(), icon: self.icon.clone(), word, color, disc, paper, scene }
    }

    /// How it looks before it is on a page.
    pub fn new_face(&self, p: &Palette, colors: &Colors) -> Face {
        self.face(p, colors, self.lies())
    }

    /// What a click on it does.
    fn tap(&self) -> Option<Act> {
        let d = self.device.as_ref().filter(|d| d.available)?;
        let action = match self.is_scene() && d.kind == cards::MACRO && d.on == Some(true) {
            true => Action::Press("stop"),
            false => hand::turned(&self.id, d, self.lies() == Lies::Hand)?,
        };
        Some(Act::Do { device: self.id.clone(), action })
    }
}

impl Maker {
    /// The table and its cards, over all of the body.
    pub fn hand(&mut self, p: &Palette, h: &Hand, table: Table, usable: impl Fn(&str) -> bool) {
        let (middle, edge) = h.colors.felt(p.dark);
        let full = h.colors.on_felt(p.dark);
        let ink = mix(middle, full, 0.8);
        self.put(0.0, 0.0, table.w, table.h, Draw::Felt { middle, edge }, None);
        if h.cards.is_empty() {
            self.centered(20.0, table.h / 2.0 - 24.0, table.w - 40.0, 22.0, "No cards yet", 15.0, 600, full);
            self.centered(20.0, table.h / 2.0, table.w - 40.0, 20.0, "Add your devices to this page in Settings.", 13.0, 400, ink);
            return;
        }
        for (high, name) in [(100, "100%"), (50, "50%"), (0, "On")] {
            // (the middle of a card is on the line)
            let y = table.y(high);
            let wide = table.w - if table.marked { 68.0 } else { 52.0 };
            self.put(44.0, y - self.hair() / 2.0, wide, self.hair(), Draw::Dashes { color: mix(middle, full, 0.3), down: false }, None);
            self.text(8.0, y - 8.0, 34.0, 16.0, name, 11.0, 600, ink);
        }
        if table.marked {
            let middle_speed = h.speeds().any(|(_, n)| n % 2 == 1);
            for (high, name) in [(100, "H"), (50, "M"), (0, "L")].into_iter().filter(|m| m.0 != 50 || middle_speed) {
                self.centered(table.w - 22.0, table.y(high) - 8.0, 16.0, 16.0, name, 11.0, 600, ink);
            }
            // (one with more speeds shows them while it is moved)
            let held = h.speeds().find(|(id, n)| *n > 3 && h.held.as_deref() == Some(*id));
            for high in held.into_iter().flat_map(|(_, n)| hand::places(n)) {
                self.put(table.w - 32.0, table.y(high) - 1.0, 8.0, 2.0, Draw::Box { color: ink, border: None, radius: 1.0, hot: None }, None);
            }
        }
        // where the hand is
        let tray = table.hand();
        if let Some(color) = h.colors.hand {
            self.put(0.0, tray, table.w, table.h - tray, Draw::Box { color, border: None, radius: 0.0, hot: None }, None);
        }
        if h.cards.iter().all(|c| c.lies() != Lies::Hand) {
            self.centered(20.0, table.h - 74.0, table.w - 40.0, 20.0, "What is off waits here.", 13.0, 400, h.colors.hand.map_or(ink, |c| hand::ink(&[c])));
        }
        let places = table.lay(&h.cards.iter().map(|c| (c.lies(), c.across)).collect::<Vec<_>>(), h.held.as_ref().and_then(|id| h.cards.iter().position(|c| c.id == *id)));
        // (what lies lower is nearer; the hand is in front of it all)
        let mut order: Vec<usize> = (0..places.len()).collect();
        order.sort_by_key(|i| if h.cards[*i].lies() == Lies::Hand { i32::MAX } else { places[*i].y as i32 });
        for i in order {
            let (c, at) = (&h.cards[i], places[i]);
            let act = c.tap().filter(|_| usable(&c.id));
            let slide = c.device.as_ref().filter(|_| act.is_some() && !c.is_scene()).and_then(tiles::level);
            let slide = slide.map(|(level, _)| Act::Slide { device: c.id.clone(), level, done: true });
            let mut face = c.face(p, &h.colors, c.lies());
            if act.is_none() {
                face = Face { word: "Offline".into(), scene: false, ..c.face(p, &h.colors, Lies::Hand) };
            }
            self.put(at.x - CARD.0 / 2.0, at.y - CARD.1 / 2.0, CARD.0, CARD.1, Draw::Card { id: c.id.clone(), face, turn: at.turn, slide }, act);
        }
        if h.save {
            // (above the hand; if there is no room, in a corner)
            let y = if table.h - tray > 160.0 { tray + 8.0 } else { 6.0 };
            let p = &h.colors.icons.map_or(*p, |c| Palette { accent: c, on_accent: hand::ink(&[c]), ..*p });
            self.button(p, table.w - 122.0 - 10.0, y, 122.0, 32.0, "Save as Card", Key::Chosen, 16.0, Act::Keep);
        }
    }

    /// One card with its corner at 0, 0.
    fn playing_card(&mut self, f: &Face) {
        let ((back, ink), (w, h)) = (f.paper, CARD);
        self.put(0.0, 0.0, w, h, Draw::Box { color: back, border: Some(mix(back, ink, 0.14)), radius: 8.0, hot: None }, None);
        self.put(5.0, 5.0, w - 10.0, h - 10.0, Draw::Outline { color: mix(back, f.color, 0.9), radius: 5.0, width: 1.8 }, None);
        if f.scene {
            self.icon(9.0, 9.0, 14.0, 14.0, ICON, 13.0, ink);
        } else {
            self.text(9.5, 7.5, w - 16.0, 16.0, &f.word, 11.0, 700, ink);
        }
        self.disc((w - 40.0) / 2.0, 24.0, 40.0, f.disc, &f.icon, 25.0, hand::ink(&[f.disc]), None);
        let lines = self.lines(&f.name, 10.5, 700, w - 14.0);
        let y = 77.5 - 6.0 * lines.len() as f32;
        for (i, l) in lines.iter().enumerate() {
            self.centered(6.0, y + 11.5 * i as f32, w - 12.0, 14.0, l, 10.5, 700, ink);
        }
    }
}

type Shot = Rc<(i32, i32, Vec<u32>)>;

thread_local! {
    static SHOTS: RefCell<HashMap<(Face, u32), Shot>> = RefCell::new(HashMap::new());
}

/// A card as it looks at this scale: premultiplied pixels.
pub fn shot(pal: &Palette, f: &Face, s: f32) -> Shot {
    let key = (f.clone(), s.to_bits());
    if let Some(p) = SHOTS.with(|x| x.borrow().get(&key).cloned()) {
        return p;
    }
    let mut m = Maker::new(s, Zone::Head, CARD.0);
    m.playing_card(f);
    let (w, h) = (m.px(CARD.0), m.px(CARD.1));
    let p: Shot = Rc::new((w, h, panel::see_through(pal, s, m.els, w, h)));
    SHOTS.with(|x| {
        let mut x = x.borrow_mut();
        if x.len() >= KEPT {
            x.clear();
        }
        x.insert(key, p.clone());
    });
    p
}

thread_local! {
    /// The table as it was drawn last: its size, its colors and its pixels.
    static FELT: RefCell<((i32, i32), (u32, u32), Vec<u32>)> = RefCell::default();
}

/// Felt with light on its middle. Between two of the colors a screen has, the pixels take turns: no rings are seen.
pub fn felt(dc: HDC, (x, y, w, h): (i32, i32, i32, i32), middle: u32, edge: u32) {
    FELT.with(|f| {
        let mut f = f.borrow_mut();
        if (f.0, f.1) != ((w, h), (middle, edge)) {
            let (cx, cy, r) = (w as f32 / 2.0, h as f32 * 0.38, h as f32 * 0.64);
            let step = |s: u32| ((edge >> s & 0xff) as f32 - (middle >> s & 0xff) as f32, (middle >> s & 0xff) as f32);
            let all = [step(16), step(8), step(0)];
            let px = (0..w * h).map(|i| {
                let (x, y) = (i % w, i / w);
                let k = (((x as f32 - cx).hypot(y as f32 - cy) / r - 0.06) / 0.94).clamp(0.0, 1.0);
                let grain = ((x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77)).wrapping_mul(0xc2b2_ae3d) >> 24;
                all.iter().fold(0xff, |c, (d, from)| c << 8 | (from + d * k + grain as f32 / 256.0).min(255.0) as u32)
            });
            *f = ((w, h), (middle, edge), px.collect());
        }
        stamp(dc, &f.2, (w, h), (x, y), true);
    });
}

type Pose = (Face, u32, u32, u32, bool);

thread_local! {
    /// Cards as they lie, with their shadows: how far they reach from their middle, and their pixels.
    static LYING: RefCell<HashMap<Pose, Rc<(i32, Vec<u32>)>>> = RefCell::new(HashMap::new());
}

/// Draws a card with its middle at a place, in pixels. `still`: it will be drawn like this again, only elsewhere.
pub fn paint(dc: HDC, g: &G, pal: &Palette, s: f32, f: &Face, at: Spot, hot: bool, still: bool) {
    if !still {
        return draw(g, pal, s, f, at, hot);
    }
    let key = (f.clone(), s.to_bits(), at.turn.to_bits(), at.up.to_bits(), hot);
    let there = LYING.with(|x| x.borrow().get(&key).cloned());
    let p = there.unwrap_or_else(|| {
        let reach = ((CARD.0.hypot(CARD.1) / 2.0 + 28.0) * s).ceil() as i32;
        let mut px = vec![0u8; (16 * reach * reach) as usize];
        draw(&G::on(&mut px, 2 * reach, 2 * reach, 1.0), pal, s, f, Spot { x: reach as f32, y: reach as f32, ..at }, hot);
        let p = Rc::new((reach, px.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()));
        LYING.with(|x| {
            let mut x = x.borrow_mut();
            if x.len() >= KEPT {
                x.clear();
            }
            x.insert(key, p.clone());
        });
        p
    });
    stamp(dc, &p.1, (2 * p.0, 2 * p.0), (at.x.round() as i32 - p.0, at.y.round() as i32 - p.0), false);
}

fn draw(g: &G, pal: &Palette, s: f32, f: &Face, at: Spot, hot: bool) {
    // (from a larger picture: turned, its words would be blurred, and straight they would have another size)
    let shot = shot(pal, f, 2.0 * s);
    let large = s * (1.0 + 0.08 * at.up);
    let (w, h) = ((CARD.0 * large).round(), (CARD.1 * large).round());
    g.turned((at.x, at.y), at.turn, |g| {
        let (x, y, iw, ih) = ((-w / 2.0) as i32, (-h / 2.0) as i32, w as i32, h as i32);
        let (down, blur, dark) = (2.0 + 8.0 * at.up, 6.0 + 11.0 * at.up, 0.7);
        g.round_soft(x, y + (down * s) as i32, iw, ih, 8.0 * s, 0x000000, blur * s, dark);
        // (with nothing around it: the edge of a turned picture itself would have steps)
        let (sw, sh) = (shot.0 as usize, shot.1 as usize);
        let mut px = vec![0u32; (sw + 4) * (sh + 4)];
        for (from, to) in shot.2.chunks_exact(sw).zip(px.chunks_exact_mut(sw + 4).skip(2)) {
            to[2..sw + 2].copy_from_slice(from);
        }
        let (ex, ey) = (2.0 * w / sw as f32, 2.0 * h / sh as f32);
        g.image_in(&px, (shot.0 + 4, shot.1 + 4), (-w / 2.0 - ex, -h / 2.0 - ey, w + 2.0 * ex, h + 2.0 * ey));
        if hot {
            g.round_rect(x, y, iw, ih, 8.0 * s, f.paper.1, 14);
        }
    });
}

/// Where a card that flies from `from` to `to` is, `k` of the way.
pub fn between(from: Spot, to: Spot, k: f32) -> Spot {
    let k = 1.0 - (1.0 - k.clamp(0.0, 1.0)).powi(3);
    let mix = |a: f32, b: f32| a + (b - a) * k;
    Spot { x: mix(from.x, to.x), y: mix(from.y, to.y), turn: mix(from.turn, to.turn), up: mix(from.up, to.up) }
}

impl Sheet {
    /// Where the middle of a card belongs, in pixels of its zone.
    fn home_of(e: &El) -> Option<(&str, Spot)> {
        let Draw::Card { id, turn, .. } = &e.draw else { return None };
        let mid = |a: i32, b: i32| (a + b) as f32 / 2.0;
        Some((id, Spot { x: mid(e.r.left, e.r.right), y: mid(e.r.top, e.r.bottom), turn: *turn, up: 0.0 }))
    }

    /// Where a card is now: held, on its way, or in its place.
    pub fn card_at(&self, e: &El) -> Option<Spot> {
        let (id, home) = Self::home_of(e)?;
        if let Some((c, since)) = self.carry.as_ref().filter(|c| c.id == id).and_then(|c| Some((c, c.moved?))) {
            // (it is lifted, and held straight)
            let k = crate::app::sys::mono_ms().saturating_sub(since) as f32 / LIFT_MS as f32;
            let up = between(Spot { turn: c.at.turn, ..c.at }, Spot { turn: 0.0, up: 1.0, ..c.at }, k);
            return Some(up);
        }
        Some(match self.flights.get(id) {
            Some((from, _, since)) => between(*from, home, crate::app::sys::mono_ms().saturating_sub(*since) as f32 / FLY_MS as f32),
            None => home,
        })
    }

    /// Whether it will look the same in the next picture, wherever it is.
    pub fn rests(&self, id: &str, at: Spot) -> bool {
        match self.carry.as_ref().filter(|c| c.id == id && c.moved.is_some()) {
            Some(_) => at.up == 1.0,
            None => !self.flights.contains_key(id),
        }
    }

    /// Where all of them are now, for `fly`.
    pub fn lying(&self) -> HashMap<String, Spot> {
        self.plan.els.iter().filter_map(|e| Some((Self::home_of(e)?.0.to_string(), self.card_at(e)?))).collect()
    }

    /// The cards go to their new places from where they were. True: some are on their way.
    pub fn fly(&mut self, was: HashMap<String, Spot>) -> bool {
        let now = crate::app::sys::mono_ms();
        let mut on = HashMap::new();
        for (id, home) in self.plan.els.iter().filter_map(Self::home_of) {
            match (self.flights.get(id), was.get(id)) {
                (Some(f), _) if f.1 == home => _ = on.insert(id.to_string(), *f),
                (_, Some(from)) if *from != home => _ = on.insert(id.to_string(), (*from, home, now)),
                _ => {}
            }
        }
        self.flights = on;
        self.flying()
    }

    /// Whether a card is on its way, or is just being lifted.
    pub fn flying(&mut self) -> bool {
        let lifted = self.carry.as_ref().and_then(|c| c.moved).is_some_and(|since| crate::app::sys::mono_ms() < since + LIFT_MS);
        self.flights.retain(|_, f| crate::app::sys::mono_ms() < f.2 + FLY_MS);
        lifted || !self.flights.is_empty()
    }
}

impl App {
    /// The cards of a page, if it has cards.
    pub(super) fn hand_view(&self, page: usize) -> Option<Hand> {
        let page_of = self.settings.popup.pages.get(page)?;
        let held = page_of.held()?;
        let cards = held.iter().map(|h| self.card_view(h)).collect();
        Some(Hand { cards, save: self.table == Some(page) && !self.table_steps(page).is_empty(), colors: page_of.colors, held: None })
    }

    pub(super) fn card_view(&self, h: &Held) -> CardView {
        let id = &h.device;
        let device = self.device(id);
        let (name, icon) = match &device {
            Some(d) => (self.name_of(id, d), self.icon_of(id, d)),
            None => (h.name.clone(), glyph::known(Some(&h.icon), "help").to_string()),
        };
        CardView { id: id.clone(), name: short_name(&name, self.room_of(id).unwrap_or("")).into(), icon, device, across: h.across }
    }

    /// A device as a new card. None: it cannot be one.
    pub(super) fn new_card(&self, id: &str) -> Option<Held> {
        let d = self.device(id).filter(|d| hand::plays(id, d))?;
        let icon = cards::device_icon(&d).to_string();
        Some(Held { device: id.into(), across: None, name: d.name, icon })
    }

    /// The popup shows cards now.
    pub(super) fn at_table(&self) -> bool {
        self.settings.popup.pages.get(self.page).is_some_and(|p| p.as_cards) && self.screen == crate::app::state::Screen::Grid
    }

    /// What would lay the table out as it is now. Nothing if nothing lies on it.
    fn table_steps(&self, page: usize) -> Vec<windowsill::core::button::Step> {
        let held = self.settings.popup.pages.get(page).and_then(|p| p.held()).unwrap_or_default();
        let all: Vec<(&str, Device)> = held.iter().filter_map(|h| Some((h.device.as_str(), self.device(&h.device)?))).filter(|(id, d)| !hand::is_scene(id, d)).collect();
        if all.iter().all(|(_, d)| hand::lies(d) == Lies::Hand) {
            return vec![];
        }
        all.iter().flat_map(|(id, d)| hand::steps(id, d)).take(MOST_STEPS).collect()
    }

    /// A new card that lays the table out as it is now.
    pub(super) fn keep_table(&mut self) {
        let page = self.page;
        let steps = self.table_steps(page);
        if steps.is_empty() {
            return;
        }
        let name = hand::next_name(self.settings.buttons.iter().map(|b| b.name.as_str()));
        let id = self.settings.new_button();
        if let Some(b) = self.settings.buttons.last_mut() {
            *b = Button { id: id.clone(), name: name.clone(), icon: ICON.into(), stop: false, steps };
        }
        if let Some(p) = self.settings.popup.pages.get_mut(page) {
            p.cards.push(Held { device: id, across: None, name, icon: ICON.into() });
        }
        self.table = None;
        self.save();
    }

    /// A card is held over the table (`high`: how high, in percent) or over the hand, or was put down there.
    pub(super) fn lay_card(&mut self, id: String, across: u8, high: Option<u8>, done: bool) {
        let Some(d) = self.device(&id).filter(|d| d.available && (is_own(&id) || cards::MACRO == d.kind || self.is_online())) else { return };
        let level = high.and_then(|h| hand::slider(&d, h));
        if !done {
            // (nothing that asks first moves while it is only looked for a place)
            if let Some(level) = level.filter(|_| windowsill::core::risk::risk(&d).is_none() && d.muted != Some(true)) {
                self.slide(id, level, false);
            }
            return;
        }
        if hand::is_scene(&id, &d) {
            if high.is_some() {
                self.on_panel(Act::Do { device: id, action: Action::Press("run") });
            }
            return;
        }
        if let Some(c) = self.settings.popup.pages.get_mut(self.page).and_then(|p| p.cards.iter_mut().find(|c| c.device == id)) {
            if high.is_some() && c.across != Some(across) {
                c.across = Some(across);
                self.save();
            }
        }
        self.table = Some(self.page);
        let lies = hand::lies(&d) != Lies::Hand;
        match (high, level) {
            (Some(_), Some(level)) => {
                if self.asks_to_open(&id, level) {
                    return;
                }
                if d.muted == Some(true) {
                    self.act(&id, Action::Mute(false));
                }
                self.slide(id, level, true);
            }
            (high, _) if high.is_some() != lies => {
                self.end_slide(&id);
                if let Some(action) = hand::turned(&id, &d, high.is_some()) {
                    self.on_panel(Act::Do { device: id, action });
                }
            }
            _ => {}
        }
    }
}
