//! Settings > Popup, where the popup is designed, and Settings > Notifications.

use crate::app::assistant::SHORTCUT;
use crate::app::frame;
use crate::app::hand::Hand;
use crate::app::panel::{self, State, View};
use crate::app::state::App;
use crate::app::theme::{self, Palette};
use crate::app::tiles::{kind_name, Now, TileView};
use crate::app::ui::{image, q, rgb, s, UiAct};
use crate::app::{cards, sys, tray};
use crate::{CardRow, ColorRow, DesignRow, DesignTile, IconTile, PartRow, SettingsWindow, WatchRow};
use slint::{Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use windowsill::core::button::{is_button, titled};
use windowsill::core::card::{Card, ALL, KINDS};
use windowsill::core::hand::{self, Colors};
use windowsill::core::home::short_name;
use windowsill::core::pc;
use windowsill::core::picture::Way;
use windowsill::core::protocol::Device;
use windowsill::core::shortcut::{self, Shortcut};
use windowsill::core::tiles::{self, first_size, grid_step, Layout, Page, Size, Style, Tile, COLUMNS, ROWS, STYLES};
use windowsill::core::watch::{self, When};
use windowsill::core::{glyph, risk};

const UNDO: usize = 60;
const ICONS_FOUND: usize = 63;
/// What the list of icons begins with.
const USUAL_ICONS: [&str; 45] = [
    "lightbulb",
    "ceiling-light",
    "floor-lamp",
    "desk-lamp",
    "lamp",
    "led-strip-variant",
    "string-lights",
    "wall-sconce-round",
    "outdoor-lamp",
    "chandelier",
    "fan",
    "ceiling-fan",
    "thermostat",
    "thermometer",
    "water-percent",
    "radiator",
    "air-conditioner",
    "fire",
    "door",
    "door-open",
    "window-closed-variant",
    "garage",
    "gate",
    "lock",
    "key",
    "blinds",
    "curtains",
    "power-plug",
    "power",
    "speaker",
    "television",
    "music",
    "play",
    "sofa",
    "bed",
    "desk",
    "stove",
    "fridge",
    "coffee",
    "washing-machine",
    "robot-vacuum",
    "car",
    "flower",
    "weather-night",
    "home",
];

/// In the list: a card that is not on the popup yet. The kind follows, and for a tile with one control that too.
const NEW: &str = "new:";

/// What the page asks for.
#[derive(Debug, Clone)]
pub enum Do {
    Grid {
        columns: bool,
        up: bool,
    },
    /// In percent.
    Scale(i32),
    ShowPage(i32),
    AddPage,
    RemovePage,
    PageRenamed,
    PickUp(String),
    /// Column and row; -1: the first free spot.
    Drop(String, i32, i32),
    TakeOff(String),
    Nudge(i32, i32),
    Undo,
    Redo,
    Choose(String),
    /// Shows the page it is on.
    Find(String),
    TileRenamed,
    SetSize(i32),
    SetAsks(bool),
    /// What is shown of a tile, or on a card.
    Option(String, i32),
    /// A new page with everything of a room that is not on the popup yet.
    RoomPage(String),
    /// The page that is shown has cards, or tiles again.
    Cards(bool),
    TakeCard(String),
    /// One of the colors of a page of cards (see COLORS). None: as it comes.
    Color(i32, Option<u32>),
    /// The steps of one that is a button of the user's own.
    EditCard(String),
    IconsFiltered,
    PickIcon(String),
    /// The shortcut of an icon beside the clock is about to be pressed, or no longer.
    Record(u32, bool),
    Pressed(u32, Shortcut),
    NoShortcut(u32),
}

/// A color of a page of cards that can be chosen.
struct Shade {
    name: &'static str,
    of: fn(&mut Colors) -> &mut Option<u32>,
    /// As it comes, if the theme is dark or not.
    usual: fn(bool) -> u32,
    offers: [u32; 12],
}

const COLORS: [Shade; 4] = [
    Shade {
        name: "Table",
        of: |c| &mut c.table,
        usual: |dark| Colors::default().felt(dark).0,
        offers: [0x1f5b45, 0x1d4a73, 0x5a2036, 0x4b2f63, 0x5b3d28, 0x2f363c, 0x4b9a78, 0x6fa3cc, 0xc98a9b, 0xa995cf, 0xd8c3a0, 0xe3e8ea],
    },
    Shade {
        name: "Hand",
        of: |c| &mut c.hand,
        // (the table goes on there)
        usual: |dark| Colors::default().felt(dark).1,
        offers: [0x0b2a20, 0x0f2740, 0x33111e, 0x281838, 0x332115, 0x14191d, 0x24644a, 0x3f6d92, 0x8f5263, 0x6f5c98, 0xa88d63, 0xb9c3c7],
    },
    Shade {
        name: "Cards",
        of: |c| &mut c.cards,
        usual: |_| Colors::default().paper(true).0,
        offers: [0xfffdf7, 0xffffff, 0xf4e4c6, 0xdcebf7, 0xe0f0e3, 0xf7dfe4, 0x10202c, 0x24292e, 0x3b2a1e, 0x1c3a5e, 0x1d4634, 0x4a1f30],
    },
    Shade {
        name: "Icons",
        of: |c| &mut c.icons,
        // (each device has its own)
        usual: |_| 0x9fadb3,
        offers: [0xffbd4a, 0xff8a5c, 0xff6d4a, 0xff8fb4, 0xbd8cff, 0x8fa0ff, 0x6db4ff, 0x38cdbb, 0x9fe0a8, 0xd9c08a, 0xc9d1d4, 0x10181c],
    },
];

type Pictures = HashMap<String, (TileView, bool, Palette, u32, Image)>;

#[derive(Default)]
pub struct Designer {
    page: usize,
    chosen: String,
    undo: Vec<Layout>,
    redo: Vec<Layout>,
    /// What changed last: typing a name is one change, not one for each letter.
    last: String,
    /// The icon whose shortcut is being pressed (0: none), and why the last one could not be had.
    pub(super) recording: u32,
    note: (u32, String),
    /// The popup without its tiles as it was drawn last, with what it was drawn from.
    empty: RefCell<Option<(State, Palette, u32, Image)>>,
    /// Pictures of tiles as they were drawn last, and of icons.
    drawn: RefCell<Pictures>,
    icons: RefCell<HashMap<String, Image>>,
}

/// How large the preview is, in pixels of the screen.
fn zoom(w: &SettingsWindow) -> f32 {
    use slint::ComponentHandle;
    (w.get_d_zoom() * w.window().scale_factor()).clamp(0.2, 4.0)
}

/// From premultiplied pixels.
fn from_pixels(w: i32, h: i32, px: &[u32]) -> Image {
    let bytes: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
    Image::from_rgba8_premultiplied(slint::SharedPixelBuffer::clone_from_slice(&bytes, w as u32, h as u32))
}

pub fn model<T: Clone + 'static>(all: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(all))
}

