//! The panel beside a tray icon: the tiles, one of their devices, or a room that is pinned.
//!
//! What it shows is laid out as a list of `El`ements; painting, clicking and the keyboard all work from
//! that one list. A click leaves here as an `Act`.

use crate::app::cards;
use crate::app::gdi::{fill, Buffer};
use crate::app::paint::G;
use crate::app::pictures::{Art, SIDE};
use crate::app::sys::{mono_ms, wide};
use crate::app::text::{self, colorref, font, measure, Align, Font};
use crate::app::theme::{self, Palette};
use crate::app::tiles::{cell_at, Choice, Now, TileView};
use crate::app::ui_queue::{push, Cmd};
use std::cell::RefCell;
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windowsill::core::appearance::mix;
use windowsill::core::glyph;
use windowsill::core::place::{flyout_rect, Rect};
use windowsill::core::protocol::{Action, Device};
use windowsill::core::tiles;

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    PinRoom(String),
    /// The page of a device.
    Open { device: String },
    Back,
    /// Changing the tiles, and the end of it.
    Edit,
    Done,
    /// The list to add from.
    Add,
    /// On the popup or not.
    Toggle { device: String },
    Remove { device: String },
    Resize { device: String },
    /// A tile to drag by.
    Grab { device: String },
    /// A dragged tile's new place in the order, and the end of dragging.
    Move { device: String, to: usize },
    Dropped,
    /// Typed in the list to add from. Backspace: '\u{8}'.
    Type(char),
    /// The popup was dragged to here, and stays.
    Moved(i32, i32),
    AllOff(String),
    Do { device: String, action: Action },
    /// A slider: brightness, speed, volume, ...; `done` when it is let go.
    Slide { device: String, level: u8, done: bool },
    /// Minus or plus beside a temperature or a number.
    Step { device: String, which: Which, up: bool },
    /// Opens the list of modes.
    Choose { device: String },
    /// "Unlock": asks first.
    Ask { device: String },
    NotNow,
    Update,
    Settings,
    /// "Connect": Settings, at the connection.
    Connect,
    TryAgain,
    Quit,
    /// Escape, or a click elsewhere.
    Close,
}

