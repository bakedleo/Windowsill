//! The panel beside a tray icon: the list of rooms, or one room with its devices.
//!
//! What it shows is laid out as a list of `El`ements; painting, clicking and the keyboard all work from
//! that one list. A click leaves here as an `Act`.

use crate::app::gdi::{fill, Buffer};
use crate::app::paint::G;
use crate::app::sys::{mono_ms, wide};
use crate::app::text::{self, colorref, font, measure, Align, Font};
use crate::app::theme::{self, Palette};
use crate::app::ui_queue::{push, Cmd};
use std::cell::RefCell;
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

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    OpenRoom(String),
    PinRoom(String),
    Back,
    AllOff(String),
    Do { device: String, action: Action },
    /// The brightness slider; `done` when it is let go.
    Slide { device: String, level: u8, done: bool },
    Settings,
    /// "Connect": Settings, at the connection.
    Connect,
    TryAgain,
    Quit,
    /// Escape, or a click elsewhere.
    Close,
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
    Rooms(Vec<RoomRow>),
    Room { row: RoomRow, devices: Vec<(String, Device)>, back: bool },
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
}

/// The colours of the mock-ups: name, colour, and the colour temperature for lights without colours.
const SWATCHES: [(u32, Option<u32>); 5] = [(0xffb454, Some(2700)), (0xfff4e0, Some(4000)), (0x4f8cff, None), (0x2fc4b2, None), (0xff6fa8, None)];
const COOL: (u32, Option<u32>) = (0xdcebff, Some(6000));
const AMBER: u32 = 0xffd76a;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Zone {
    Head,
    Body,
    Foot,
}

#[derive(Debug, Clone)]
enum Draw {
    Text { text: String, font: Font, color: u32, align: Align },
    Box { color: u32, border: Option<u32>, radius: f32, hot: Option<u32> },
    Icon { name: String, color: u32, size: i32 },
    AppIcon,
    Dot { color: u32 },
    Switch { on: bool, enabled: bool },
    Slider { level: u8 },
    Swatch { color: u32, chosen: bool },
}

struct El {
    zone: Zone,
    r: RECT,
    draw: Draw,
    act: Option<Act>,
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
        _ => a == b,
    }
}

const W: f32 = 362.0;

/// Adds elements with positions in unscaled pixels.
struct Maker {
    els: Vec<El>,
    s: f32,
    zone: Zone,
}

impl Maker {
    fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    fn put(&mut self, x: f32, y: f32, w: f32, h: f32, draw: Draw, act: Option<Act>) {
        let r = RECT { left: self.px(x), top: self.px(y), right: self.px(x + w), bottom: self.px(y + h) };
        self.els.push(El { zone: self.zone, r, draw, act });
    }
    fn text(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, size: f32, weight: u16, color: u32) {
        let font = font(size, weight, self.s);
        self.put(x, y, w, h, Draw::Text { text: text.into(), font, color, align: Align::Left }, None);
    }
    fn icon(&mut self, x: f32, y: f32, w: f32, h: f32, name: &str, size: f32, color: u32) {
        let size = self.px(size);
        self.put(x, y, w, h, Draw::Icon { name: name.into(), color, size }, None);
    }
}

fn device_icon(d: &Device) -> &str {
    let on = d.on == Some(true);
    let usual = match (d.kind.as_str(), on) {
        ("light", true) => "lightbulb",
        ("light", false) => "lightbulb-outline",
        ("switch", _) => "power-socket-us",
        (_, true) => "toggle-switch",
        _ => "toggle-switch-off-outline",
    };
    glyph::known(d.icon.as_deref(), usual)
}

fn rgb(hex: &str) -> Option<u32> {
    u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()
}

fn close_color(a: u32, b: u32) -> bool {
    [16, 8, 0].iter().all(|s| (a >> s & 0xff).abs_diff(b >> s & 0xff) < 14)
}