/// Puts `new` into a list, changing only the lines that are different: what the mouse holds stays.
pub(super) fn renew<T: Clone + PartialEq + 'static>(old: ModelRc<T>, new: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    if old.row_count() != new.len() {
        return set(model(new));
    }
    for (i, n) in new.into_iter().enumerate() {
        if old.row_data(i).as_ref() != Some(&n) {
            old.set_row_data(i, n);
        }
    }
}

fn matches(filter: &str, what: &str) -> bool {
    let what = what.to_lowercase();
    filter.to_lowercase().split_whitespace().all(|w| what.contains(w))
}

pub fn wire(w: &SettingsWindow) {
    use slint::ComponentHandle;
    let d = |x: Do| q(UiAct::Design(x));
    w.on_d_filtered(|| q(UiAct::Refill));
    w.on_d_zoomed(|| q(UiAct::Refill));
    w.on_d_grid_step(move |columns, up| d(Do::Grid { columns, up }));
    w.on_d_set_scale(move |percent| d(Do::Scale(percent)));
    w.on_d_show_page(move |i| d(Do::ShowPage(i)));
    w.on_d_add_page(move || d(Do::AddPage));
    w.on_d_remove_page(move || d(Do::RemovePage));
    w.on_d_page_renamed(move || d(Do::PageRenamed));
    w.on_d_pick_up(move |id| d(Do::PickUp(id.into())));
    w.on_d_drop(move |id, c, r| d(Do::Drop(id.into(), c, r)));
    w.on_d_take_off(move |id| d(Do::TakeOff(id.into())));
    w.on_d_nudge(move |x, y| d(Do::Nudge(x, y)));
    w.on_d_undo(move || d(Do::Undo));
    w.on_d_redo(move || d(Do::Redo));
    w.on_d_choose(move |id| d(Do::Choose(id.into())));
    w.on_d_find_tile(move |id| d(Do::Find(id.into())));
    w.on_d_tile_renamed(move || d(Do::TileRenamed));
    w.on_d_set_size(move |i| d(Do::SetSize(i)));
    w.on_d_set_asks(move |on| d(Do::SetAsks(on)));
    w.on_d_option(move |what, i| d(Do::Option(what.into(), i)));
    w.on_d_room_page(move |room| d(Do::RoomPage(room.into())));
    w.on_d_show_cards(move |on| d(Do::Cards(on)));
    w.on_d_take_card(move |id| d(Do::TakeCard(id.into())));
    let of = |c: slint::Color| (c.red() as u32) << 16 | (c.green() as u32) << 8 | c.blue() as u32;
    w.on_d_set_color(move |i, c| d(Do::Color(i, Some(of(c)))));
    w.on_d_reset_color(move |i| d(Do::Color(i, None)));
    // (only once it is a color)
    w.on_d_type_color(move |i, t| _ = hand::color(&t).map(|c| d(Do::Color(i, Some(c)))));
    w.on_d_edit_card(move |id| d(Do::EditCard(id.into())));
    w.on_d_icons_filtered(move || d(Do::IconsFiltered));
    w.on_d_pick_icon(move |n| d(Do::PickIcon(n.into())));
    w.on_d_record(move |on| d(Do::Record(tray::POPUP, on)));
    w.on_d_clear_shortcut(move || d(Do::NoShortcut(tray::POPUP)));
    w.on_a_record(move |on| d(Do::Record(SHORTCUT, on)));
    w.on_a_clear_shortcut(move || d(Do::NoShortcut(SHORTCUT)));
    let keys = move |icon: u32| {
        if let Some(s) = pressed() {
            d(Do::Pressed(icon, s));
        }
    };
    w.on_d_key_down(move || keys(tray::POPUP));
    w.on_a_key_down(move || keys(SHORTCUT));
    let weak = w.as_weak();
    w.on_d_tile_at(move |c, r| {
        let Some(w) = weak.upgrade() else { return -1 };
        let hit = w.get_d_tiles().iter().position(|t| (t.col..t.col + t.w).contains(&c) && (t.row..t.row + t.h).contains(&r));
        hit.map_or(-1, |i| i as i32)
    });
}

