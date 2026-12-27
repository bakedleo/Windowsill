//! A page of cards on the popup: how it looks, and what playing a card does. The rules are in core::hand.

use crate::app::cards;
use crate::app::cards::Face as Key;
use crate::app::look::{hues, tone};
use crate::app::paint::G;
use crate::app::panel::{self, Act};
use crate::app::sheet::{Draw, El, Maker, Sheet, Zone};
use crate::app::state::App;
use crate::app::theme::Palette;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windowsill::core::appearance::{clear, mix};
use windowsill::core::button::{Button, MOST_STEPS};
use windowsill::core::glyph;
use windowsill::core::hand::{self, Held, Lies, Spot, Table, CARD, ICON};
use windowsill::core::home::short_name;
use windowsill::core::pc::is_own;
use windowsill::core::protocol::{Action, Device};
use windowsill::core::tiles;

/// How long a card takes to its place.
pub const FLY_MS: u64 = 260;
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    On,
    Off,
    Scene,
}

/// All that is seen of a card.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Face {
    name: String,
    icon: String,
    word: String,
    color: u32,
    kind: Kind,
}

/// A card that is held with the mouse.
pub struct Carry {
    pub id: String,
    /// Where the mouse took it, and where its middle was then and is now, in pixels.
    pub from: (i32, i32),
    pub was: (f32, f32),
    pub at: Spot,
    /// Until it moved it is only a click.
    pub moved: bool,
    pub face: Face,
}

impl CardView {
    pub fn is_scene(&self) -> bool {
        self.device.as_ref().is_some_and(|d| hand::is_scene(&self.id, d))
    }

    fn lies(&self) -> Lies {
        self.device.as_ref().filter(|_| !self.is_scene()).map_or(Lies::Hand, hand::lies)
    }

    /// How it looks where it lies, or would lie.
    pub fn face(&self, p: &Palette, lies: Lies) -> Face {
        let color = self.device.as_ref().map_or(p.text_faint, |d| tone(hues(p, &self.id, d).0));
        let kind = match lies {
            _ if self.is_scene() => Kind::Scene,
            Lies::Hand => Kind::Off,
            _ => Kind::On,
        };
        let word = self.device.as_ref().filter(|_| kind != Kind::Scene).map(|d| hand::word(d, lies)).unwrap_or_default();
        Face { name: self.name.clone(), icon: self.icon.clone(), word, color, kind }
    }