/// The swatches of a light, and which one it shows.
fn swatches(d: &Device) -> Vec<(u32, Action, bool)> {
    let shown = d.color.as_deref().and_then(rgb);
    let list: Vec<(u32, Option<u32>)> = match (d.can_color, d.can_temp) {
        (true, _) => SWATCHES.to_vec(),
        (false, true) => vec![SWATCHES[0], SWATCHES[1], COOL],
        _ => vec![],
    };
    list.into_iter()
        .map(|(c, kelvin)| match kelvin.filter(|_| d.can_temp) {
            Some(k) => {
                let k = k.clamp(d.min_kelvin.unwrap_or(k), d.max_kelvin.unwrap_or(k).max(d.min_kelvin.unwrap_or(k)));
                (c, Action::Kelvin(k), d.kelvin.is_some_and(|now| now.abs_diff(k) < 150))
            }
            None => (c, Action::Color(c), d.kelvin.is_none() && shown.is_some_and(|now| close_color(now, c))),
        })
        .collect()
}

fn plan(state: &State, s: f32, p: &Palette) -> Plan {
    let mut m = Maker { els: vec![], s, zone: Zone::Head };
    let border = mix(p.line, p.text, 0.04);
    let card = Draw::Box { color: p.card, border: Some(p.line), radius: 7.0, hot: None };
    let hot_card = Draw::Box { color: p.card, border: Some(p.line), radius: 7.0, hot: Some(p.card_hover) };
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
        View::Room { row, back, .. } => {
            let mut x = 16.0;
            if *back {
                m.put(8.0, 12.0, 34.0, 36.0, quiet(p.hover), Some(Act::Back));
                m.icon(8.0, 12.0, 34.0, 36.0, "arrow-left", 20.0, p.text);
                x = 48.0;
            }
            m.put(x, 12.0, 36.0, 36.0, Draw::Box { color: tint(row.lit), border: None, radius: 8.0, hot: None }, None);
            m.icon(x, 12.0, 36.0, 36.0, &row.icon, 22.0, on_tint(row.lit));
            let can_off = state.online && row.lit;
            let right = if can_off { W - 100.0 } else { W - 16.0 };
            m.text(x + 48.0, 10.0, right - x - 52.0, 22.0, &row.name, 17.0, 700, p.text);
            if state.online {
                m.text(x + 48.0, 31.0, right - x - 52.0, 18.0, &row.sub, 12.0, 400, p.text_dim);
            } else {
                m.put(x + 48.0, 36.0, 8.0, 8.0, Draw::Dot { color: status_color }, None);
                m.text(x + 61.0, 31.0, right - x - 65.0, 18.0, &state.status, 12.0, 400, p.text_dim);
            }
            if can_off {
                m.put(W - 90.0, 12.0, 74.0, 36.0, Draw::Box { color: p.card, border: Some(border), radius: 6.0, hot: Some(p.card_hover) }, Some(Act::AllOff(row.id.clone())));
                let f = font(13.0, 600, s);
                m.put(W - 90.0, 12.0, 74.0, 36.0, Draw::Text { text: "All off".into(), font: f, color: p.text, align: Align::Center }, None);
            }
            head = 58.0;
        }
        _ => {
            m.put(16.0, 14.0, 34.0, 34.0, Draw::AppIcon, None);
            m.text(62.0, 12.0, W - 78.0, 20.0, "Windowsill", 16.0, 700, p.text);
            m.put(62.0, 38.0, 8.0, 8.0, Draw::Dot { color: status_color }, None);
            m.text(76.0, 33.0, W - 92.0, 18.0, &state.status, 12.0, 400, p.text_dim);
            head = 60.0;
        }
    }

    m.zone = Zone::Body;
    let mut y = 0.0;
    match &state.view {
        View::Welcome => {
            m.put(12.0, y, W - 24.0, 112.0, card.clone(), None);
            m.text(26.0, y + 10.0, W - 52.0, 22.0, "Connect to Home Assistant", 15.0, 600, p.text);
            m.text(26.0, y + 32.0, W - 52.0, 18.0, "Then your rooms appear here.", 13.0, 400, p.text_dim);
            m.put(26.0, y + 62.0, 104.0, 36.0, Draw::Box { color: p.accent, border: None, radius: 6.0, hot: Some(mix(p.accent, p.text, 0.12)) }, Some(Act::Connect));
            let f = font(13.0, 600, s);
            m.put(26.0, y + 62.0, 104.0, 36.0, Draw::Text { text: "Connect".into(), font: f, color: p.on_accent, align: Align::Center }, None);
            y += 124.0;
        }
        View::Rooms(rooms) => {
            m.text(16.0, y, W - 32.0, 24.0, if rooms.is_empty() { "No rooms yet" } else { "Rooms shared with this PC" }, 12.0, 600, p.text_dim);
            y += 28.0;
            if rooms.is_empty() {
                m.put(12.0, y, W - 24.0, 62.0, card.clone(), None);
                let (a, b) = if state.online { ("Nothing is shared with this PC yet.", "In Home Assistant, open Windowsill and use Share a room.") } else { ("The rooms appear once Home Assistant is reached.", "") };
                m.text(26.0, y + 11.0, W - 52.0, 20.0, a, 13.0, 400, p.text);
                m.text(26.0, y + 31.0, W - 52.0, 20.0, b, 12.0, 400, p.text_dim);
                y += 68.0;
            }
            for r in rooms {
                m.put(12.0, y, W - 24.0, 54.0, hot_card.clone(), Some(Act::OpenRoom(r.id.clone())));
                m.put(24.0, y + 10.0, 34.0, 34.0, Draw::Box { color: tint(r.lit), border: None, radius: 8.0, hot: None }, None);
                m.icon(24.0, y + 10.0, 34.0, 34.0, &r.icon, 20.0, on_tint(r.lit));
                m.text(70.0, y + 7.0, W - 136.0, 21.0, &r.name, 14.0, 600, p.text);
                m.text(70.0, y + 27.0, W - 136.0, 18.0, &r.sub, 12.0, 400, p.text_dim);
                m.put(W - 60.0, y + 7.0, 40.0, 40.0, Draw::Box { color: p.card, border: None, radius: 6.0, hot: Some(p.hover) }, Some(Act::PinRoom(r.id.clone())));
                m.icon(W - 60.0, y + 7.0, 40.0, 40.0, if r.pinned { "pin" } else { "pin-outline" }, 19.0, if r.pinned { p.accent } else { p.text_faint });
                y += 60.0;
            }
            y += 4.0;
        }
        View::Room { devices, .. } => {
            for (id, d) in devices {
                let on = d.on == Some(true);
                let usable = d.available && state.online;
                let slider = usable && on && d.can_dim;
                let colors = if usable && on { swatches(d) } else { vec![] };
                let h = 52.0 + if slider { 32.0 } else { 0.0 } + if colors.is_empty() { 0.0 } else { 36.0 };
                m.put(12.0, y, W - 24.0, h, card.clone(), None);
                let lit = on && d.kind == "light";
                let own = d.color.as_deref().and_then(rgb).filter(|_| d.can_color && d.kelvin.is_none());
                let ic = match (usable, on) {
                    (false, _) => p.text_faint,
                    (_, false) => p.text_dim,
                    _ if lit => own.unwrap_or(AMBER),
                    _ => p.accent,
                };
                // a light's own colour may be as pale as the card: a darker copy behind it is its outline
                if lit && usable && !p.dark {
                    m.icon(24.0, y + 14.0, 24.0, 24.0, "lightbulb-outline", 24.0, mix(ic, 0x3a2a00, 0.55));
                    m.icon(24.0, y + 14.0, 24.0, 24.0, device_icon(d), 21.0, ic);
                } else {
                    m.icon(24.0, y + 14.0, 24.0, 24.0, device_icon(d), 23.0, ic);
                }
                m.text(60.0, y + 7.0, W - 136.0, 21.0, &d.name, 14.0, 600, if d.available { p.text } else { p.text_faint });
                let sub = match (d.available, d.on) {
                    (false, _) => "Not available",
                    (_, Some(true)) => "On",
                    (_, Some(false)) => "Off",
                    _ => "Unknown",
                };
                m.text(60.0, y + 26.0, W - 136.0, 18.0, sub, 12.0, 400, p.text_dim);
                let flip = Act::Do { device: id.clone(), action: if on { Action::Off } else { Action::On } };
                m.put(W - 76.0, y + 8.0, 52.0, 36.0, Draw::Switch { on, enabled: usable }, usable.then_some(flip));
                let mut at = y + 46.0;
                if slider {
                    let level = d.brightness.unwrap_or(100);
                    m.put(52.0, at, W - 124.0, 28.0, Draw::Slider { level }, Some(Act::Slide { device: id.clone(), level, done: true }));
                    let f = font(12.0, 400, s);
                    m.put(W - 70.0, at, 46.0, 28.0, Draw::Text { text: format!("{level}%"), font: f, color: p.text_dim, align: Align::Right }, None);
                    at += 32.0;
                }
                for (i, (color, action, chosen)) in colors.into_iter().enumerate() {
                    m.put(50.0 + i as f32 * 42.0, at, 38.0, 34.0, Draw::Swatch { color, chosen }, Some(Act::Do { device: id.clone(), action }));
                }
                y += h + 6.0;
            }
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
    if !matches!(state.view, View::Room { .. }) {
        let line = Draw::Box { color: p.line, border: None, radius: 0.0, hot: None };
        m.put(0.0, foot, W, 1.0, line, None);
        let mut buttons = vec![("cog-outline", "Settings", Act::Settings), ("power", "Quit", Act::Quit)];
        if state.light != Light::Ok && state.view != View::Welcome {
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
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

impl Panel {
    /// Where an element is in the window.
    fn at(&self, e: &El) -> RECT {
        let dy = match e.zone {
            Zone::Head => 0,
            Zone::Body => self.plan.head - self.scroll,
            Zone::Foot => self.h - self.plan.foot,
        };
        RECT { top: e.r.top + dy, bottom: e.r.bottom + dy, ..e.r }
    }

    fn view_height(&self) -> i32 {
        self.h - self.plan.head - self.plan.foot
    }

    fn max_scroll(&self) -> i32 {
        (self.plan.body - self.view_height()).max(0)
    }

    fn hit(&self, x: i32, y: i32) -> Option<&El> {
        let in_body = y >= self.plan.head && y < self.h - self.plan.foot;
        self.plan.els.iter().rev().find(|e| e.act.is_some() && (e.zone != Zone::Body || in_body) && inside(&self.at(e), x, y))
    }

    fn find(&self, act: &Act) -> Option<&El> {
        self.plan.els.iter().find(|e| e.act.as_ref().is_some_and(|a| same(a, act)))
    }

    /// The level the slider of `act` has at window position x.
    fn level_at(&self, act: &Act, x: i32) -> Option<u8> {
        let r = self.find(act)?.r;
        let k = (8.0 * self.s) as i32;
        let (l, w) = (r.left + k, r.right - r.left - 2 * k);
        Some((1.0 + (x - l) as f32 / w as f32 * 99.0).round().clamp(1.0, 100.0) as u8)
    }

    fn paint(&self, dc: HDC) {
        let p = &self.pal;
        let s = self.s;
        fill(dc, rect(0, 0, self.plan.w, self.h), colorref(p.bg));
        let is = |x: &Option<Act>, e: &El| matches!((x, &e.act), (Some(a), Some(b)) if same(a, b));
        for zone in [Zone::Body, Zone::Head, Zone::Foot] {
            unsafe {
                let clip = match zone {
                    Zone::Body => CreateRectRgn(0, self.plan.head, self.plan.w, self.h - self.plan.foot),
                    _ => CreateRectRgn(0, 0, self.plan.w, self.h),
                };
                SelectClipRgn(dc, clip);
                let _ = DeleteObject(clip);
            }
            let g = G::new(dc);
            for e in self.plan.els.iter().filter(|e| e.zone == zone) {
                let r = self.at(e);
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
                    Draw::AppIcon => unsafe {
                        let _ = DrawIconEx(dc, r.left, r.top, crate::app::tray::app_icon(w as u32), w, h, 0, None, DI_NORMAL);
                    },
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
                    Draw::Slider { level } => {
                        let k = 8.0 * s;
                        let (l, len) = (r.left as f32 + k, w as f32 - 2.0 * k);
                        let x = l + len * (*level as f32 - 1.0) / 99.0;
                        let th = (4.0 * s).round() as i32;
                        let y = cy as i32 - th / 2;
                        g.round_rect(l as i32, y, len as i32, th, th as f32 / 2.0, mix(p.card, p.text_faint, 0.6), 255);
                        g.round_rect(l as i32, y, (x - l) as i32, th, th as f32 / 2.0, p.accent, 255);
                        g.circle(x, cy, if hot { 9.0 * s } else { k }, p.card);
                        g.ring(x, cy, if hot { 8.5 * s } else { 7.5 * s }, p.line, s);
                        g.circle(x, cy, if hot { 6.5 * s } else { 5.0 * s }, p.accent);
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
                let r = self.at(e);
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
        let mon = crate::app::sys::monitors().into_iter().find(|m| m.full.intersects(&self.anchor)).unwrap_or_else(|| crate::app::sys::monitor_for(""));
        self.s = crate::app::sys::scale_at(mon.work);
        self.plan = plan(&self.state, self.s, &self.pal);
        let want = self.plan.head + self.plan.body + self.plan.foot;
        let r = flyout_rect(self.anchor, mon.work, self.plan.w, want, (12.0 * self.s) as i32);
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

/// Opens the panel beside the tray icon `icon`.
pub fn show(state: State, icon: u32) {
    let hwnd = window();
    let anchor = crate::app::tray::icon_rect(icon).unwrap_or_else(|| {
        let m = crate::app::sys::monitor_for("").work;
        Rect::new(m.right() - 40, m.bottom() + 4, 24, 24)
    });
    let pal = theme::palette();
    theme_frame(hwnd, &pal);
    let plan = Plan { els: vec![], w: 0, head: 0, body: 0, foot: 0 };
    let mut p = Panel { hwnd, state, pal, s: 1.0, icon, anchor, plan, h: 0, scroll: 0, hover: None, pressed: None, focus: None, hidden_at: 0 };
    let r = p.place();
    PANEL.with(|x| *x.borrow_mut() = Some(p));
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, r.x, r.y, r.w, r.h, SWP_SHOWWINDOW);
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
            View::Room { row, .. } => Some(row.id.clone()),
            _ => None,
        };
        if which(&p.state) != which(&state) {
            (p.scroll, p.hover, p.pressed) = (0, None, None);
            p.focus = None;
        }
        p.state = state;
        p.pal = theme::palette();
        Some((p.hwnd, p.pal, p.place()))
    });
    // (outside of the borrow: Windows may call the window back)
    if let Some((h, pal, r)) = place {
        theme_frame(h, &pal);
        unsafe {
            let _ = SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_NOZORDER);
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

pub fn hide() {
    let h = PANEL.with(|p| {
        let mut p = p.borrow_mut();
        let p = p.as_mut()?;
        (p.hover, p.pressed) = (None, None);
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
            let changed = with(|p| {
                if let Some(a @ Act::Slide { device, .. }) = p.pressed.clone().as_ref() {
                    slide = p.level_at(a, x).map(|level| Act::Slide { device: device.clone(), level, done: false });
                    return false;
                }
                let h = p.hit(x, y).and_then(|e| e.act.clone());
                let changed = h != p.hover;
                p.hover = h;
                changed
            });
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
                match &p.pressed {
                    Some(a @ Act::Slide { device, .. }) => p.level_at(a, x).map(|level| Act::Slide { device: device.clone(), level, done: false }),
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
            let act = with(|p| match p.pressed.take()? {
                ref a @ Act::Slide { ref device, .. } => p.level_at(a, x).map(|level| Act::Slide { device: device.clone(), level, done: true }),
                // (what the button does now: a report may have come since it was pressed)
                a => p.hit(x, y).and_then(|e| e.act.clone()).filter(|b| same(&a, b)),
            });
            let _ = ReleaseCapture();
            again();
            if let Some(Some(a)) = act {
                push(Cmd::Panel(a));
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with(|p| p.pressed = None);
            again();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = (wp.0 >> 16 & 0xffff) as i16 as i32;
            with(|p| {
                if p.pressed.is_none() {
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
                    View::Room { back: true, .. } => Act::Back,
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
                key @ (0x25 | 0x27) => match p.focus.as_ref().and_then(|f| p.find(f)).and_then(|e| e.act.clone()) {
                    Some(Act::Slide { device, level, .. }) => {
                        let level = if key == 0x25 { level.saturating_sub(5).max(1) } else { (level + 5).min(100) };
                        Some(Act::Slide { device, level, done: true })
                    }
                    _ => None,
                },
                0x0D | 0x20 => p.focus.as_ref().and_then(|f| p.find(f)).and_then(|e| e.act.clone()).filter(|a| !matches!(a, Act::Slide { .. })),
                _ => None,
            });
            again();
            if let Some(Some(a)) = act {
                push(Cmd::Panel(a));
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // (it stays behind a menu of its own)
            if (wp.0 & 0xffff) as u32 == WA_INACTIVE && !crate::app::tray::menu_open() {
                hide();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            hide();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