/// The keys that are held down at this moment, if they make a shortcut.
fn pressed() -> Option<Shortcut> {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let down = |k: u32| unsafe { GetAsyncKeyState(k as i32) } < 0;
    let mods =
        [(0x11, shortcut::CTRL), (0x12, shortcut::ALT), (0x10, shortcut::SHIFT), (0x5B, shortcut::WIN), (0x5C, shortcut::WIN)].iter().filter(|m| down(m.0)).fold(0, |a, m| a | m.1);
    (8..=0xC0).filter(|k| down(*k)).find_map(|k| Shortcut::new(mods, k))
}

impl App {
    /// Changes the popup in a way that can be undone. The same `what` again is part of the same change.
    fn design(&mut self, what: &str, change: impl FnOnce(&mut Layout)) {
        let before = self.settings.popup.clone();
        change(&mut self.settings.popup);
        if self.settings.popup == before {
            return;
        }
        let d = &mut self.design;
        if what.is_empty() || d.last != what {
            d.undo.push(before);
            if d.undo.len() > UNDO {
                d.undo.remove(0);
            }
        }
        d.last = what.into();
        d.redo.clear();
        self.save();
    }

    fn undo(&mut self, back: bool) {
        let d = &mut self.design;
        let (from, to) = if back { (&mut d.undo, &mut d.redo) } else { (&mut d.redo, &mut d.undo) };
        if let Some(l) = from.pop() {
            to.push(std::mem::replace(&mut self.settings.popup, l));
            d.last.clear();
            self.save();
        }
    }

    /// The tile of a device, or a new one. A card that is not on the popup yet is always a new one.
    fn tile_for(&self, id: &str) -> Option<Tile> {
        if let Some(t) = self.settings.popup.tile(id) {
            return Some(t.clone());
        }
        if let Some(new) = id.strip_prefix(NEW) {
            let (kind, part) = new.split_once(':').map_or((new, None), |(k, p)| (k, Some(p)));
            let card = Card::new(kind, part, self.facts.as_deref())?;
            return Some(Tile { device: self.settings.popup.new_card(), size: card.first_size(), card: Some(card), ..Default::default() });
        }
        let d = self.device(id)?;
        let icon = Some(cards::device_icon(&d).to_string());
        Some(Tile { device: id.into(), size: first_size(&d), name: d.name, icon, ..Default::default() })
    }

    /// For trying things out: a tile in the size with this number.
    /// `with`: "icon" and "name" hide these, the name of a style draws it in that.
    pub fn pretend_tile(&mut self, page: usize, id: &str, size: usize, with: &[&str]) {
        let Some(mut t) = self.tile_for(id) else { return log::warn!("script: no {id}") };
        t.show(!with.contains(&"icon"), !with.contains(&"name"));
        t.style = STYLES.iter().find(|x| with.contains(&x.1)).map(|x| x.0);
        t.size = self.sizes(&t).get(size).copied().unwrap_or(t.size);
        while self.settings.popup.pages.len() <= page {
            self.settings.popup.pages.push(Page::default());
        }
        self.settings.popup.settle(t, page, None);
        self.refresh();
    }

    /// The sizes a tile can have.
    fn sizes(&self, t: &Tile) -> Vec<Size> {
        match &t.card {
            Some(c) => c.sizes(),
            None => self.device(&t.device).map(|d| tiles::sizes(&d, self.settings.popup.columns)).unwrap_or_default(),
        }
    }

    /// Changes the card that is chosen. It takes the room that it then needs.
    fn change_card(&mut self, change: impl FnOnce(&mut Card)) {
        let id = self.design.chosen.clone();
        self.design("", |l| {
            let Some(t) = l.tile_mut(&id) else { return };
            let Some(card) = &mut t.card else { return };
            change(card);
            let sizes = card.sizes();
            if !sizes.contains(&t.size) {
                let size = card.first_size();
                l.grow(&id, size);
            }
        });
    }

    fn option(&mut self, what: &str, i: usize) {
        let page = self.design.page;
        let chosen = self.design.chosen.clone();
        let screens: Vec<String> = self.facts.iter().flat_map(|f| &f.screens).map(|s| s.id.clone()).collect();
        match what {
            "tidy" => self.design("", |l| l.close_gaps(page)),
            "icon" => self.change_tile("", |t| t.show(i == 1, t.show_name)),
            "name" => self.change_tile("", |t| t.show(t.show_icon, i == 1)),
            // (the first is the one of the popup)
            "style" => self.change_tile("", |t| t.style = i.checked_sub(1).and_then(|i| STYLES.get(i)).map(|x| x.0)),
            "popup-style" => self.design("", |l| l.style = STYLES.get(i).map_or(l.style, |x| x.0)),
            "part" => self.change_card(|c| {
                let offered = c.all().iter().filter(|p| c.offers(p.0)).nth(i);
                if let Some(p) = offered {
                    c.turn(p.0);
                }
            }),
            "monitor" => self.change_card(|c| {
                if let Card::Picture(p) = c {
                    p.monitor = match i {
                        0 => String::new(),
                        i => screens.get(i - 1).cloned().unwrap_or_else(|| ALL.into()),
                    };
                }
            }),
            "way" => self.change_card(|c| {
                if let Card::Picture(p) = c {
                    p.way = [None, Some(Way::Nvidia), Some(Way::Windows)][i.min(2)];
                }
            }),
            "copy" => {
                if let Some(t) = self.settings.popup.tile(&chosen).cloned() {
                    self.place_tile(Tile { device: self.settings.popup.new_card(), ..t });
                }
            }
            _ => {}
        }
    }

