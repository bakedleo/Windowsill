//! Settings > Popup, where the popup is designed, Settings > Pins and Settings > Notifications.

use crate::app::assistant::SHORTCUT;
use crate::app::panel;
use crate::app::state::App;
use crate::app::theme::{self, Palette};
use crate::app::tiles::{kind_name, tap_words, Now, TileView};
use crate::app::ui::{image, q, s, UiAct};
use crate::app::{cards, sys, tray};
use crate::{DesignRow, DesignTile, IconTile, PinChoice, PinRow, SettingsWindow, WatchRow};
use slint::{Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use windowsill::core::button::{is_button, titled};
use windowsill::core::home::short_name;
use windowsill::core::pc::{self, OWN};
use windowsill::core::protocol::Device;
use windowsill::core::shortcut::{self, Shortcut};
use windowsill::core::tiles::{self, first_size, grid_step, Layout, Page, Size, Tile, COLUMNS, ROWS};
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

/// What the page asks for.
#[derive(Debug, Clone)]
pub enum Do {
    Grid {
        columns: bool,
        up: bool,
    },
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
    IconsFiltered,
    PickIcon(String),
    /// The shortcut of an icon beside the clock is about to be pressed, or no longer.
    Record(u32, bool),
    Pressed(u32, Shortcut),
    NoShortcut(u32),
}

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
    /// Pictures of tiles as they were drawn last, and of icons.
    drawn: RefCell<Pictures>,
    icons: RefCell<HashMap<String, Image>>,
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
    w.on_d_icons_filtered(move || d(Do::IconsFiltered));
    w.on_d_pick_icon(move |n| d(Do::PickIcon(n.into())));
    w.on_d_record(move |on| d(Do::Record(tray::MAIN, on)));
    w.on_d_clear_shortcut(move || d(Do::NoShortcut(tray::MAIN)));
    w.on_a_record(move |on| d(Do::Record(SHORTCUT, on)));
    w.on_a_clear_shortcut(move || d(Do::NoShortcut(SHORTCUT)));
    let keys = move |icon: u32| {
        if let Some(s) = pressed() {
            d(Do::Pressed(icon, s));
        }
    };
    w.on_d_key_down(move || keys(tray::MAIN));
    w.on_a_key_down(move || keys(SHORTCUT));
    w.on_pin_record(move |icon, on| d(Do::Record(icon as u32, on)));
    w.on_pin_clear_shortcut(move |icon| d(Do::NoShortcut(icon as u32)));
    w.on_pin_key_down(move |icon| keys(icon as u32));
    w.on_pins_filtered(|| q(UiAct::Refill));
    w.on_pin(|id, room, on| q(UiAct::Pin { id: id.into(), room, on }));
    w.on_unpin(|icon| q(UiAct::Unpin(icon as u32)));
    w.on_pin_click(|icon, acts| q(UiAct::PinClick(icon as u32, acts)));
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

    /// The tile of a device, or a new one.
    fn tile_for(&self, id: &str) -> Option<Tile> {
        if let Some(t) = self.settings.popup.tile(id) {
            return Some(t.clone());
        }
        let d = self.device(id)?;
        let icon = Some(cards::device_icon(&d).to_string());
        Some(Tile { device: id.into(), size: first_size(&d), name: d.name, icon, ..Default::default() })
    }

    pub fn on_design(&mut self, w: &SettingsWindow, what: Do) {
        let page = self.design.page;
        let chosen = self.design.chosen.clone();
        match what {
            Do::Grid { columns, up } => {
                let (most_columns, most_rows) = most();
                self.design("grid", |l| {
                    let (c, r) = (l.columns, l.rows);
                    if columns {
                        l.set_grid(grid_step(c, up, &COLUMNS, most_columns), r);
                    } else {
                        l.set_grid(c, grid_step(r, up, &ROWS, most_rows));
                    }
                });
            }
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
            Do::PickUp(id) => {
                if let Some(t) = self.tile_for(&id) {
                    let (cw, ch) = t.size.cells();
                    let p = self.picture(w, &self.tile_view(&t));
                    w.set_d_held(p);
                    w.set_d_held_w(cw as i32);
                    w.set_d_held_h(ch as i32);
                }
                return;
            }
            Do::Drop(id, c, r) => {
                if let Some(t) = self.tile_for(&id) {
                    if c < 0 || r < 0 {
                        let mut to = page;
                        self.design("", |l| to = l.settle(t, page, None));
                        self.design.page = to;
                    } else {
                        self.design("", |l| l.put(t, page, (c as usize, r as usize)));
                    }
                    self.design.chosen = id;
                }
            }
            Do::TakeOff(id) => {
                self.design("", |l| drop(l.remove(&id)));
                self.design.chosen.clear();
            }
            Do::Nudge(x, y) => {
                if let Some(t) = self.settings.popup.tile(&chosen).cloned() {
                    let to = (t.col.saturating_add_signed(x as isize), t.row.saturating_add_signed(y as isize));
                    if self.settings.popup.within(t.size, to) != (t.col, t.row) {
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
                if let Some(size) = self.device(&chosen).and_then(|d| tiles::sizes(&d, self.settings.popup.columns).get(i.max(0) as usize).copied()) {
                    self.design("", |l| l.resize(&chosen, size));
                    // (a full page may have passed it on)
                    self.design.page = self.settings.popup.page_of(&chosen).unwrap_or(page);
                }
            }
            Do::SetAsks(on) => self.change_tile("", |t| t.at_once = !on),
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
                } else if let Some(s) = self.shortcut_mut(icon) {
                    let old = std::mem::replace(s, new.clone());
                    if self.set_shortcuts().contains(&icon) {
                        self.design.note = (icon, format!("{new} is taken by Windows or another program"));
                        self.shortcut_mut(icon).into_iter().for_each(|s| *s = old.clone());
                        self.set_shortcuts();
                    } else {
                        self.save();
                    }
                }
            }
            Do::Pressed(..) => {}
            Do::NoShortcut(icon) => {
                self.shortcut_mut(icon).into_iter().for_each(|s| s.clear());
                self.design.note = Default::default();
                self.set_shortcuts();
                self.save();
            }
        }
        self.refresh();
    }

    /// Puts a new tile on the page that is shown, and chooses it.
    pub(super) fn place_tile(&mut self, t: Tile) {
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
            l.remove(id);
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
        use slint::ComponentHandle;
        let scale = (w.get_d_zoom() * w.window().scale_factor()).clamp(0.2, 4.0);
        let (pal, online) = (crate::app::look::popup(&theme::palette()), self.is_online());
        let mut drawn = self.design.drawn.borrow_mut();
        // (where it stands does not change how it looks)
        let t = TileView { at: (0, 0), ..t.clone() };
        if let Some((_, _, _, _, i)) = drawn.get(&t.id).filter(|d| d.0 == t && d.1 == online && d.2 == pal && d.3 == scale.to_bits()) {
            return i.clone();
        }
        let (pw, ph, px) = panel::picture(&t, &Now { online, ran: None, art: &[], ages: &[], lamp: None, mates: &[], song: None }, &pal, scale);
        let bytes: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
        let i = Image::from_rgba8_premultiplied(slint::SharedPixelBuffer::clone_from_slice(&bytes, pw as u32, ph as u32));
        drawn.insert(t.id.clone(), (t, online, pal, scale.to_bits(), i.clone()));
        i
    }

    /// Devices by room, this PC first.
    pub(super) fn by_room(&self) -> Vec<(String, Vec<(String, Device)>)> {
        let mut seen = std::collections::HashSet::new();
        let mut out = vec![("This PC".to_string(), OWN.iter().filter_map(|id| Some((id.to_string(), self.device(id)?))).collect())];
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
        let mut rows = vec![];
        let mut all = self.by_room();
        all.insert(0, self.own_buttons());
        for (room, devices) in all {
            let own = room == "This PC";
            let mut list: Vec<DesignRow> = vec![];
            for (id, d) in devices.iter().filter(|(_, d)| matches(&filter, &format!("{room} {} {}", d.name, kind_name(d)))) {
                let place = popup.page_of(id).map(|p| match popup.pages[p].name.as_str() {
                    "" => format!("Page {}", p + 1),
                    name => name.to_string(),
                });
                let icon = if own { d.icon.clone().unwrap_or_default() } else { cards::device_icon(d).to_string() };
                list.push(DesignRow {
                    header: false,
                    id: s(id),
                    name: s(short_name(&d.name, &room)),
                    kind: s(kind_name(d)),
                    icon: self.icon_image(&icon),
                    place: s(&place.unwrap_or_default()),
                });
            }
            if !list.is_empty() {
                rows.push(DesignRow { header: true, id: s(""), name: s(&room), kind: s(""), icon: Image::default(), place: s("") });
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
            rows.push(DesignRow { header: true, id: s(""), name: s(why), kind: s(""), icon: Image::default(), place: s("") });
        }
        renew(w.get_d_rows(), rows, |m| w.set_d_rows(m));
        w.set_d_nothing(s("Nothing has that name"));
        // the popup
        w.set_d_columns(popup.columns as i32);
        w.set_d_lines(popup.rows as i32);
        w.set_d_ask(self.assistant().0);
        w.set_d_bar(self.settings.assistant.bar as i32);
        w.set_d_page(page as i32);
        let names: Vec<SharedString> = (0..popup.pages.len()).map(|i| s(&self.page_title(i))).collect();
        renew(w.get_d_pages(), names, |m| w.set_d_pages(m));
        w.set_d_title(s(&self.page_title(page)));
        if w.get_d_page_name() != popup.pages[page].name.as_str() {
            w.set_d_page_name(s(&popup.pages[page].name));
        }
        let tiles: Vec<DesignTile> = popup.pages[page]
            .tiles
            .iter()
            .map(|t| {
                let (cw, ch) = t.size.cells();
                DesignTile { id: s(&t.device), picture: self.picture(w, &self.tile_view(t)), col: t.col as i32, row: t.row as i32, w: cw as i32, h: ch as i32 }
            })
            .collect();
        renew(w.get_d_tiles(), tiles, |m| w.set_d_tiles(m));
        w.set_d_can_undo(!self.design.undo.is_empty());
        w.set_d_can_redo(!self.design.redo.is_empty());
        // the chosen tile
        if let Some(t) = popup.tile(&self.design.chosen) {
            let d = self.device(&t.device);
            if w.get_d_tile_name() != t.own_name.as_str() {
                w.set_d_tile_name(s(&t.own_name));
            }
            w.set_d_tile_usual(s(&t.name));
            w.set_d_tile_icon(self.icon_image(&self.tile_view(t).icon));
            let sizes = d.as_ref().map(|d| tiles::sizes(d, popup.columns)).unwrap_or_default();
            let names = sizes.iter().map(|z| {
                s(match z {
                    Size::Small => "Small",
                    Size::Wide => "Wide",
                    Size::Tall => "Tall",
                    Size::Large => "Large",
                    Size::Banner => "Widest",
                })
            });
            renew(w.get_d_sizes(), names.collect(), |m| w.set_d_sizes(m));
            w.set_d_size_index(sizes.iter().position(|z| *z == t.size).map_or(-1, |i| i as i32));
            let own = is_button(&t.device);
            w.set_d_is_button(own);
            let risk = if own { self.button_risk(&t.device).map(|r| r.0) } else { d.as_ref().and_then(risk::risk) };
            w.set_d_risk(s(&titled(risk.unwrap_or(""))));
            w.set_d_asks(!t.at_once);
        }
        w.set_d_chosen(s(&self.design.chosen));
        self.fill_editor(w);
        w.set_d_shortcut(s(&self.settings.shortcut));
        w.set_d_recording(self.design.recording == tray::MAIN);
        w.set_d_shortcut_note(s(self.note_for(tray::MAIN)));
    }

    pub(super) fn note_for(&self, icon: u32) -> &str {
        if self.design.note.0 == icon {
            &self.design.note.1
        } else {
            ""
        }
    }

    /// Which other icon has this shortcut.
    fn who_has(&self, icon: u32, shortcut: &str) -> Option<String> {
        if icon != tray::MAIN && self.settings.shortcut == shortcut {
            return Some("the popup".into());
        }
        self.settings.pins.iter().find(|p| p.id != icon && p.shortcut == shortcut).map(|p| p.name.clone())
    }

    // ---------------------------------------------------------------- pins

    pub fn fill_pins(&self, w: &SettingsWindow) {
        let pinned = self.settings.pins.iter().map(|p| {
            let device = (!p.device.is_empty()).then(|| self.device(&p.device)).flatten();
            let shared = device.is_some() || self.home.room(&p.room).is_some();
            let sub = match &device {
                _ if !shared && self.is_online() => "No longer shared with this PC".to_string(),
                Some(d) => match self.room_of(&p.device) {
                    Some(room) => format!("{}, {room}", kind_name(d)),
                    None => kind_name(d).into(),
                },
                None if p.device.is_empty() => "Room".into(),
                None => "Device".into(),
            };
            let icon = match &device {
                Some(d) => self.icon_of(&p.device, d),
                None => glyph::known(p.icon.as_deref(), if p.device.is_empty() { tray::DEFAULT_ROOM } else { "gesture-tap" }).to_string(),
            };
            PinRow {
                id: p.id as i32,
                name: s(&device.as_ref().map_or(p.name.clone(), |d| self.name_of(&p.device, d))),
                sub: s(&sub),
                icon: self.icon_image(&icon),
                acts: s(device.as_ref().and_then(tap_words).unwrap_or("")),
                click: p.click_acts as i32,
                shortcut: s(&p.shortcut),
                recording: self.design.recording == p.id,
                note: s(self.note_for(p.id)),
            }
        });
        renew(w.get_pins(), pinned.collect(), |m| w.set_pins(m));
        let filter = w.get_pin_filter().to_string();
        let mut rows = vec![];
        let mut all: Vec<_> = self.by_room().into_iter().enumerate().collect();
        all.rotate_left(1);
        all.push((usize::MAX, self.own_buttons()));
        for (i, (room, devices)) in all {
            let own = i == 0 || i == usize::MAX;
            let row = |id: &str, name: &str, kind: &str, icon: &str, room: bool, pinned: bool| PinChoice {
                header: false,
                id: s(id),
                name: s(name),
                kind: s(kind),
                icon: self.icon_image(icon),
                room,
                pinned,
            };
            let mut list = vec![];
            if let Some(r) = (!own).then(|| &self.home.rooms[i - 1]).filter(|r| matches(&filter, &format!("{} room", r.name))) {
                let icon = glyph::known(r.icon.as_deref(), tray::DEFAULT_ROOM);
                list.push(row(&r.id, "The Whole Room", "All its devices behind one icon", icon, true, self.settings.is_pinned(&r.id)));
            }
            for (id, d) in devices.iter().filter(|(_, d)| matches(&filter, &format!("{room} {} {}", d.name, kind_name(d)))) {
                list.push(row(id, short_name(&d.name, &room), kind_name(d), &self.icon_of(id, d), false, self.settings.is_device_pinned(id)));
            }
            if !list.is_empty() {
                rows.push(PinChoice { header: true, name: s(&room), ..Default::default() });
                rows.extend(list);
            }
        }
        renew(w.get_pin_choices(), rows, |m| w.set_pin_choices(m));
        w.set_pin_nothing(s(match (self.settings.paired(), self.home.rooms.is_empty()) {
            (false, _) => "Connect to Home Assistant first.",
            (true, true) if self.is_online() => "In Home Assistant, open Settings > Devices & services > Windowsill and choose Share a room.",
            (true, true) => "The rooms appear once Home Assistant is reached.",
            _ if w.get_pin_choices().row_count() == 0 => "Nothing has that name",
            _ => "",
        }));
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

/// The columns and rows that fit on the screen at full size. (With more, everything gets smaller.)
fn most() -> (usize, usize) {
    let m = sys::monitor_for("").work;
    let k = sys::scale_at(m);
    let (w, h) = (m.w as f32 / k - 24.0, m.h as f32 / k - 24.0);
    let fits = |all: std::ops::RangeInclusive<usize>, ok: &dyn Fn(usize) -> bool| all.rev().find(|n| ok(*n)).unwrap_or(0);
    (fits(COLUMNS, &|n| panel::popup_size(n, 3).0 <= w).max(4), fits(ROWS, &|n| panel::popup_size(4, n).1 <= h).max(8))
}