    /// How it looks before it is on a page.
    pub fn new_face(&self, p: &Palette) -> Face {
        self.face(p, self.lies())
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

/// The green of the table, in the colors of the popup.
fn felt(p: &Palette) -> u32 {
    mix(p.bg, if p.dark { 0x14503c } else { 0x8fc4ab }, 0.38)
}

impl Maker {
    /// The table and its cards, over all of the body.
    pub fn hand(&mut self, p: &Palette, h: &Hand, table: Table, usable: impl Fn(&str) -> bool) {
        let ink = if p.dark { mix(felt(p), 0xffffff, 0.6) } else { mix(felt(p), 0x000000, 0.66) };
        self.put(0.0, 0.0, table.w, table.h, Draw::Box { color: felt(p), border: None, radius: 0.0, hot: None }, None);
        if h.cards.is_empty() {
            self.centered(20.0, table.h / 2.0 - 24.0, table.w - 40.0, 22.0, "No cards yet", 15.0, 600, p.text);
            self.centered(20.0, table.h / 2.0, table.w - 40.0, 20.0, "Add your devices to this page in Settings.", 13.0, 400, ink);
            return;
        }
        for (high, name) in [(100, "100%"), (50, "50%"), (0, "On")] {
            let y = table.line(high);
            self.put(0.0, y, table.w, self.hair(), Draw::Dashes { color: clear(ink, 0.45), down: false }, None);
            self.text(8.0, y + 1.0, 34.0, 16.0, name, 11.0, 400, ink);
        }
        // where the hand is
        let tray = table.hand();
        self.put(0.0, tray, table.w, table.h - tray, Draw::Box { color: mix(felt(p), 0x000000, if p.dark { 0.22 } else { 0.07 }), border: None, radius: 0.0, hot: None }, None);
        self.text(8.0, tray + 4.0, 60.0, 16.0, "Off", 11.0, 400, ink);
        if h.cards.iter().all(|c| c.lies() != Lies::Hand) {
            self.centered(20.0, table.h - 74.0, table.w - 40.0, 20.0, "What is off waits here.", 13.0, 400, ink);
        }
        let places = table.lay(&h.cards.iter().map(|c| (c.lies(), c.across)).collect::<Vec<_>>());
        // (what lies lower is nearer; the hand is in front of it all)
        let mut order: Vec<usize> = (0..places.len()).collect();
        order.sort_by_key(|i| if h.cards[*i].lies() == Lies::Hand { i32::MAX } else { places[*i].y as i32 });
        for i in order {
            let (c, at) = (&h.cards[i], places[i]);
            let act = c.tap().filter(|_| usable(&c.id));
            let slide = c.device.as_ref().filter(|_| act.is_some() && !c.is_scene()).and_then(tiles::level);
            let slide = slide.map(|(level, _)| Act::Slide { device: c.id.clone(), level, done: true });
            let mut face = c.face(p, c.lies());
            if act.is_none() {
                (face.word, face.kind) = ("Offline".into(), Kind::Off);
            }
            self.put(at.x - CARD.0 / 2.0, at.y - CARD.1 / 2.0, CARD.0, CARD.1, Draw::Card { id: c.id.clone(), face, turn: at.turn, slide }, act);
        }
        if h.save {
            // (above the hand; if there is no room, in a corner)
            let y = if table.h - tray > 160.0 { tray + 8.0 } else { 6.0 };
            self.button(p, table.w - 122.0 - 10.0, y, 122.0, 32.0, "Save as Card", Key::Chosen, 16.0, Act::Keep);
        }
    }

    /// One card with its corner at 0, 0.
    fn playing_card(&mut self, f: &Face) {
        let (back, ink, disc, icon) = match f.kind {
            Kind::On => (0xfbfaf4, 0x10181c, f.color, 0x10181c),
            Kind::Off => (0xc9d1d4, 0x2a3438, 0x9aa7ad, 0x10181c),
            Kind::Scene => (0x10202c, 0xffffff, f.color, 0x10181c),
        };
        let (w, h) = CARD;
        self.put(0.0, 0.0, w, h, Draw::Box { color: back, border: Some(mix(back, if f.kind == Kind::Scene { 0xffffff } else { 0x000000 }, 0.14)), radius: 9.0, hot: None }, None);
        if f.kind == Kind::Scene {
            self.icon(5.0, 4.0, 14.0, 14.0, ICON, 13.0, 0xffd76a);
        } else {
            self.text(7.0, 3.0, w - 10.0, 17.0, &f.word, 11.5, 700, ink);
        }
        self.disc((w - 42.0) / 2.0, 21.0, 42.0, disc, &f.icon, 26.0, icon, None);
        let lines = self.lines(&f.name, 11.0, 700, w - 8.0);
        let y = 79.5 - 7.0 * lines.len() as f32;
        for (i, l) in lines.iter().enumerate() {
            self.centered(3.0, y + 13.5 * i as f32, w - 6.0, 15.0, l, 11.0, 700, ink);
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

/// Draws a card with its middle at a place, in pixels. `up`: it is held.
pub fn paint(g: &G, pal: &Palette, s: f32, f: &Face, at: Spot, up: bool, hot: bool) {
    let still = at.turn.abs() < 0.05;
    // (turned it is drawn from a larger picture, or its words would be blurred)
    let shot = shot(pal, f, if still { s } else { 2.0 * s });
    let (w, h) = ((CARD.0 * s).round(), (CARD.1 * s).round());
    let mid = if still { ((at.x - w / 2.0).round() + w / 2.0, (at.y - h / 2.0).round() + h / 2.0) } else { (at.x, at.y) };
    g.turned(mid, at.turn, |g| {
        let (x, y, iw, ih) = ((-w / 2.0) as i32, (-h / 2.0) as i32, w as i32, h as i32);
        let (down, blur, dark) = if up { (9.0, 14.0, 0.75) } else { (2.0, 5.0, 0.6) };
        g.round_soft(x, y + (down * s) as i32, iw, ih, 9.0 * s, 0x000000, blur * s, dark);
        g.image_in(&shot.2, (shot.0, shot.1), (-w / 2.0, -h / 2.0, w, h));
        if hot {
            g.round_rect(x, y, iw, ih, 9.0 * s, if f.kind == Kind::Scene { 0xffffff } else { 0x000000 }, 14);
        }
    });
}

/// Where a card that flies from `from` to `to` is, `k` of the way.
pub fn between(from: Spot, to: Spot, k: f32) -> Spot {
    let k = 1.0 - (1.0 - k.clamp(0.0, 1.0)).powi(3);
    let mix = |a: f32, b: f32| a + (b - a) * k;
    Spot { x: mix(from.x, to.x), y: mix(from.y, to.y), turn: mix(from.turn, to.turn) }
}

impl Sheet {
    /// Where the middle of a card belongs, in pixels of its zone.
    fn home_of(e: &El) -> Option<(&str, Spot)> {
        let Draw::Card { id, turn, .. } = &e.draw else { return None };
        let mid = |a: i32, b: i32| (a + b) as f32 / 2.0;
        Some((id, Spot { x: mid(e.r.left, e.r.right), y: mid(e.r.top, e.r.bottom), turn: *turn }))
    }

    /// Where a card is now: held, on its way, or in its place.
    pub fn card_at(&self, e: &El) -> Option<Spot> {
        let (id, home) = Self::home_of(e)?;
        if let Some(c) = self.carry.as_ref().filter(|c| c.moved && c.id == id) {
            return Some(c.at);
        }
        Some(match self.flights.get(id) {
            Some((from, _, since)) => between(*from, home, crate::app::sys::mono_ms().saturating_sub(*since) as f32 / FLY_MS as f32),
            None => home,
        })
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

    pub fn flying(&mut self) -> bool {
        self.flights.retain(|_, f| crate::app::sys::mono_ms() < f.2 + FLY_MS);
        !self.flights.is_empty()
    }
}

impl App {
    /// The cards of a page, if it has cards.
    pub(super) fn hand_view(&self, page: usize) -> Option<Hand> {
        let held = self.settings.popup.pages.get(page)?.held()?;
        let cards = held.iter().map(|h| self.card_view(h)).collect();
        Some(Hand { cards, save: self.table == Some(page) && !self.table_steps(page).is_empty() })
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