    /// A page shows cards, or its tiles again. One that never had cards gets them from its tiles.
    pub fn show_cards(&mut self, page: usize, cards: bool) {
        let Some(p) = self.settings.popup.pages.get(page) else { return };
        let sound = |t: &Tile| matches!(&t.card, Some(Card::Sound { show }) if show.iter().any(|s| s == "volume"));
        let new = p.tiles.iter().filter_map(|t| self.new_card(if sound(t) { "pc:volume" } else { &t.device })).collect();
        self.design("", |l| l.show_cards(page, cards, new));
    }

    /// A new page for a room.
    fn room_page(&mut self, name: &str) {
        let Some((_, devices)) = self.by_room().into_iter().find(|r| r.0 == name) else { return };
        let new: Vec<Tile> = devices.iter().filter(|(id, _)| self.settings.popup.tile(id).is_none()).filter_map(|(id, _)| self.tile_for(id)).collect();
        if new.is_empty() {
            return;
        }
        let page = self.settings.popup.pages.len();
        self.design("", |l| {
            l.pages.push(Page { name: name.into(), ..Default::default() });
            for t in new {
                l.settle(t, page, None);
            }
        });
        self.design.page = page;
        self.design.chosen.clear();
    }

    pub fn on_design(&mut self, w: &SettingsWindow, what: Do) {
        let page = self.design.page;
        let chosen = self.design.chosen.clone();
        match what {
            Do::Grid { columns, up } => {
                let (most_columns, most_rows) = most(self.settings.popup_size());
                self.design("grid", |l| {
                    let (c, r) = (l.columns, l.rows);
                    if columns {
                        l.set_grid(grid_step(c, up, &COLUMNS, most_columns), r);
                    } else {
                        l.set_grid(c, grid_step(r, up, &ROWS, most_rows));
                    }
                });
            }
            Do::Scale(percent) => self.resize_popup(percent.max(0) as u32),
            Do::ShowPage(i) => self.design.page = i.max(0) as usize,
            Do::AddPage => {
                self.design("", |l| l.pages.push(Page::default()));
                self.design.page = self.settings.popup.pages.len() - 1;
                self.design.chosen.clear();
            }
            Do::RemovePage => {
                self.design("", |l| l.remove_page(page));
                self.design.page = page.saturating_sub(1);
            }
            Do::PageRenamed => {
                let name = w.get_d_page_name().to_string();
                self.design(&format!("page {page}"), |l| l.pages[page].name = name);
            }
            Do::Cards(on) => {
                self.show_cards(page, on);
                self.design.chosen.clear();
            }
            Do::Color(i, to) => {
                let Some(c) = COLORS.get(i as usize) else { return };
                // (dragging through the colors is one change)
                let what = if to.is_some() { format!("color {i} {page}") } else { String::new() };
                self.design(&what, |l| *(c.of)(&mut l.pages[page].colors) = to);
            }
            Do::EditCard(id) => self.edit_button(&id),
            Do::TakeCard(id) => self.design("", |l| l.pages[page].cards.retain(|c| c.device != id)),
            Do::PickUp(id) if self.has_cards(page) => {
                if let Some(c) = self.new_card(&id) {
                    let scale = zoom(w);
                    let (cw, ch, px) = &*crate::app::hand::shot(&theme::palette(), &self.card_view(&c).new_face(&theme::palette(), &self.settings.popup.pages[page].colors), scale);
                    w.set_d_held(from_pixels(*cw, *ch, px));
                    w.set_d_held_w(1);
                    w.set_d_held_h(1);
                }
                return;
            }
            Do::Drop(id, ..) if self.has_cards(page) => self.add_card(page, &id),
            Do::PickUp(id) => {
                if let Some(t) = self.tile_for(&id) {
                    let (cw, ch) = t.cells(self.settings.popup.columns);
                    let p = self.picture(w, &self.tile_view(&t));
                    w.set_d_held(p);
                    w.set_d_held_w(cw as i32);
                    w.set_d_held_h(ch as i32);
                }
                return;
            }
            Do::Drop(id, c, r) => {
                if let Some(t) = self.tile_for(&id) {
                    self.design.chosen = t.device.clone();
                    if c < 0 || r < 0 {
                        let mut to = page;
                        self.design("", |l| to = l.settle(t, page, None));
                        self.design.page = to;
                    } else {
                        self.design("", |l| l.put(t, page, (c as usize, r as usize)));
                    }
                }
            }
            Do::TakeOff(id) => {
                self.design("", |l| drop(l.remove(&id)));
                self.design.chosen.clear();
            }
            Do::Nudge(x, y) => {
                if let Some(t) = self.settings.popup.tile(&chosen).cloned() {
                    let to = (t.col.saturating_add_signed(x as isize), t.row.saturating_add_signed(y as isize));
                    if self.settings.popup.within(t.cells(self.settings.popup.columns), to) != (t.col, t.row) {
                        self.design(&format!("nudge {chosen}"), |l| l.put(t, page, to));
                    }
                }
            }
            Do::Undo => self.undo(true),
            Do::Redo => self.undo(false),
            Do::Choose(id) => self.design.chosen = id,
            Do::Find(id) => {
                if let Some(p) = self.settings.popup.page_of(&id) {
                    self.design.page = p;
                    self.design.chosen = id;
                }
            }
            Do::TileRenamed => {
                let name = w.get_d_tile_name().to_string();
                self.change_tile(&format!("name {chosen}"), |t| t.own_name = name);
            }
            Do::SetSize(i) => {
                if let Some(size) = self.settings.popup.tile(&chosen).and_then(|t| self.sizes(t).get(i.max(0) as usize).copied()) {
                    self.design("", |l| l.resize(&chosen, size));
                    // (a full page may have passed it on)
                    self.design.page = self.settings.popup.page_of(&chosen).unwrap_or(page);
                }
            }
            Do::SetAsks(on) => self.change_tile("", |t| t.at_once = !on),
            Do::Option(what, i) => {
                self.option(&what, i.max(0) as usize);
                self.design.page = self.settings.popup.page_of(&chosen).filter(|_| what != "copy").unwrap_or(self.design.page);
            }
            Do::RoomPage(room) => self.room_page(&room),
            Do::IconsFiltered => return self.find_icons(w),
            Do::PickIcon(name) if self.editor.open.is_some() => return self.set_button_icon(&name),
            Do::PickIcon(name) => self.change_tile("", |t| t.own_icon = name),
            Do::Record(icon, on) => {
                // (the box of one may lose the keyboard after that of another got it)
                if on || self.design.recording == icon {
                    self.design.recording = if on { icon } else { 0 };
                    self.design.note = Default::default();
                    if on {
                        // (or pressing one that is in use would open something)
                        self.free_shortcuts();
                    } else {
                        self.set_shortcuts();
                    }
                }
            }
            Do::Pressed(icon, new) if self.design.recording == icon => {
                self.design.recording = 0;
                self.design.note = Default::default();
                let new = new.to_string();
                if let Some(who) = self.who_has(icon, &new) {
                    self.design.note = (icon, format!("{new} is the shortcut of {who}"));
                    self.set_shortcuts();
                } else {
                    let old = std::mem::replace(self.shortcut_mut(icon), new.clone());
                    if self.set_shortcuts().contains(&icon) {
                        self.design.note = (icon, format!("{new} is taken by Windows or another program"));
                        *self.shortcut_mut(icon) = old;
                        self.set_shortcuts();
                    } else {
                        self.save();
                    }
                }
            }
            Do::Pressed(..) => {}
            Do::NoShortcut(icon) => {
                self.shortcut_mut(icon).clear();
                self.design.note = Default::default();
                self.set_shortcuts();
                self.save();
            }
        }
        self.refresh();
    }