/// Which of a thermostat's temperatures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Which {
    Target,
    Low,
    High,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoomRow {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub sub: String,
    pub lit: bool,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum View {
    /// Not paired yet.
    Welcome,
    Grid { tiles: Vec<TileView>, edit: bool, home: String },
    Page { id: String, name: String, device: Device },
    Add { groups: Vec<(String, Vec<Choice>)>, filter: String },
    /// A room with an icon of its own.
    Room { row: RoomRow, devices: Vec<(String, Device)> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Light {
    Ok,
    Busy,
    Bad,
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub view: View,
    pub online: bool,
    pub light: Light,
    pub status: String,
    /// Something that went wrong with the last click.
    pub note: Option<String>,
    /// A newer version to change to.
    pub update: Option<String>,
    /// The lock whose "Unlock" waits for a yes.
    pub ask: Option<String>,
    /// The scene or button that was just pressed.
    pub ran: Option<String>,
    /// Covers of what the media players play.
    pub art: Vec<(String, Arc<Art>)>,
}

pub const AMBER: u32 = 0xffd76a;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zone {
    Head,
    Body,
    Foot,
}

#[derive(Debug, Clone)]
pub enum Draw {
    Text { text: String, font: Font, color: u32, align: Align },
    Box { color: u32, border: Option<u32>, radius: f32, hot: Option<u32> },
    Icon { name: String, color: u32, size: i32 },
    Dot { color: u32 },
    Switch { on: bool, enabled: bool },
    /// `low`: its level at the left end.
    Slider { level: u8, low: u8 },
    /// A slider from bottom to top.
    Tall { level: u8, low: u8, back: u32, fill: u32, radius: f32 },
    Picture(Arc<Art>),
    Swatch { color: u32, chosen: bool },
}

pub struct El {
    zone: Zone,
    pub r: RECT,
    draw: Draw,
    pub act: Option<Act>,
    /// The number of the tile it is part of.
    tile: Option<usize>,
}

struct Plan {
    els: Vec<El>,
    w: i32,
    head: i32,
    body: i32,
    foot: i32,
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// The same button, whatever its level or direction is at the moment.
fn same(a: &Act, b: &Act) -> bool {
    match (a, b) {
        (Act::Slide { device: a, .. }, Act::Slide { device: b, .. }) => a == b,
        (Act::Do { device: a, action: Action::On | Action::Off }, Act::Do { device: b, action: Action::On | Action::Off }) => a == b,
        (Act::Do { device: a, action: Action::Press("play" | "pause") }, Act::Do { device: b, action: Action::Press("play" | "pause") }) => a == b,
        (Act::Do { device: a, action: Action::Mute(_) }, Act::Do { device: b, action: Action::Mute(_) }) => a == b,
        _ => a == b,
    }
}

pub const W: f32 = 362.0;

/// Adds elements with positions in unscaled pixels.
pub struct Maker {
    pub els: Vec<El>,
    pub s: f32,
    zone: Zone,
    pub tile: Option<usize>,
    /// Left edge and width of the controls of a device.
    pub at: (f32, f32),
}

impl Maker {
    pub fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    pub fn put(&mut self, x: f32, y: f32, w: f32, h: f32, draw: Draw, act: Option<Act>) {
        let r = RECT { left: self.px(x), top: self.px(y), right: self.px(x + w), bottom: self.px(y + h) };
        self.els.push(El { zone: self.zone, r, draw, act, tile: self.tile });
    }
    pub fn text(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, size: f32, weight: u16, color: u32) {
        let font = font(size, weight, self.s);
        self.put(x, y, w, h, Draw::Text { text: text.into(), font, color, align: Align::Left }, None);
    }
    /// A button with an icon in the top bar.
    fn tool(&mut self, p: &Palette, x: f32, icon: &str, act: Act) {
        self.put(x, 11.0, 36.0, 34.0, Draw::Box { color: p.bg, border: None, radius: 8.0, hot: Some(p.hover) }, Some(act));
        self.icon(x, 11.0, 36.0, 34.0, icon, 20.0, p.text);
    }
    pub fn icon(&mut self, x: f32, y: f32, w: f32, h: f32, name: &str, size: f32, color: u32) {
        let size = self.px(size);
        self.put(x, y, w, h, Draw::Icon { name: name.into(), color, size }, None);
    }
}

fn plan(state: &State, s: f32, p: &Palette, floats: bool) -> Plan {
    let mut m = Maker { els: vec![], s, zone: Zone::Head, tile: None, at: (60.0, W - 84.0) };
    let border = mix(p.line, p.text, 0.04);
    let card = Draw::Box { color: p.card, border: Some(p.line), radius: 7.0, hot: None };
    let quiet = |hot: u32| Draw::Box { color: p.bg, border: None, radius: 6.0, hot: Some(hot) };
    let tint = |lit: bool| if !lit { mix(p.card, p.accent, 0.14) } else if p.dark { 0x5a4714 } else { 0xffe49a };
    let on_tint = |lit: bool| if !lit { p.accent } else if p.dark { AMBER } else { 0x173c85 };
    let status_color = match state.light {
        Light::Ok => p.ok,
        Light::Busy => p.warn,
        Light::Bad => p.err,
    };

    let head;
    match &state.view {
        View::Room { row, .. } => {
            let x = 16.0;
            m.put(x, 12.0, 36.0, 36.0, Draw::Box { color: tint(row.lit), border: None, radius: 8.0, hot: None }, None);
            m.icon(x, 12.0, 36.0, 36.0, &row.icon, 22.0, on_tint(row.lit));
            let can_off = state.online && row.lit;
            let edge = if floats { W - 40.0 } else { W };
            let right = if can_off { edge - 100.0 } else { edge - 16.0 };
            m.text(x + 48.0, 10.0, right - x - 52.0, 22.0, &row.name, 17.0, 700, p.text);
            if state.online {
                m.text(x + 48.0, 31.0, right - x - 52.0, 18.0, &row.sub, 12.0, 400, p.text_dim);
            } else {
                m.put(x + 48.0, 36.0, 8.0, 8.0, Draw::Dot { color: status_color }, None);
                m.text(x + 61.0, 31.0, right - x - 65.0, 18.0, &state.status, 12.0, 400, p.text_dim);
            }
            if can_off {
                m.put(edge - 90.0, 12.0, 74.0, 36.0, Draw::Box { color: p.card, border: Some(border), radius: 6.0, hot: Some(p.card_hover) }, Some(Act::AllOff(row.id.clone())));
                let f = font(13.0, 600, s);
                m.put(edge - 90.0, 12.0, 74.0, 36.0, Draw::Text { text: "All off".into(), font: f, color: p.text, align: Align::Center }, None);
            }
            if floats {
                m.tool(p, W - 44.0, "close", Act::Close);
            }
            head = 58.0;
        }
        View::Page { id, name, device } => {
            m.tool(p, 8.0, "arrow-left", Act::Back);
            let power = cards::switch(device).filter(|_| device.available && state.online);
            let mut right = W - 14.0;
            if floats {
                m.tool(p, W - 44.0, "close", Act::Close);
                right -= 36.0;
            }
            if let Some(on) = power {
                right -= 52.0;
                m.put(right, 10.0, 52.0, 36.0, Draw::Switch { on, enabled: true }, Some(Act::Do { device: id.clone(), action: if on { Action::Off } else { Action::On } }));
            }
            m.text(50.0, 8.0, right - 58.0, 22.0, name, 15.0, 600, p.text);
            m.text(50.0, 29.0, right - 58.0, 18.0, &cards::sub(device), 12.0, 400, p.text_dim);
            head = 56.0;
        }
        View::Add { filter, .. } => {
            m.tool(p, 8.0, "arrow-left", Act::Back);
            m.text(50.0, 10.0, W - 110.0, 36.0, "Add controls", 15.0, 600, p.text);
            if floats {
                m.tool(p, W - 44.0, "close", Act::Close);
            }
            m.put(14.0, 52.0, W - 28.0, 36.0, Draw::Box { color: p.card, border: Some(border), radius: 9.0, hot: None }, None);
            m.icon(20.0, 52.0, 30.0, 36.0, "magnify", 18.0, p.text_dim);
            let (text, color) = if filter.is_empty() { ("Type to search", p.text_dim) } else { (filter.as_str(), p.text) };
            m.text(52.0, 52.0, W - 80.0, 36.0, text, 13.0, 400, color);
            if !filter.is_empty() {
                let x = 52.0 + measure(filter, font(13.0, 400, s)) as f32 / s + 1.0;
                m.put(x.min(W - 26.0), 61.0, 1.5, 18.0, Draw::Box { color: p.accent, border: None, radius: 0.0, hot: None }, None);
            }
            head = 96.0;
        }
        View::Grid { edit: true, .. } => {
            m.text(18.0, 10.0, 130.0, 36.0, "Edit controls", 15.0, 600, p.text);
            m.button(p, W - 170.0, 11.0, 74.0, 34.0, "Add", cards::Face::Usual, 8.0, Act::Add);
            m.button(p, W - 88.0, 11.0, 74.0, 34.0, "Done", cards::Face::Chosen, 8.0, Act::Done);
            head = 54.0;
        }
        view => {
            m.put(17.0, 24.0, 9.0, 9.0, Draw::Dot { color: status_color }, None);
            let mut tools = vec![("cog-outline", Act::Settings), if floats { ("close", Act::Close) } else { ("power", Act::Quit) }];
            let mut title = state.status.as_str();
            if let View::Grid { tiles, home, .. } = view {
                if !tiles.is_empty() {
                    tools.insert(0, ("pencil-outline", Act::Edit));
                }
                if state.light == Light::Ok {
                    title = home;
                } else {
                    tools.insert(0, ("refresh", Act::TryAgain));
                }
            }
            let left = W - 8.0 - 38.0 * tools.len() as f32;
            let (size, weight) = if state.light == Light::Ok { (15.0, 600) } else { (12.0, 400) };
            m.text(34.0, 10.0, left - 38.0, 36.0, title, size, weight, p.text);
            for (i, (icon, act)) in tools.into_iter().enumerate() {
                m.tool(p, left + i as f32 * 38.0, icon, act);
            }
            head = 54.0;
        }
    }

    m.zone = Zone::Body;
    let mut y = 0.0;
    match &state.view {
        View::Welcome => {
            m.put(12.0, y, W - 24.0, 112.0, card.clone(), None);
            m.text(26.0, y + 10.0, W - 52.0, 22.0, "Connect to Home Assistant", 15.0, 600, p.text);
            m.text(26.0, y + 32.0, W - 52.0, 18.0, "Then you can add your devices here.", 13.0, 400, p.text_dim);
            m.put(26.0, y + 62.0, 104.0, 36.0, Draw::Box { color: p.accent, border: None, radius: 6.0, hot: Some(mix(p.accent, p.text, 0.12)) }, Some(Act::Connect));
            let f = font(13.0, 600, s);
            m.put(26.0, y + 62.0, 104.0, 36.0, Draw::Text { text: "Connect".into(), font: f, color: p.on_accent, align: Align::Center }, None);
            y += 124.0;
        }
        View::Grid { tiles, .. } if tiles.is_empty() => {
            m.put(14.0, y + 4.0, W - 28.0, 128.0, Draw::Box { color: p.card, border: Some(p.line), radius: 18.0, hot: None }, None);
            m.text(30.0, y + 18.0, W - 60.0, 22.0, "Add your first devices", 15.0, 600, p.text);
            m.text(30.0, y + 41.0, W - 60.0, 18.0, "Lights, fans, music and more, right here.", 13.0, 400, p.text_dim);
            m.button(p, 30.0, y + 76.0, 104.0, 38.0, "Add", cards::Face::Chosen, 9.0, Act::Add);
            y += 146.0;
        }
        View::Grid { tiles, edit, .. } => {
            let now = Now { online: state.online, edit: *edit, ran: state.ran.as_deref(), art: &state.art };
            y = m.grid(p, &now, tiles);
            if *edit {
                m.text(18.0, y - 4.0, W - 36.0, 20.0, "Drag to move. The arrows change the size.", 12.0, 400, p.text_dim);
                y += 24.0;
            }
        }
        View::Page { id, device, .. } => {
            let now = Now { online: state.online, edit: false, ran: state.ran.as_deref(), art: &state.art };
            let room = cards::Room { name: "", online: state.online, ask: state.ask.as_deref(), ran: None, art: &state.art };
            y = m.page(p, &now, &room, id, device);
        }
        View::Add { groups, filter } => y = m.choices(p, state.online, groups, filter),
        View::Room { row, devices, .. } => {
            let room = cards::Room {
                name: &row.name,
                online: state.online,
                ask: state.ask.as_deref(),
                ran: state.ran.as_deref(),
                art: &state.art,
            };
            y = m.devices(p, &room, devices, y);
            if devices.is_empty() {
                m.text(16.0, y, W - 32.0, 30.0, if state.online { "There are no devices in this room." } else { "The devices appear once Home Assistant is reached." }, 13.0, 400, p.text_dim);
                y += 36.0;
            }
            y += 6.0;
        }
    }
    let body = y;

    m.zone = Zone::Foot;
    let mut foot = 0.0;
    if let Some(n) = &state.note {
        m.icon(16.0, 5.0, 18.0, 22.0, "alert-circle-outline", 17.0, p.err);
        m.text(40.0, 5.0, W - 56.0, 22.0, n, 12.0, 400, p.err);
        foot += 34.0;
    }
    if let Some(v) = &state.update {
        m.button(p, 12.0, 2.0 + foot, W - 24.0, 36.0, &format!("Update to {v}"), cards::Face::Chosen, 6.0, Act::Update);
        foot += 46.0;
    }
    if let View::Room { row, .. } = &state.view {
        let line = Draw::Box { color: p.line, border: None, radius: 0.0, hot: None };
        m.put(0.0, foot, W, 1.0, line, None);
        // everything a menu would have is here
        let (icon, label) = if row.pinned { ("pin-off-outline", "Unpin") } else { ("pin-outline", "Pin") };
        let mut buttons = vec![(icon, label, Act::PinRoom(row.id.clone())), ("cog-outline", "Settings", Act::Settings)];
        if state.light != Light::Ok {
            buttons.insert(0, ("refresh", "Try again", Act::TryAgain));
        }
        let w = (W - 16.0) / buttons.len() as f32;
        for (i, (icon, label, act)) in buttons.into_iter().enumerate() {
            let x = 8.0 + i as f32 * w;
            m.put(x + 2.0, foot + 6.0, w - 4.0, 36.0, quiet(p.hover), Some(act));
            let f = font(13.0, 400, s);
            let tw = measure(label, f) as f32 / s;
            let left = x + (w - tw - 24.0) / 2.0;
            m.icon(left, foot + 6.0, 18.0, 36.0, icon, 18.0, p.text);
            m.text(left + 24.0, foot + 6.0, tw + 6.0, 36.0, label, 13.0, 400, p.text);
        }
        foot += 48.0;
    }
    let (w, head, body, foot) = (m.px(W), m.px(head), m.px(body), m.px(foot));
    Plan { els: m.els, w, head, body, foot }
}

struct Panel {
    hwnd: HWND,
    state: State,
    pal: Palette,
    s: f32,
    /// The tray icon it belongs to, and where that is.
    icon: u32,
    anchor: Rect,
    plan: Plan,
    /// Height of the window.
    h: i32,
    scroll: i32,
    hover: Option<Act>,
    pressed: Option<Act>,
    /// Only shown once the keyboard is used.
    focus: Option<Act>,
    hidden_at: u64,
    /// Dragged away from its icon: it stays at this place until it is closed.
    at: Option<(i32, i32)>,
    /// The popup itself is being dragged: from where on the screen, where it was then, and whether it moved yet.
    moving: Option<(POINT, (i32, i32), bool)>,
    /// A tile that is being dragged.
    drag: Option<Drag>,
}

struct Drag {
    device: String,
    /// The mouse at the start, on the tile, and now, in the window.
    on: (i32, i32),
    start: (i32, i32),
    now: (i32, i32),
    moved: bool,
    /// The place in the order that was asked for last.
    to: Option<usize>,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

impl Panel {
    /// Where an element is in the window.
    fn spot(&self, e: &El) -> RECT {
        let dy = match e.zone {
            Zone::Head => 0,
            Zone::Body => self.plan.head - self.scroll,
            Zone::Foot => self.h - self.plan.foot,
        };
        let mut r = RECT { top: e.r.top + dy, bottom: e.r.bottom + dy, ..e.r };
        // (a tile that is held follows the mouse)
        if let Some((_, by)) = self.held().filter(|h| e.tile == Some(h.0)) {
            (r.left, r.right, r.top, r.bottom) = (r.left + by.0, r.right + by.0, r.top + by.1, r.bottom + by.1);
        }
        r
    }

    /// Number of the tile that is dragged, and how far it is from its place.
    fn held(&self) -> Option<(usize, (i32, i32))> {
        let d = self.drag.as_ref().filter(|d| d.moved)?;
        let View::Grid { tiles, .. } = &self.state.view else { return None };
        let i = tiles.iter().position(|t| t.id == d.device)?;
        let e = self.plan.els.iter().find(|e| e.tile == Some(i))?;
        let top = e.r.top + self.plan.head - self.scroll;
        Some((i, (d.now.0 - d.on.0 - e.r.left, d.now.1 - d.on.1 - top)))
    }

    /// The place in the order for a tile that is dragged, when it is a new one.
    fn wanted(&mut self) -> Option<Act> {
        let (i, by) = self.held()?;
        let View::Grid { tiles: all, .. } = &self.state.view else { return None };
        let e = self.plan.els.iter().find(|e| e.tile == Some(i))?;
        let middle = ((e.r.left + e.r.right) / 2 + by.0, (e.r.top + e.r.bottom) / 2 + by.1);
        let sizes: Vec<tiles::Size> = all.iter().map(|t| t.size).collect();
        let to = tiles::nearest(&sizes, i, cell_at(middle.0 as f32 / self.s, middle.1 as f32 / self.s));
        let device = all[i].id.clone();
        let d = self.drag.as_mut()?;
        if to == i || d.to == Some(to) {
            return None;
        }
        d.to = Some(to);
        Some(Act::Move { device, to })
    }

    fn view_height(&self) -> i32 {
        self.h - self.plan.head - self.plan.foot
    }

    fn max_scroll(&self) -> i32 {
        (self.plan.body - self.view_height()).max(0)
    }

    fn hit(&self, x: i32, y: i32) -> Option<&El> {
        let in_body = y >= self.plan.head && y < self.h - self.plan.foot;
        self.plan.els.iter().rev().find(|e| e.act.is_some() && (e.zone != Zone::Body || in_body) && inside(&self.spot(e), x, y))
    }

    fn find(&self, act: &Act) -> Option<&El> {
        self.plan.els.iter().find(|e| e.act.as_ref().is_some_and(|a| same(a, act)))
    }

    /// The level the slider of `act` has at a place in the window.
    fn level_at(&self, act: &Act, x: i32, y: i32) -> Option<u8> {
        let e = self.find(act)?;
        if let Draw::Tall { low, .. } = e.draw {
            let r = self.spot(e);
            return Some(((r.bottom - y) as f32 / (r.bottom - r.top) as f32 * 100.0).round().clamp(low as f32, 100.0) as u8);
        }
        let Draw::Slider { low, .. } = e.draw else { return None };
        let (r, low) = (e.r, low as f32);
        let k = (8.0 * self.s) as i32;
        let (l, w) = (r.left + k, r.right - r.left - 2 * k);
        Some((low + (x - l) as f32 / w as f32 * (100.0 - low)).round().clamp(low, 100.0) as u8)
    }

    fn paint(&self, dc: HDC) {
        let p = &self.pal;
        let s = self.s;
        fill(dc, rect(0, 0, self.plan.w, self.h), colorref(p.bg));
        let is = |x: &Option<Act>, e: &El| matches!((x, &e.act), (Some(a), Some(b)) if same(a, b));
        for zone in [Zone::Body, Zone::Head, Zone::Foot] {
            // GDI+ and GDI do not agree on the clip region: text of the body may have gone past it
            if zone == Zone::Head {
                unsafe {
                    SelectClipRgn(dc, None);
                }
                fill(dc, rect(0, 0, self.plan.w, self.plan.head), colorref(p.bg));
                fill(dc, rect(0, self.h - self.plan.foot, self.plan.w, self.plan.foot), colorref(p.bg));
            }
            unsafe {
                let clip = match zone {
                    Zone::Body => CreateRectRgn(0, self.plan.head, self.plan.w, self.h - self.plan.foot),
                    _ => CreateRectRgn(0, 0, self.plan.w, self.h),
                };
                SelectClipRgn(dc, clip);
                let _ = DeleteObject(clip);
            }
            let g = G::new(dc);
            // (what is dragged is above everything else)
            let held = self.held().map(|h| h.0);
            let (above, below): (Vec<&El>, Vec<&El>) = self.plan.els.iter().filter(|e| e.zone == zone).partition(|e| held.is_some() && e.tile == held);
            for e in below.into_iter().chain(above) {
                let r = self.spot(e);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let (cx, cy) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0);
                let hot = is(&self.hover, e) && (self.pressed.is_none() || is(&self.pressed, e));
                match &e.draw {
                    Draw::Text { text, font, color, align } => text::draw(dc, r, text, *font, *color, *align),
                    Draw::Box { color, border, radius, hot: hot_color } => {
                        let c = match hot_color {
                            Some(c) if hot && is(&self.pressed, e) => mix(*c, p.pressed, 0.6),
                            Some(c) if hot => *c,
                            _ => *color,
                        };
                        g.round_rect(r.left, r.top, w, h.max(1), radius * s, c, 255);
                        if let Some(b) = border {
                            g.round_outline(r.left, r.top, w, h, radius * s, *b, s.max(1.0).floor());
                        }
                    }
                    Draw::Icon { name, color, size } => {
                        let px = glyph::premultiplied(name, *size as u32, 1.0, *color);
                        g.image(&px, *size, *size, r.left + (w - size) / 2, r.top + (h - size) / 2);
                    }
                    Draw::Dot { color } => g.circle(cx, cy, w as f32 / 2.0, *color),
                    Draw::Switch { on, enabled } => {
                        let (tw, th) = ((42.0 * s).round() as i32, (22.0 * s).round() as i32);
                        let (x, y) = (r.right - tw, r.top + (h - th) / 2);
                        let k = if hot { 8.0 * s } else { 7.0 * s };
                        if *on && *enabled {
                            g.round_rect(x, y, tw, th, th as f32 / 2.0, if hot { mix(p.accent, p.text, 0.1) } else { p.accent }, 255);
                            g.circle((x + tw) as f32 - 11.0 * s, y as f32 + th as f32 / 2.0, k, p.on_accent);
                        } else {
                            let c = if *enabled { p.text_dim } else { mix(p.card, p.text_faint, 0.5) };
                            if hot {
                                g.round_rect(x, y, tw, th, th as f32 / 2.0, p.hover, 255);
                            }
                            g.round_outline(x, y, tw, th, th as f32 / 2.0, c, s.max(1.0));
                            let kx = if *on { (x + tw) as f32 - 11.0 * s } else { x as f32 + 11.0 * s };
                            g.circle(kx, y as f32 + th as f32 / 2.0, k, c);
                        }
                    }
                    Draw::Picture(art) => g.image_in(&art.px, SIDE as i32, r.left, r.top, w, h),
                    Draw::Slider { level, low } => {
                        let k = 8.0 * s;
                        let (l, len) = (r.left as f32 + k, w as f32 - 2.0 * k);
                        let x = l + len * (*level as f32 - *low as f32).max(0.0) / (100 - *low) as f32;
                        let th = (4.0 * s).round() as i32;
                        let y = cy as i32 - th / 2;
                        g.round_rect(l as i32, y, len as i32, th, th as f32 / 2.0, mix(p.card, p.text_faint, 0.6), 255);
                        g.round_rect(l as i32, y, (x - l) as i32, th, th as f32 / 2.0, p.accent, 255);
                        g.circle(x, cy, if hot { 9.0 * s } else { k }, p.card);
                        g.ring(x, cy, if hot { 8.5 * s } else { 7.5 * s }, p.line, s);
                        g.circle(x, cy, if hot { 6.5 * s } else { 5.0 * s }, p.accent);
                    }
                    Draw::Tall { level, back, fill, radius, .. } => {
                        g.round_level(r.left, r.top, w, h, radius * s, *back, *fill, *level as f32 / 100.0);
                        if *level < 100 {
                            g.round_outline(r.left, r.top, w, h, radius * s, if hot { p.text_faint } else { p.line }, s.max(1.0).floor());
                        }
                    }
                    Draw::Swatch { color, chosen } => {
                        g.circle(cx, cy, 11.0 * s, *color);
                        if *chosen {
                            g.ring(cx, cy, 14.0 * s, p.accent, 2.0 * s);
                        } else {
                            g.ring(cx, cy, 11.0 * s, if hot { p.text } else { p.text_faint }, s);
                        }
                    }
                }
            }
            if let Some(e) = self.focus.as_ref().and_then(|f| self.find(f)).filter(|e| e.zone == zone) {
                let r = self.spot(e);
                g.round_outline(r.left, r.top, r.right - r.left, r.bottom - r.top, 6.0 * s, p.text, (1.6 * s).max(2.0));
            }
        }
        unsafe {
            SelectClipRgn(dc, None);
        }
        // a long list: how far down it is
        if self.max_scroll() > 0 {
            let view = self.view_height();
            let bar = (view * view / self.plan.body).max((24.0 * s) as i32);
            let y = self.plan.head + (view - bar) * self.scroll / self.max_scroll();
            let bw = (3.0 * s).round() as i32;
            G::new(dc).round_rect(self.plan.w - bw - (3.0 * s) as i32, y, bw, bar, bw as f32 / 2.0, p.text_faint, 160);
        }
    }

    /// The window for what is in it now.
    fn place(&mut self) -> Rect {
        let w = (W * self.s) as i32;
        // (where it was dragged to: the screen that has most of its top)
        let near = self.at.map_or(self.anchor, |(x, y)| Rect::new(x, y, w, w / 4));
        let mon = crate::app::sys::monitors().into_iter().filter(|m| m.full.intersects(&near)).max_by_key(|m| m.full.overlap_area(&near)).unwrap_or_else(|| crate::app::sys::monitor_for(""));
        self.s = crate::app::sys::scale_at(mon.work);
        self.plan = plan(&self.state, self.s, &self.pal, self.at.is_some());
        let want = self.plan.head + self.plan.body + self.plan.foot;
        let r = match self.at {
            // (the same place, unless it would stick out below)
            Some((x, y)) => {
                let (w, h) = (self.plan.w, want.min(mon.work.h));
                Rect::new(x.clamp(mon.work.x, (mon.work.right() - w).max(mon.work.x)), y.clamp(mon.work.y, mon.work.bottom() - h), w, h)
            }
            None => flyout_rect(self.anchor, mon.work, self.plan.w, want, (12.0 * self.s) as i32),
        };
        self.h = r.h;
        self.scroll = self.scroll.clamp(0, self.max_scroll());
        r
    }

    /// Moves the keyboard's place through everything that can be pressed.
    fn step(&mut self, back: bool) {
        let mut acts: Vec<Act> = vec![];
        for e in &self.plan.els {
            if let Some(a) = e.act.as_ref().filter(|a| !acts.iter().any(|b| same(a, b))) {
                acts.push(a.clone());
            }
        }
        if acts.is_empty() {
            return;
        }
        let n = acts.len();
        let now = self.focus.as_ref().and_then(|f| acts.iter().position(|a| same(a, f)));
        let next = match (now, back) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        self.focus = Some(acts.swap_remove(next));
        let place = self.focus.as_ref().and_then(|f| self.find(f)).filter(|e| e.zone == Zone::Body).map(|e| (e.r.top, e.r.bottom));
        if let Some((top, bottom)) = place {
            let m = (8.0 * self.s) as i32;
            self.scroll = self.scroll.min(top - m).max(bottom + m - self.view_height()).clamp(0, self.max_scroll());
        }
    }
}

const CLASS: &str = "WindowsillPanel";

fn window() -> HWND {
    PANEL.with(|p| p.borrow().as_ref().map(|p| p.hwnd)).unwrap_or_else(|| unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let (c, t) = (wide(CLASS), wide("Windowsill"));
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc_),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(c.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, PCWSTR(c.as_ptr()), PCWSTR(t.as_ptr()), WS_POPUP, 0, 0, 10, 10, None, None, hinst, None).expect("panel");
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4);
        h
    })
}

fn theme_frame(hwnd: HWND, pal: &Palette) {
    unsafe {
        let dark: i32 = pal.dark as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
        let border = colorref(mix(pal.line, pal.text, 0.06)).0;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const _ as *const _, 4);
    }
}