    fn has_cards(&self, page: usize) -> bool {
        self.settings.popup.pages.get(page).is_some_and(|p| p.as_cards)
    }

    fn add_card(&mut self, page: usize, id: &str) {
        if let Some(c) = self.new_card(id) {
            self.design("", |l| {
                if !l.pages[page].cards.iter().any(|x| x.device == c.device) {
                    l.pages[page].cards.push(c);
                }
            });
        }
    }

    /// Puts a new tile on the page that is shown, and chooses it.
    pub(super) fn place_tile(&mut self, t: Tile) {
        if self.has_cards(self.design.page) {
            return self.add_card(self.design.page, &t.device);
        }
        let mut page = self.design.page;
        self.design.chosen = t.device.clone();
        self.design("", |l| page = l.settle(t, page, None));
        self.design.page = page;
    }

    /// Shows a tile, if there is one.
    pub(super) fn choose_tile(&mut self, id: &str) {
        if let Some(p) = self.settings.popup.page_of(id) {
            self.design.page = p;
            self.design.chosen = id.into();
        }
    }

    /// For good: Undo does not bring it back.
    pub(super) fn forget_tile(&mut self, id: &str) {
        let d = &mut self.design;
        for l in d.undo.iter_mut().chain(&mut d.redo).chain([&mut self.settings.popup]) {
            l.forget(id);
        }
        d.chosen.clear();
    }

    fn change_tile(&mut self, what: &str, change: impl FnOnce(&mut Tile)) {
        let id = self.design.chosen.clone();
        self.design(what, |l| {
            if let Some(t) = l.tile_mut(&id) {
                change(t);
            }
        });
    }

    pub(super) fn icon_image(&self, name: &str) -> Image {
        self.design.icons.borrow_mut().entry(name.to_string()).or_insert_with(|| image(&glyph::argb(name, 56, 1.0, 0xffffff), 56)).clone()
    }

    fn find_icons(&self, w: &SettingsWindow) {
        let text = w.get_d_icon_filter();
        let names = if text.trim().is_empty() { USUAL_ICONS.to_vec() } else { glyph::search(&text, ICONS_FOUND) };
        let usual = names.into_iter().filter(|n| glyph::known(Some(n), "") == *n);
        w.set_d_found(model(usual.map(|n| IconTile { name: s(n), image: self.icon_image(n) }).collect()));
    }

    /// A tile as it looks on the popup, at the size it has in the preview.
    fn picture(&self, w: &SettingsWindow, t: &TileView) -> Image {
        let scale = zoom(w);
        let (pal, online) = (frame::palette(&theme::palette(), self.settings.popup.style), self.is_online());
        let mut drawn = self.design.drawn.borrow_mut();
        // (where it stands does not change how it looks)
        let t = TileView { at: (0, 0), ..t.clone() };
        if let Some((_, _, _, _, i)) = drawn.get(&t.key).filter(|d| d.0 == t && d.1 == online && d.2 == pal && d.3 == scale.to_bits()) {
            return i.clone();
        }
        let (pw, ph, px) = panel::picture(&t, &Now { online, ran: None, art: &[], ages: &[], mates: &[], songs: &[] }, &pal, scale);
        let i = from_pixels(pw, ph, &px);
        drawn.insert(t.key.clone(), (t, online, pal, scale.to_bits(), i.clone()));
        i
    }