/// Opens the panel beside the tray icon `icon`, or at the place it was dragged to: then without taking the
/// keyboard.
pub fn show(state: State, icon: u32, at: Option<(i32, i32)>) {
    let hwnd = window();
    let anchor = crate::app::tray::icon_rect(icon).unwrap_or_else(|| {
        let m = crate::app::sys::monitor_for("").work;
        Rect::new(m.right() - 40, m.bottom() + 4, 24, 24)
    });
    let pal = theme::palette();
    theme_frame(hwnd, &pal);
    let plan = Plan { els: vec![], w: 0, head: 0, body: 0, foot: 0 };
    let mut p = Panel { hwnd, state, pal, s: 1.0, icon, anchor, plan, h: 0, scroll: 0, hover: None, pressed: None, focus: None, hidden_at: 0, at, moving: None, drag: None };
    let r = p.place();
    PANEL.with(|x| *x.borrow_mut() = Some(p));
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, r.x, r.y, r.w, r.h, if at.is_some() { SWP_SHOWWINDOW | SWP_NOACTIVATE } else { SWP_SHOWWINDOW });
        if at.is_some() {
            return;
        }
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
    }
}

/// Shows something newer in the open panel.
pub fn update(state: State) {
    let place = PANEL.with(|x| {
        let mut x = x.borrow_mut();
        let p = x.as_mut()?;
        if !unsafe { IsWindowVisible(p.hwnd) }.as_bool() || (p.state == state && p.pal == theme::palette()) {
            return None;
        }
        let which = |s: &State| match &s.view {
            View::Welcome => (0, String::new()),
            View::Grid { .. } => (1, String::new()),
            View::Page { id, .. } => (2, id.clone()),
            View::Add { filter, .. } => (3, filter.clone()),
            View::Room { row, .. } => (4, row.id.clone()),
        };
        if which(&p.state) != which(&state) {
            (p.scroll, p.hover, p.pressed) = (0, None, None);
            p.focus = None;
        }
        // (not while it is dragged: it would jump back)
        let still = p.moving.is_none_or(|m| !m.2);
        p.state = state;
        p.pal = theme::palette();
        let r = p.place();
        if let Some(d) = &mut p.drag {
            d.to = None;
        }
        Some((p.hwnd, p.pal, r, still))
    });
    // (outside of the borrow: Windows may call the window back)
    if let Some((h, pal, r, still)) = place {
        theme_frame(h, &pal);
        unsafe {
            let keep = if still { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOMOVE };
            let _ = SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_NOZORDER | keep);
            let _ = InvalidateRect(h, None, false);
        }
    }
}