    /// The popup without its tiles, in its style.
    fn empty_picture(&self, w: &SettingsWindow, page: usize) -> Image {
        let scale = zoom(w);
        let popup = &self.settings.popup;
        let pal = frame::palette(&theme::palette(), popup.style);
        let view = View::Grid { tiles: vec![], title: self.page_title(page), page, pages: popup.pages.len(), hand: self.hand_view(page).map(|h| Hand { save: false, ..h }) };
        // (what comes and goes on it is no part of its look)
        let state = State {
            view,
            scale: 1.0,
            aside: false,
            note: None,
            list: None,
            ran: None,
            art: vec![],
            ages: vec![],
            mates: vec![],
            songs: vec![],
            graph: None,
            forecast: None,
            timers: vec![],
            lines: vec![],
            ..self.panel_state()
        };
        let mut drawn = self.design.empty.borrow_mut();
        if let Some(d) = drawn.as_ref().filter(|d| d.0 == state && d.1 == pal && d.2 == scale.to_bits()) {
            return d.3.clone();
        }
        let (pw, ph, px) = panel::empty_picture(&state, &pal, scale);
        let i = from_pixels(pw, ph, &px);
        *drawn = Some((state, pal, scale.to_bits(), i.clone()));
        i
    }

    /// Devices by room, this PC and its monitors first.
    pub(super) fn by_room(&self) -> Vec<(String, Vec<(String, Device)>)> {
        let mut seen = std::collections::HashSet::new();
        let mut out = pc::own_devices(self.facts.as_deref());
        for r in &self.home.rooms {
            out.push((r.name.clone(), r.devices.iter().filter(|id| seen.insert(id.to_string())).filter_map(|id| Some((id.clone(), self.home.device(id)?))).collect()));
        }
        out
    }