pub fn is_open() -> bool {
    PANEL.with(|p| p.borrow().as_ref().is_some_and(|p| unsafe { IsWindowVisible(p.hwnd) }.as_bool()))
}

/// The icon whose panel is open, or closed a moment ago because its icon was clicked (that click
/// takes the focus away): the click is meant to close it.
pub fn open_for() -> Option<u32> {
    PANEL.with(|p| p.borrow().as_ref().filter(|p| unsafe { IsWindowVisible(p.hwnd) }.as_bool() || mono_ms().saturating_sub(p.hidden_at) < 350).map(|p| p.icon))
}

/// Open at a place it was dragged to.
pub fn floats() -> bool {
    is_open() && PANEL.with(|p| p.borrow().as_ref().is_some_and(|p| p.at.is_some()))
}

/// Closes it, unless it was dragged away to stay.
pub fn dismiss() {
    if !floats() {
        hide();
    }
}

pub fn hide() {
    let h = PANEL.with(|p| {
        let mut p = p.borrow_mut();
        let p = p.as_mut()?;
        (p.hover, p.pressed, p.moving, p.drag) = (None, None, None, None);
        if unsafe { IsWindowVisible(p.hwnd) }.as_bool() {
            p.hidden_at = mono_ms();
        }
        Some(p.hwnd)
    });
    if let Some(h) = h {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}

/// Where a menu of the button `act` goes: its lower left corner on the screen.
pub fn below(act: &Act) -> Option<POINT> {
    PANEL.with(|p| {
        let p = p.borrow();
        let p = p.as_ref()?;
        let r = p.spot(p.find(act)?);
        let mut pt = POINT { x: r.left, y: r.bottom };
        unsafe {
            let _ = ClientToScreen(p.hwnd, &mut pt);
        }
        Some(pt)
    })
}

/// After a menu of its own: the panel closes if the user went elsewhere meanwhile.
pub fn after_menu() {
    let h = PANEL.with(|p| p.borrow().as_ref().map(|p| p.hwnd));
    if h.is_some_and(|h| is_open() && unsafe { GetForegroundWindow() } != h) {
        dismiss();
    }
}

/// Test hook: presses the n-th thing that can be pressed.
pub fn press(n: usize) {
    let act = PANEL.with(|p| p.borrow().as_ref().and_then(|p| p.plan.els.iter().filter_map(|e| e.act.clone()).nth(n)));
    if let Some(a) = act {
        push(Cmd::Panel(a));
    }
}

fn with<R>(f: impl FnOnce(&mut Panel) -> R) -> Option<R> {
    PANEL.with(|p| p.borrow_mut().as_mut().map(f))
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp.0 & 0xffff) as i16 as i32, (lp.0 >> 16 & 0xffff) as i16 as i32);
    let again = || {
        let _ = InvalidateRect(hwnd, None, false);
    };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let buf = Buffer::new(dc, r.right, r.bottom);
            with(|p| p.paint(buf.dc));
            buf.blit(dc, r.right, r.bottom);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        // (for screenshots with PrintWindow)
        WM_PRINTCLIENT => {
            with(|p| p.paint(HDC(wp.0 as *mut _)));
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let mut slide = None;
            let mut go = None;
            let changed = with(|p| {
                if let Some((from, was, moved)) = p.moving {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let (dx, dy) = (pt.x - from.x, pt.y - from.y);
                    if moved || dx.abs().max(dy.abs()) > (5.0 * p.s) as i32 {
                        p.moving = Some((from, was, true));
                        go = Some((was.0 + dx, was.1 + dy));
                    }
                    return false;
                }
                if let Some(d) = &mut p.drag {
                    d.now = (x, y);
                    d.moved |= (x - d.start.0).abs().max((y - d.start.1).abs()) > (4.0 * p.s) as i32;
                    slide = p.wanted();
                    return true;
                }
                if let Some(a @ Act::Slide { device, .. }) = p.pressed.clone().as_ref() {
                    slide = p.level_at(a, x, y).map(|level| Act::Slide { device: device.clone(), level, done: false });
                    return false;
                }
                let h = p.hit(x, y).and_then(|e| e.act.clone());
                let changed = h != p.hover;
                p.hover = h;
                changed
            });
            if let Some((x, y)) = go {
                let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            if let Some(a) = slide {
                push(Cmd::Panel(a));
            }
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            if changed == Some(true) {
                again();
            }
            LRESULT(0)
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            with(|p| p.hover = None);
            again();
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let act = with(|p| {
                p.focus = None;
                p.pressed = p.hit(x, y).and_then(|e| e.act.clone());
                if p.pressed.is_none() {
                    // the free space of the popup is its handle
                    let (mut pt, mut r) = (POINT::default(), RECT::default());
                    let _ = GetCursorPos(&mut pt);
                    let _ = GetWindowRect(hwnd, &mut r);
                    p.moving = Some((pt, (r.left, r.top), false));
                }
                if let Some(Act::Grab { device }) = &p.pressed {
                    let device = device.clone();
                    if let Some(r) = p.find(&Act::Grab { device: device.clone() }).map(|e| p.spot(e)) {
                        p.drag = Some(Drag { device, on: (x - r.left, y - r.top), start: (x, y), now: (x, y), moved: false, to: None });
                    }
                }
                match &p.pressed {
                    Some(a @ Act::Slide { device, .. }) => p.level_at(a, x, y).map(|level| Act::Slide { device: device.clone(), level, done: false }),
                    _ => None,
                }
            });
            SetCapture(hwnd);
            if let Some(Some(a)) = act {
                push(Cmd::Panel(a));
            }
            again();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut r);
            let mut place = None;
            let act = with(|p| {
                if let Some((_, _, moved)) = p.moving.take() {
                    if moved {
                        // (the screen it is on now may have another scale)
                        p.at = Some((r.left, r.top));
                        place = Some(p.place());
                    }
                    return moved.then_some(Act::Moved(r.left, r.top));
                }
                if p.drag.take().is_some() {
                    p.pressed = None;
                    return Some(Act::Dropped);
                }
                match p.pressed.take()? {
                ref a @ Act::Slide { ref device, .. } => p.level_at(a, x, y).map(|level| Act::Slide { device: device.clone(), level, done: true }),
                // (what the button does now: a report may have come since it was pressed)
                a => p.hit(x, y).and_then(|e| e.act.clone()).filter(|b| same(&a, b)),
                }
            });
            let _ = ReleaseCapture();
            if let Some(r) = place {
                let _ = SetWindowPos(hwnd, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            again();
            if let Some(Some(a)) = act {
                push(Cmd::Panel(a));
            }
            LRESULT(0)
        }
        // everything a device can do, from any tile
        WM_RBUTTONUP => {
            let act = with(|p| match &p.state.view {
                View::Grid { tiles, edit: false, .. } if p.pressed.is_none() && y >= p.plan.head && y < p.h - p.plan.foot => {
                    let i = p.plan.els.iter().find(|e| e.tile.is_some() && inside(&p.spot(e), x, y))?.tile?;
                    let t = tiles.get(i).filter(|t| t.device.is_some())?;
                    Some(Act::Open { device: t.id.clone() })
                }
                _ => None,
            });
            if let Some(Some(a)) = act {
                push(Cmd::Panel(a));
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with(|p| (p.pressed, p.moving, p.drag) = (None, None, None));
            again();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = (wp.0 >> 16 & 0xffff) as i16 as i32;
            with(|p| {
                if p.pressed.is_none() && p.moving.is_none() {
                    p.scroll = (p.scroll - delta * (60.0 * p.s) as i32 / 120).clamp(0, p.max_scroll());
                }
            });
            again();
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let act = with(|p| match wp.0 as u32 {
                0x1B => Some(match p.state.view {
                    View::Page { .. } | View::Add { .. } => Act::Back,
                    View::Grid { edit: true, .. } => Act::Done,
                    // (one that was put somewhere stays there)
                    _ if p.at.is_some() => return None,
                    _ => Act::Close,
                }),
                0x09 => {
                    p.step(shift);
                    None
                }
                0x28 => {
                    p.step(false);
                    None
                }
                0x26 => {
                    p.step(true);
                    None
                }
                // (left and down a list, right and up; also for one that stands)
                key @ (0x25 | 0x27) => match p.focus.as_ref().and_then(|f| p.find(f)).and_then(|e| e.act.clone()) {
                    Some(Act::Slide { device, level, .. }) => {
                        let level = if key == 0x25 { level.saturating_sub(5) } else { (level + 5).min(100) };
                        Some(Act::Slide { device, level, done: true })
                    }
                    _ => None,
                },
                0x0D | 0x20 => p.focus.as_ref().and_then(|f| p.find(f)).and_then(|e| e.act.clone()).filter(|a| !matches!(a, Act::Slide { .. } | Act::Grab { .. })),
                _ => None,
            });
            again();
            if let Some(Some(a)) = act {
                push(Cmd::Panel(a));
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let c = char::from_u32(wp.0 as u32).filter(|c| !c.is_control() || *c == '\u{8}');
            let act = with(|p| match (&p.state.view, c) {
                // (the space bar presses what the keyboard is on)
                (View::Add { .. }, Some(c)) if c != ' ' || p.focus.is_none() => Some(Act::Type(c)),
                _ => None,
            });
            if let Some(Some(a)) = act {
                push(Cmd::Panel(a));
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // (it stays behind a menu of its own)
            if (wp.0 & 0xffff) as u32 == WA_INACTIVE && !crate::app::tray::menu_open() {
                dismiss();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            push(Cmd::Panel(Act::Close));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