    pub fn fill_designer(&mut self, w: &SettingsWindow) {
        self.design.page = self.design.page.min(self.settings.popup.pages.len() - 1);
        let page = self.design.page;
        if self.settings.popup.page_of(&self.design.chosen) != Some(page) {
            self.design.chosen.clear();
        }
        let popup = &self.settings.popup;
        // the list
        let filter = w.get_d_filter().to_string();
        let as_cards = popup.pages[page].as_cards;
        w.set_d_cards_page(as_cards);
        let held = popup.pages[page].held().unwrap_or_default().iter().map(|h| self.card_view(h));
        renew(w.get_d_cards(), held.map(|c| CardRow { id: s(&c.id), name: s(&c.name), icon: self.icon_image(&c.icon), own: is_button(&c.id) }).collect(), |m| w.set_d_cards(m));
        let (mut colors, dark) = (popup.pages[page].colors, theme::palette().dark);
        let there = w.get_d_colors();
        let shades = COLORS.iter().enumerate().filter(|_| as_cards).map(|(i, c)| {
            let own = *(c.of)(&mut colors);
            // (the hand goes with a table that has its own color)
            let usual = if c.name == "Hand" { colors.felt(dark).1 } else { (c.usual)(dark) };
            let now = own.unwrap_or(usual);
            let note = if c.name == "Icons" && own.is_none() { "Per Device" } else { "" };
            // (the same list as before: a new one would count as a change)
            let offers = there.row_data(i).map_or_else(|| model(c.offers.map(rgb).to_vec()), |r| r.offers);
            ColorRow { name: s(c.name), color: rgb(now), text: s(&format!("#{now:06x}")), own: own.is_some(), note: s(note), offers }
        });
        renew(w.get_d_colors(), shades.collect(), |m| w.set_d_colors(m));
        let mut rows = vec![];
        let mut all = self.by_room();
        all.insert(0, self.own_buttons());
        let line = |id: &str, name: &str, icon: &str| DesignRow { id: s(id), name: s(name), icon: self.icon_image(icon), ..Default::default() };
        for (room, devices) in all {
            let mut list: Vec<DesignRow> = vec![];
            // the cards of this PC, each with its controls one by one
            for c in KINDS.iter().filter(|_| room == "This PC" && !as_cards).filter_map(|k| Card::new(k, None, self.facts.as_deref())) {
                let kind = c.kind();
                let whole = matches(&filter, &format!("{room} {kind} card"));
                let parts: Vec<_> = c.all().iter().filter(|p| whole || matches(&filter, &format!("{room} {kind} {}", p.1))).collect();
                if parts.is_empty() {
                    continue;
                }
                list.push(DesignRow { kind: s("Card"), b_id: s("card"), ..line(&format!("{NEW}{kind}"), kind, c.icon()) });
                for two in parts.chunks(2) {
                    let id = |p: &(&str, &str)| s(&format!("{NEW}{kind}:{}", p.0));
                    let second = two.get(1);
                    list.push(DesignRow {
                        a_id: id(two[0]),
                        a_name: s(two[0].1),
                        b_id: second.map(|p| id(p)).unwrap_or_default(),
                        b_name: s(second.map_or("", |p| p.1)),
                        ..Default::default()
                    });
                }
            }
            let mut free = 0;
            let offered = |id: &str, d: &Device| if as_cards { hand::plays(id, d) } else { Card::of_device(id).is_none() };
            for (id, d) in devices.iter().filter(|(id, d)| offered(id, d)).filter(|(_, d)| matches(&filter, &format!("{room} {} {}", d.name, kind_name(d)))) {
                let here = as_cards && popup.pages[page].cards.iter().any(|c| c.device == *id);
                let place = if as_cards { here.then_some(page) } else { popup.page_of(id) }.map(|p| match popup.pages[p].name.as_str() {
                    "" => format!("Page {}", p + 1),
                    name => name.to_string(),
                });
                free += place.is_none() as usize;
                list.push(DesignRow { kind: s(kind_name(d)), place: s(&place.unwrap_or_default()), ..line(id, short_name(&d.name, &room), cards::device_icon(d)) });
            }
            if !list.is_empty() {
                // (only a room of the home, and not while only a part of it is listed)
                let page = free > 0 && !as_cards && filter.trim().is_empty() && self.home.rooms.iter().any(|r| r.name == room);
                rows.push(DesignRow { header: true, id: s(&room), name: s(&room), place: s(if page { "Add Page" } else { "" }), ..Default::default() });
                rows.extend(list);
            }
        }
        if self.home.rooms.is_empty() && filter.trim().is_empty() {
            // (a line in place of the rooms)
            let why = match (self.settings.paired(), self.is_online()) {
                (false, _) => "Not connected to a home yet",
                (true, false) => "Waiting for Home Assistant",
                (true, true) => "No room is shared yet",
            };
            rows.push(DesignRow { header: true, name: s(why), ..Default::default() });
        }
        renew(w.get_d_rows(), rows, |m| w.set_d_rows(m));
        w.set_d_nothing(s("Nothing has that name"));
        // the popup
        w.set_d_columns(popup.columns as i32);
        w.set_d_lines(popup.rows as i32);
        w.set_d_scale(self.settings.popup_size() as i32);
        let place = |style: Style| STYLES.iter().position(|x| x.0 == style).unwrap_or(0);
        w.set_d_popup_style(place(popup.style) as i32);
        renew(w.get_d_styles(), STYLES.iter().map(|x| s(x.1)).collect(), |m| w.set_d_styles(m));
        w.set_d_ask(self.assistant().0);
        w.set_d_bar(self.settings.assistant.bar as i32);
        w.set_d_page(page as i32);
        let names: Vec<SharedString> = (0..popup.pages.len()).map(|i| s(&self.page_title(i))).collect();
        renew(w.get_d_pages(), names, |m| w.set_d_pages(m));
        w.set_d_title(s(&self.page_title(page)));
        w.set_d_empty(self.empty_picture(w, page));
        let pal = frame::palette(&theme::palette(), popup.style);
        w.set_d_edge(rgb(frame::edge(&pal, popup.style)));
        w.set_d_edge_round(frame::corners(popup.style).1);
        if w.get_d_page_name() != popup.pages[page].name.as_str() {
            w.set_d_page_name(s(&popup.pages[page].name));
        }
        let tiles: Vec<DesignTile> = popup.pages[page]
            .shown()
            .iter()
            .map(|t| {
                let (cw, ch) = t.cells(popup.columns);
                DesignTile { id: s(&t.device), picture: self.picture(w, &self.tile_view(t)), col: t.col as i32, row: t.row as i32, w: cw as i32, h: ch as i32 }
            })
            .collect();
        let taken = |c: usize, r: usize| tiles.iter().any(|t: &DesignTile| (t.col..t.col + t.w).contains(&(c as i32)) && (t.row..t.row + t.h).contains(&(r as i32)));
        let free = (0..popup.rows).flat_map(|r| (0..popup.columns).map(move |c| (c, r))).map(|(c, r)| !as_cards && !taken(c, r)).collect();
        renew(w.get_d_free(), free, |m| w.set_d_free(m));
        renew(w.get_d_tiles(), tiles, |m| w.set_d_tiles(m));
        w.set_d_can_undo(!self.design.undo.is_empty());
        w.set_d_can_redo(!self.design.redo.is_empty());
        // the chosen tile
        if let Some(t) = popup.tile(&self.design.chosen) {
            let d = self.device(&t.device);
            if w.get_d_tile_name() != t.own_name.as_str() {
                w.set_d_tile_name(s(&t.own_name));
            }
            let one = t.card.as_ref().is_none_or(|c| c.single().is_some());
            let usual = match &t.card {
                Some(_) => self.tile_view(&Tile { own_name: String::new(), ..t.clone() }).name,
                None => t.name.clone(),
            };
            w.set_d_tile_usual(s(&usual));
            w.set_d_tile_icon(self.icon_image(&self.tile_view(t).icon));
            // (the button for mute on a card is no picture, and the names are those of the controls)
            let kind = t.card.as_ref().filter(|_| !one).map_or("", |c| c.kind());
            w.set_d_has_icon(kind != "Sound" && (t.size == Size::Small || d.as_ref().is_none_or(|d| d.kind != "camera")));
            w.set_d_has_name(true);
            w.set_d_named(matches!(kind, "" | "Picture"));
            w.set_d_show_icon(t.show_icon);
            w.set_d_show_name(t.show_name);
            w.set_d_is_card(t.card.is_some());
            let first = format!("Default ({})", STYLES[place(popup.style)].1);
            renew(w.get_d_tile_styles(), [first.as_str()].into_iter().chain(STYLES.iter().map(|x| x.1)).map(s).collect(), |m| w.set_d_tile_styles(m));
            w.set_d_tile_style(t.style.map_or(0, |x| place(x) as i32 + 1));
            let mut monitors = vec![];
            if let Some(Card::Picture(p)) = &t.card {
                let screens = self.facts.as_ref().map_or(&[][..], |f| &f.screens);
                monitors = ["Choose on the Tile"].into_iter().chain(screens.iter().map(|x| x.name.as_str())).chain(["All in Sync"]).map(s).collect();
                let at = screens.iter().position(|x| x.id == p.monitor).map(|i| i + 1);
                w.set_d_monitor(if p.monitor.is_empty() {
                    0
                } else if p.monitor == ALL {
                    screens.len() as i32 + 1
                } else {
                    at.map_or(-1, |i| i as i32)
                });
                w.set_d_way(p.way.map_or(0, |x| if x == Way::Nvidia { 1 } else { 2 }));
            }
            renew(w.get_d_monitors(), monitors, |m| w.set_d_monitors(m));
            let shown = t.card.as_ref().map(|c| c.shown()).unwrap_or_default();
            let parts = t.card.iter().flat_map(|c| c.all().iter().filter(|p| c.offers(p.0))).map(|p| PartRow { name: s(p.1), on: shown.contains(p) });
            renew(w.get_d_parts(), parts.collect(), |m| w.set_d_parts(m));
            let sizes = self.sizes(t);
            let names = sizes.iter().map(|z| {
                s(match z {
                    Size::Small => "Small",
                    Size::Wide => "Wide",
                    Size::Tall => "Tall",
                    Size::Large => "Large",
                    Size::Row => "Full Row",
                    Size::Banner => "Widest",
                    Size::High => "Full",
                })
            });
            renew(w.get_d_sizes(), names.collect(), |m| w.set_d_sizes(m));
            w.set_d_size_index(sizes.iter().position(|z| *z == t.size).map_or(-1, |i| i as i32));
            let own = is_button(&t.device);
            w.set_d_is_button(own);
            let risk = match &t.card {
                Some(Card::Power { .. }) if !one => Some("the others"),
                Some(c) => self.device(&c.id(c.shown()[0].0, self.facts.as_deref())).as_ref().and_then(risk::risk),
                None if own => self.button_risk(&t.device).map(|r| r.0),
                None => d.as_ref().and_then(risk::risk),
            };
            w.set_d_risk(s(&titled(risk.unwrap_or(""))));
            w.set_d_asks(!t.at_once);
        }
        w.set_d_chosen(s(&self.design.chosen));
        self.fill_editor(w);
        w.set_d_shortcut(s(&self.settings.shortcut));
        w.set_d_recording(self.design.recording == tray::POPUP);
        w.set_d_shortcut_note(s(self.note_for(tray::POPUP)));
    }

    pub(super) fn note_for(&self, icon: u32) -> &str {
        if self.design.note.0 == icon {
            &self.design.note.1
        } else {
            ""
        }
    }

    /// What else has this shortcut.
    fn who_has(&self, icon: u32, shortcut: &str) -> Option<&'static str> {
        let all = [(tray::POPUP, &self.settings.shortcut, "the popup"), (SHORTCUT, &self.settings.assistant.shortcut, "the assistant")];
        all.into_iter().find(|(i, text, _)| *i != icon && *text == shortcut).map(|a| a.2)
    }

    // ---------------------------------------------------------------- notifications

    pub fn fill_watched(&self, w: &SettingsWindow) {
        let filter = w.get_watch_filter().to_string();
        let mut rows = vec![];
        let mut any = false;
        for (room, devices) in self.by_room() {
            let mut list = vec![];
            for (id, d) in devices.iter().filter(|(id, d)| !pc::is_own(id) && watch::can_watch(d)) {
                any = true;
                if !matches(&filter, &format!("{room} {} {}", d.name, kind_name(d))) {
                    continue;
                }
                let mut choices = vec![s("Off"), s("Any Change")];
                if let Some((active, rest)) = watch::words(d) {
                    choices.extend([s(&titled(active)), s(&titled(rest))]);
                }
                let index = match self.settings.watched.get(id) {
                    None => 0,
                    Some(When::Any) => 1,
                    Some(When::Active) => 2,
                    Some(When::Rest) => 3,
                };
                list.push((id.clone(), short_name(&d.name, &room).to_string(), kind_name(d), cards::device_icon(d).to_string(), choices, index));
            }
            if !list.is_empty() {
                rows.push(WatchRow { header: true, id: s(""), name: s(&room), ..Default::default() });
                rows.extend(list.into_iter().map(|(id, name, kind, icon, choices, index)| WatchRow {
                    header: false,
                    id: s(&id),
                    name: s(&name),
                    kind: s(kind),
                    icon: self.icon_image(&icon),
                    choices: model(choices),
                    index,
                }));
            }
        }
        // (lists of choices compare by identity: look at the rest, or an open list would close)
        let old = w.get_watch_rows();
        let same = old.row_count() == rows.len()
            && old.iter().zip(&rows).all(|(a, b)| (&a.id, &a.name, a.index, a.choices.row_count()) == (&b.id, &b.name, b.index, b.choices.row_count()));
        if !same {
            w.set_watch_rows(model(rows));
        }
        w.set_watch_nothing(s(match (any, self.settings.paired()) {
            _ if any && !filter.is_empty() && w.get_watch_rows().row_count() == 0 => "Nothing has that name",
            (true, _) => "",
            (false, true) if !self.is_online() => "The devices appear once Home Assistant is reached.",
            (false, true) => "No device that can report a change is shared with this PC yet.",
            (false, false) => "Connect to Home Assistant first.",
        }));
    }

    pub fn set_watched(&mut self, id: &str, choice: i32) {
        let when = match choice {
            1 => Some(When::Any),
            2 => Some(When::Active),
            3 => Some(When::Rest),
            _ => None,
        };
        match when {
            Some(x) => self.settings.watched.insert(id.to_string(), x),
            None => self.settings.watched.remove(id),
        };
        self.save();
        self.refresh();
    }
}

/// The columns and rows that fit on the screen at the chosen size. (With more, everything gets smaller.)
fn most(size: u32) -> (usize, usize) {
    let m = sys::monitor_for("").work;
    let k = sys::scale_at(m) * size as f32 / 100.0;
    let (w, h) = (m.w as f32 / k - 24.0, m.h as f32 / k - 24.0);
    let fits = |all: std::ops::RangeInclusive<usize>, ok: &dyn Fn(usize) -> bool| all.rev().find(|n| ok(*n)).unwrap_or(0);
    (fits(COLUMNS, &|n| panel::popup_size(n, 3).0 <= w).max(4), fits(ROWS, &|n| panel::popup_size(4, n).1 <= h).max(8))
}
