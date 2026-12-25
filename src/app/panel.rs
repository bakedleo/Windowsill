//! The panel beside a tray icon: the tiles, one of their devices, or a room that is pinned.
//!
//! What it shows is laid out as a list of `El`ements; painting, clicking and the keyboard all work from
//! that one list. A click leaves here as an `Act`.

use crate::app::cards;
use crate::app::field;
use crate::app::gdi::{fill, Buffer};
use crate::app::graph::{self, Graph};
use crate::app::look;
use crate::app::paint::G;
use crate::app::pictures::Art;
use crate::app::sys::{mono_ms, wide};
use crate::app::text::{self, colorref, font, measure, Align, Font};
use crate::app::theme::{self, Palette};
use crate::app::tiles::{grid_size, Mate, Now, TileView};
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
use windowsill::core::appearance::{clear, mix};
use windowsill::core::chat::{Doing, Line};
use windowsill::core::glyph;
use windowsill::core::place::{flyout_rect, Rect};
use windowsill::core::protocol::{Action, Device};

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    PinRoom(String),
    /// A button beside a running timer.
    Timer(String, windowsill::core::timers::Do),
    PinDevice(String),
    /// The page of a device.
    Open {
        device: String,
    },
    Back,
    /// Another page of the popup.
    Flip(usize),
    /// The notifications that came, one of them, and forgetting them all.
    Notices,
    Notice(String),
    ClearNotices,
    /// The page of the assistant, and a question for it (empty: what was typed).
    Assistant,
    Ask(String),
    /// The microphone button: starts, ends, or gives up.
    Listen,
    StartOver,
    /// Listening for "Okay Nabu" pauses, or goes on.
    Mute,
    /// What a button of the user's own does.
    Edit {
        button: String,
    },
    /// Settings, where the popup is designed.
    Design,
    /// The popup was dragged to here, and stays.
    Moved(i32, i32),
    AllOff(String),
    Do {
        device: String,
        action: Action,
    },
    /// A slider: brightness, speed, volume, ...; `done` when it is let go.
    Slide {
        device: String,
        level: u8,
        done: bool,
    },
    /// Minus or plus beside a temperature or a number.
    Step {
        device: String,
        up: bool,
    },
    /// Opens the list of modes.
    Choose {
        device: String,
    },
    /// The answers to a question.
    Yes,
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

#[derive(Debug, Clone, PartialEq)]
pub struct RoomRow {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub sub: String,
    pub lit: bool,
    pub pinned: bool,
}

/// A notification from Home Assistant.
#[derive(Debug, Clone, PartialEq)]
pub struct NoticeRow {
    pub id: String,
    pub title: String,
    pub text: String,
    pub when: String,
    /// A click opens something.
    pub opens: bool,
}

/// The talk with the assistant.
#[derive(Debug, Clone, PartialEq)]
pub struct Talk {
    pub lines: Vec<Line>,
    pub doing: Doing,
    /// It understands speech.
    pub voice: bool,
    /// What could be asked.
    pub ideas: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum View {
    /// Not paired yet.
    Welcome,
    /// Nothing on the popup yet.
    Empty {
        home: String,
    },
    /// Page `page` of `pages`.
    Grid {
        tiles: Vec<TileView>,
        title: String,
        page: usize,
        pages: usize,
    },
    Page {
        id: String,
        name: String,
        device: Device,
        pinned: bool,
        /// Opened from its own icon beside the clock: there is no popup to go back to.
        alone: Option<String>,
    },
    Notices(Vec<NoticeRow>),
    Assistant(Talk),
    /// A room with an icon of its own.
    Room {
        row: RoomRow,
        devices: Vec<(String, Device)>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Light {
    Ok,
    Busy,
    Bad,
}

/// Before something risky.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub icon: String,
    pub text: String,
    /// What it is about, if the question itself does not say it.
    pub more: String,
    pub yes: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    /// Columns and rows of the popup.
    pub grid: (usize, usize),
    pub view: View,
    pub online: bool,
    pub light: Light,
    pub status: String,
    /// Something that went wrong with the last click.
    pub note: Option<String>,
    /// A newer version to change to.
    pub update: Option<String>,
    pub ask: Option<Question>,
    /// The assistant can be used.
    pub assistant: bool,
    /// Whether listening for "Okay Nabu" is muted. None: it is not on.
    pub mute: Option<bool>,
    /// Whether there are new notifications. None: there are none at all.
    pub bell: Option<bool>,
    /// The scene or button that was just pressed.
    pub ran: Option<String>,
    /// Covers of what the media players play.
    pub art: Vec<(String, Arc<Art>)>,
    /// The speakers that can play together with those on the screen.
    pub mates: Vec<(String, Vec<Mate>)>,
    /// Where the song on the open page is, and how long it is.
    pub song: Option<(u32, u32)>,
    /// The last day of the sensor whose page is open.
    pub graph: Option<Arc<Graph>>,
    pub timers: Vec<windowsill::core::timers::Row>,
}

impl State {
    fn now(&self) -> Now<'_> {
        Now { online: self.online, ran: self.ran.as_deref(), art: &self.art, mates: &self.mates, song: self.song }
    }
}

pub const AMBER: u32 = 0xffd76a;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zone {
    Head,
    Body,
    Foot,
    /// Above everything else, and the only part that can be pressed then.
    Over,
}

#[derive(Debug, Clone)]
pub enum Draw {
    Text {
        text: String,
        font: Font,
        color: u32,
        align: Align,
    },
    Box {
        color: u32,
        border: Option<u32>,
        radius: f32,
        hot: Option<u32>,
    },
    Icon {
        name: String,
        color: u32,
        size: i32,
    },
    Dot {
        color: u32,
    },
    Switch {
        on: bool,
        enabled: bool,
    },
    /// `low`: its level at the left end.
    Slider {
        level: u8,
        low: u8,
        track: u32,
        fill: u32,
    },
    /// Gets a little lighter or darker under the mouse, whatever color it is.
    Tile {
        color: u32,
        radius: f32,
        /// Stands out from what is behind it.
        raised: bool,
        glow: Option<u32>,
    },
    /// A slider from bottom to top.
    Tall {
        level: u8,
        low: u8,
        back: u32,
        fill: u32,
        radius: f32,
    },
    Picture {
        art: Arc<Art>,
        radius: f32,
        /// Darker at the bottom, for words on it.
        shade: bool,
    },
    Swatch {
        color: u32,
        chosen: bool,
    },
    Graph {
        graph: Arc<Graph>,
        color: u32,
    },
    /// Where the text field goes.
    Field,
    /// Behind the microphone button while it listens: grows with the voice.
    Halo {
        color: u32,
    },
    /// Darkens what is behind it.
    Dim,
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
    /// Its height never changes, whatever is on it.
    fixed: Option<i32>,
    /// Height of the question at the bottom.
    over: i32,
    /// Behind it all.
    lights: Vec<look::Light>,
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
        (Act::Do { device: a, action: Action::Group(x, _) }, Act::Do { device: b, action: Action::Group(y, _) }) => a == b && x == y,
        (Act::Do { device: a, action: Action::Mute(_) }, Act::Do { device: b, action: Action::Mute(_) }) => a == b,
        _ => a == b,
    }
}

/// Width of a room's panel, and of the popup with four columns.
pub const W: f32 = 362.0;
const HEAD: f32 = 54.0;
const FOOT: f32 = 38.0;
/// From the popup to the edges of the screen.
const EDGE: f32 = 12.0;

/// Width and height of the popup.
pub fn popup_size(columns: usize, rows: usize) -> (f32, f32) {
    let (w, h) = grid_size(columns, rows);
    (w, HEAD + h + FOOT)
}

/// Adds elements with positions in unscaled pixels.
pub struct Maker {
    pub els: Vec<El>,
    pub s: f32,
    zone: Zone,
    pub tile: Option<usize>,
    /// Left edge and width of the controls of a device.
    pub at: (f32, f32),
    /// Width of what is laid out, and how far it is moved to the right.
    pub w: f32,
    pub dx: f32,
    /// And down.
    dy: f32,
}

impl Maker {
    fn new(s: f32, zone: Zone, w: f32) -> Maker {
        Maker { els: vec![], s, zone, tile: None, at: (60.0, w - 84.0), w, dx: 0.0, dy: 0.0 }
    }
    pub fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    pub fn put(&mut self, x: f32, y: f32, w: f32, h: f32, draw: Draw, act: Option<Act>) {
        let r = RECT { left: self.px(x + self.dx), top: self.px(y + self.dy), right: self.px(x + self.dx + w), bottom: self.px(y + self.dy + h) };
        self.els.push(El { zone: self.zone, r, draw, act, tile: self.tile });
    }
    pub fn text(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, size: f32, weight: u16, color: u32) {
        let font = font(size, weight, self.s);
        self.put(x, y, w, h, Draw::Text { text: text.into(), font, color, align: Align::Left }, None);
    }
    /// The switch for listening for "Okay Nabu": crossed out and red while it is muted.
    fn mute(&mut self, p: &Palette, x: f32, muted: bool) {
        self.put(x, 11.0, 36.0, 34.0, Draw::Box { color: p.bg, border: None, radius: 8.0, hot: Some(p.hover) }, Some(Act::Mute));
        let (icon, color) = if muted { ("microphone-off", p.err) } else { ("microphone", p.text) };
        self.icon(x, 11.0, 36.0, 34.0, icon, 20.0, color);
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

/// The most timers that are shown; the others wait their turn.
const TIMERS: usize = 3;

impl Maker {
    /// The running timers, one below the other. Returns the height.
    fn timers(&mut self, p: &Palette, rows: &[windowsill::core::timers::Row]) -> f32 {
        use windowsill::core::timers::Do;
        let w = self.w - 28.0;
        let mut y = 6.0;
        for r in rows.iter().take(TIMERS) {
            self.put(14.0, y, w, 42.0, Draw::Box { color: p.card, border: Some(p.line), radius: 14.0, hot: None }, None);
            let color = if r.paused { p.text_dim } else { p.accent };
            self.icon(24.0, y, 24.0, 42.0, if r.paused { "timer-pause-outline" } else { "timer-outline" }, 20.0, color);
            let name = if rows.len() > TIMERS && r.id == rows[TIMERS - 1].id { format!("{} (+{} more)", r.name, rows.len() - TIMERS) } else { r.name.clone() };
            self.text(56.0, y, w - 200.0, 42.0, &name, 13.0, 400, p.text);
            let f = font(16.0, 600, self.s);
            self.put(w - 148.0, y, 76.0, 42.0, Draw::Text { text: r.left.clone(), font: f, color: if r.paused { p.text_dim } else { p.text }, align: Align::Center }, None);
            for (x, icon, what) in [(w - 66.0, if r.paused { "play" } else { "pause" }, if r.paused { Do::Resume } else { Do::Pause }), (w - 28.0, "close", Do::Cancel)] {
                self.put(x, y + 4.0, 36.0, 34.0, Draw::Box { color: p.card, border: None, radius: 8.0, hot: Some(p.card_hover) }, Some(Act::Timer(r.id.clone(), what)));
                self.icon(x, y + 4.0, 36.0, 34.0, icon, 18.0, p.text);
            }
            y += 48.0;
        }
        y
    }
}

const BUBBLE: f32 = 13.0;
const LINE: f32 = 19.0;
const FIELD_FOOT: f32 = 66.0;

impl Maker {
    /// What was said, as bubbles. Returns the height.
    fn bubbles(&mut self, p: &Palette, talk: &Talk) -> f32 {
        let (w, f) = (self.w - 28.0, font(BUBBLE, 400, self.s));
        let most = w * 0.84;
        let mine = mix(p.bg, p.accent, if p.dark { 0.4 } else { 0.24 });
        let mut y = 4.0;
        for l in &talk.lines {
            let lines = text::wrap(&l.text, f, self.px(most - 26.0), 200);
            let wide = lines.iter().map(|t| measure(t, f)).max().unwrap_or(0) as f32 / self.s;
            let (bw, bh) = ((wide + 28.0).min(most), LINE * lines.len() as f32 + 16.0);
            let x = if l.mine { 14.0 + w - bw } else { 14.0 };
            let back = if l.mine { mine } else { p.card };
            self.put(x, y, bw, bh, Draw::Box { color: back, border: (!l.mine).then_some(p.line), radius: 15.0, hot: None }, None);
            for (i, t) in lines.iter().enumerate() {
                self.text(x + 13.0, y + 8.0 + LINE * i as f32, bw - 20.0, LINE, t, BUBBLE, 400, if l.bad { p.err } else { p.text });
            }
            y += bh + 8.0;
        }
        match talk.doing {
            Doing::Listening => {
                let bw = 96.0;
                self.put(14.0 + w - bw, y, bw, 35.0, Draw::Box { color: p.bg, border: Some(mine), radius: 15.0, hot: None }, None);
                self.put(14.0 + w - bw, y, bw, 35.0, Draw::Text { text: "Listening".into(), font: f, color: p.text_dim, align: Align::Center }, None);
                y += 43.0;
            }
            Doing::Thinking if talk.lines.last().is_none_or(|l| l.mine) => {
                self.put(14.0, y, 58.0, 35.0, Draw::Box { color: p.card, border: Some(p.line), radius: 15.0, hot: None }, None);
                for i in 0..3 {
                    self.put(29.0 + 11.0 * i as f32, y + 14.0, 6.0, 6.0, Draw::Dot { color: p.text_dim }, None);
                }
                y += 43.0;
            }
            _ => {}
        }
        y
    }

    /// Before anything was said: what can be done here.
    fn hints(&mut self, p: &Palette, talk: &Talk, state: &State) -> f32 {
        let (w, f) = (self.w - 28.0, font(BUBBLE, 400, self.s));
        let words = match (state.online, talk.voice, state.mute) {
            (false, ..) => state.status.as_str(),
            (_, true, Some(false)) => "Type, press the microphone and speak, or say \"Okay Nabu\".",
            (_, true, _) => "Type, or press the microphone and speak.",
            _ => "Type what you want to know or have done.",
        };
        let mut y = 26.0;
        for t in text::wrap(words, f, self.px(w - 30.0), 4) {
            self.put(14.0, y, w, LINE, Draw::Text { text: t, font: f, color: p.text_dim, align: Align::Center }, None);
            y += LINE;
        }
        y += 18.0;
        for idea in talk.ideas.iter().filter(|_| state.online) {
            let bw = (measure(idea, f) as f32 / self.s + 32.0).min(w);
            let x = 14.0 + (w - bw) / 2.0;
            self.put(x, y, bw, 36.0, Draw::Box { color: look::key(p), border: None, radius: 18.0, hot: Some(clear(p.text, 0.2)) }, Some(Act::Ask(idea.clone())));
            self.put(x + 10.0, y, bw - 20.0, 36.0, Draw::Text { text: idea.clone(), font: f, color: p.text, align: Align::Center }, None);
            y += 44.0;
        }
        y
    }

    /// The text field and the round button beside it, from `y` on.
    fn field(&mut self, p: &Palette, talk: &Talk, y: f32, typed: bool, online: bool) {
        let w = self.w;
        let back = field_back(p);
        self.put(14.0, y, w - 80.0, 44.0, Draw::Box { color: back, border: Some(mix(p.line, p.text, 0.12)), radius: 22.0, hot: None }, None);
        self.put(30.0, y + 12.0, w - 112.0, 20.0, Draw::Field, None);
        let busy = talk.doing != Doing::Nothing;
        let (icon, act) = match talk.doing {
            Doing::Listening => ("microphone", Act::Listen),
            _ if typed || !talk.voice && !busy => ("send", Act::Ask(String::new())),
            Doing::Thinking => ("stop", Act::Listen),
            Doing::Nothing => ("microphone", Act::Listen),
        };
        let can = online && (typed || talk.voice || busy);
        let (back, color) = match talk.doing {
            _ if !can => (clear(p.text, 0.08), p.text_faint),
            Doing::Listening => (RED, 0x2d0703),
            _ => (p.accent, p.on_accent),
        };
        let x = w - 58.0;
        if talk.doing == Doing::Listening {
            self.put(x, y, 44.0, 44.0, Draw::Halo { color: back }, None);
        }
        self.put(x, y, 44.0, 44.0, Draw::Box { color: back, border: None, radius: 22.0, hot: Some(mix(back, p.text, 0.12)) }, can.then_some(act));
        self.icon(x, y, 44.0, 44.0, icon, 22.0, color);
    }
}

const RED: u32 = 0xff7a6b;

fn field_back(p: &Palette) -> u32 {
    if p.dark {
        p.card
    } else {
        0xffffff
    }
}

fn plan(state: &State, s: f32, p: &Palette, floats: bool, typed: bool) -> Plan {
    let popup = matches!(state.view, View::Grid { .. } | View::Page { alone: None, .. } | View::Notices(_) | View::Assistant(_));
    let (width, height) = if popup { popup_size(state.grid.0, state.grid.1) } else { (W, 0.0) };
    let mut m = Maker::new(s, Zone::Head, width);
    let border = mix(p.line, p.text, 0.04);
    let card = Draw::Box { color: p.card, border: Some(p.line), radius: 7.0, hot: None };
    let quiet = |hot: u32| Draw::Box { color: p.bg, border: None, radius: 6.0, hot: Some(hot) };
    let tint = |lit: bool| {
        if !lit {
            mix(p.card, p.accent, 0.14)
        } else if p.dark {
            0x5a4714
        } else {
            0xffe49a
        }
    };
    let on_tint = |lit: bool| {
        if !lit {
            p.accent
        } else if p.dark {
            AMBER
        } else {
            0x173c85
        }
    };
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
        View::Page { id, name, device, pinned, alone } => {
            match alone {
                None => m.tool(p, 8.0, "arrow-left", Act::Back),
                Some(icon) => m.icon(8.0, 11.0, 36.0, 34.0, icon, 22.0, p.text),
            }
            let power = cards::switch(device).filter(|_| device.available && state.online);
            let mut right = width - 14.0;
            if floats {
                m.tool(p, width - 44.0, "close", Act::Close);
                right -= 36.0;
            }
            if let Some(on) = power {
                right -= 52.0;
                m.put(right, 10.0, 52.0, 36.0, Draw::Switch { on, enabled: true }, Some(Act::Do { device: id.clone(), action: if on { Action::Off } else { Action::On } }));
            }
            if alone.is_none() {
                right -= 38.0;
                m.tool(p, right, if *pinned { "pin-off-outline" } else { "pin-outline" }, Act::PinDevice(id.clone()));
            }
            m.text(50.0, 8.0, right - 58.0, 22.0, name, 15.0, 600, p.text);
            let away = alone.is_some() && !state.online;
            if away {
                m.put(50.0, 34.0, 8.0, 8.0, Draw::Dot { color: status_color }, None);
            }
            let (x, sub) = if away { (63.0, state.status.clone()) } else { (50.0, cards::sub(device)) };
            m.text(x, 29.0, right - 8.0 - x, 18.0, &sub, 12.0, 400, p.text_dim);
            head = 56.0;
        }
        View::Notices(rows) => {
            m.tool(p, 8.0, "arrow-left", Act::Back);
            let mut right = width - 8.0;
            if floats {
                right -= 36.0;
                m.tool(p, right, "close", Act::Close);
            }
            if !rows.is_empty() {
                right -= 38.0;
                m.tool(p, right, "delete-outline", Act::ClearNotices);
            }
            m.text(50.0, 10.0, right - 56.0, 36.0, "Notifications", 15.0, 600, p.text);
            head = HEAD;
        }
        View::Assistant(talk) => {
            m.tool(p, 8.0, "arrow-left", Act::Back);
            let mut right = width - 8.0;
            if floats {
                right -= 36.0;
                m.tool(p, right, "close", Act::Close);
            }
            if !talk.lines.is_empty() {
                right -= 38.0;
                m.tool(p, right, "delete-outline", Act::StartOver);
            }
            if let Some(muted) = state.mute {
                right -= 38.0;
                m.mute(p, right, muted);
            }
            m.text(50.0, 10.0, right - 56.0, 36.0, "Assistant", 15.0, 600, p.text);
            head = HEAD;
        }
        view => {
            m.put(17.0, 24.0, 9.0, 9.0, Draw::Dot { color: status_color }, None);
            let mut tools = vec![("cog-outline", Act::Settings), if floats { ("close", Act::Close) } else { ("power", Act::Quit) }];
            let mut title = state.status.as_str();
            if let View::Empty { home: name } | View::Grid { title: name, .. } = view {
                if state.light == Light::Ok {
                    title = name;
                } else {
                    tools.insert(0, ("refresh", Act::TryAgain));
                }
            }
            if let Some(new) = state.bell {
                tools.insert(0, (if new { "bell-badge-outline" } else { "bell-outline" }, Act::Notices));
            }
            if state.update.is_some() {
                tools.insert(0, ("arrow-up-circle-outline", Act::Update));
            }
            if state.assistant {
                tools.insert(0, ("message-processing", Act::Assistant));
            }
            // (a narrow popup has it on the page of the assistant only)
            let left = width - 8.0 - 38.0 * tools.len() as f32;
            let mute = state.mute.filter(|_| state.light == Light::Ok && left >= 150.0);
            let end = if mute.is_some() { left - 38.0 } else { left };
            let (size, weight) = if state.light == Light::Ok { (15.0, 600) } else { (12.0, 400) };
            m.text(34.0, 10.0, end - 38.0, 36.0, title, size, weight, p.text);
            for (i, (icon, act)) in tools.into_iter().enumerate() {
                m.tool(p, left + i as f32 * 38.0, icon, act);
            }
            if let Some(muted) = mute {
                m.mute(p, end, muted);
            }
            head = HEAD;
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
        View::Empty { .. } => {
            m.put(14.0, y + 4.0, W - 28.0, 146.0, Draw::Box { color: p.card, border: Some(p.line), radius: 18.0, hot: None }, None);
            m.text(30.0, y + 18.0, W - 60.0, 22.0, "Your popup is empty", 15.0, 600, p.text);
            m.text(30.0, y + 41.0, W - 60.0, 18.0, "Put your lights, locks, music and more on it,", 13.0, 400, p.text_dim);
            m.text(30.0, y + 59.0, W - 60.0, 18.0, "wherever you like, in Settings.", 13.0, 400, p.text_dim);
            m.button(p, 30.0, y + 94.0, 124.0, 38.0, "Design it", cards::Face::Chosen, 9.0, Act::Design);
            y += 164.0;
        }
        View::Grid { tiles, .. } => {
            m.grid(p, &state.now(), tiles);
        }
        View::Page { id, device, .. } => {
            let now = state.now();
            // (on a wide popup it stays together in the middle)
            m.w = width.min(W);
            m.dx = (width - m.w) / 2.0;
            y = m.page(p, &now, id, device);
            if let Some(graph) = &state.graph {
                m.put(16.0, y, m.w - 32.0, graph::HEIGHT, Draw::Graph { graph: graph.clone(), color: look::graph(p, id, device) }, None);
                y += graph::HEIGHT + 8.0;
            }
            (m.w, m.dx) = (width, 0.0);
            y += 8.0;
        }
        View::Notices(rows) => {
            let w = width - 28.0;
            for r in rows {
                let (bold, plain) = (font(13.0, 600, s), font(13.0, 400, s));
                let inner = m.px(w - 28.0);
                let title = text::wrap(&r.title, bold, inner, 2);
                let body = text::wrap(&r.text, plain, inner, 8);
                let h = 34.0 + 19.0 * (title.len() + body.len()) as f32 + 8.0;
                let (hot, act) = if r.opens { (Some(p.card_hover), Some(Act::Notice(r.id.clone()))) } else { (None, None) };
                m.put(14.0, y, w, h, Draw::Box { color: p.card, border: Some(p.line), radius: 12.0, hot }, act);
                m.text(28.0, y + 8.0, w - 28.0, 18.0, &r.when, 11.0, 400, p.text_dim);
                let mut at = y + 28.0;
                for (lines, weight, color) in [(&title, 600, p.text), (&body, 400, if title.is_empty() { p.text } else { p.text_dim })] {
                    for l in lines {
                        m.text(28.0, at, w - 28.0, 19.0, l, 13.0, weight, color);
                        at += 19.0;
                    }
                }
                y += h + 8.0;
            }
            if rows.is_empty() {
                m.text(28.0, y + 6.0, w - 28.0, 22.0, "There are no notifications.", 13.0, 400, p.text_dim);
            }
        }
        View::Assistant(talk) => {
            y = if talk.lines.is_empty() && talk.doing == Doing::Nothing { m.hints(p, talk, state) } else { m.bubbles(p, talk) };
        }
        View::Room { row, devices, .. } => {
            let room = cards::Room { name: &row.name, online: state.online, ran: state.ran.as_deref(), art: &state.art };
            y = m.devices(p, &room, devices, y);
            if devices.is_empty() {
                m.text(
                    16.0,
                    y,
                    W - 32.0,
                    30.0,
                    if state.online { "There are no devices in this room." } else { "The devices appear once Home Assistant is reached." },
                    13.0,
                    400,
                    p.text_dim,
                );
                y += 36.0;
            }
            y += 6.0;
        }
    }
    let body = y;

    m.zone = Zone::Foot;
    let mut foot = 0.0;
    // (the popup gets that much higher: what is on it stays as it is)
    let strip = if (popup || matches!(state.view, View::Empty { .. })) && !state.timers.is_empty() { m.timers(p, &state.timers) } else { 0.0 };
    m.dy = strip;
    if let Some(n) = &state.note {
        m.icon(16.0, 5.0, 18.0, 22.0, "alert-circle-outline", 17.0, p.err);
        m.text(40.0, 5.0, width - 56.0, 22.0, n, 12.0, 400, p.err);
        foot += 34.0;
    }
    if let View::Assistant(talk) = &state.view {
        m.field(p, talk, foot + 8.0, typed, state.online);
        foot += FIELD_FOOT;
    }
    if let View::Grid { page, pages, .. } = &state.view {
        // (always as high: the tiles stay where they are)
        foot = FOOT;
        if *pages > 1 && state.note.is_none() {
            let left = (width - *pages as f32 * 20.0) / 2.0;
            for i in 0..*pages {
                let color = if i == *page { p.text } else { mix(p.bg, p.text, 0.28) };
                let x = left + i as f32 * 20.0;
                m.put(x, 7.0, 20.0, 24.0, Draw::Box { color: p.bg, border: None, radius: 0.0, hot: None }, Some(Act::Flip(i)));
                m.put(x + 6.0, 15.0, 8.0, 8.0, Draw::Dot { color }, None);
            }
        }
    }
    // everything a menu would have is here
    let pin = match &state.view {
        View::Room { row, .. } => Some((row.pinned, Act::PinRoom(row.id.clone()))),
        View::Page { id, pinned, alone: Some(_), .. } => Some((*pinned, Act::PinDevice(id.clone()))),
        _ => None,
    };
    if let Some((pinned, act)) = pin {
        let line = Draw::Box { color: p.line, border: None, radius: 0.0, hot: None };
        m.put(0.0, foot, W, 1.0, line, None);
        let (icon, label) = if pinned { ("pin-off-outline", "Unpin") } else { ("pin-outline", "Pin") };
        let mut buttons = vec![(icon, label, act), ("cog-outline", "Settings", Act::Settings)];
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
    foot += strip;
    m.dy = 0.0;
    let mut over = 0.0;
    if let Some(q) = &state.ask {
        m.zone = Zone::Over;
        over = 192.0;
        let w = width.min(W);
        m.dx = (width - w) / 2.0;
        // (it covers everything; where it goes is worked out when the height is known)
        m.put(-m.dx, -4000.0, width, 8000.0, Draw::Dim, Some(Act::NotNow));
        let sheet = Draw::Box { color: p.card, border: Some(p.line), radius: 20.0, hot: None };
        m.put(10.0, 0.0, w - 20.0, over - 10.0, sheet, None);
        m.icon(10.0, 16.0, w - 20.0, 40.0, &q.icon, 34.0, p.warn);
        let f = font(16.0, 600, s);
        let top = if q.more.is_empty() { 64.0 } else { 54.0 };
        m.put(24.0, top, w - 48.0, 26.0, Draw::Text { text: q.text.clone(), font: f, color: p.text, align: Align::Center }, None);
        let f = font(13.0, 400, s);
        m.put(24.0, 79.0, w - 48.0, 22.0, Draw::Text { text: q.more.clone(), font: f, color: p.text_dim, align: Align::Center }, None);
        let bw = (w - 20.0 - 32.0 - 10.0) / 2.0;
        m.button(p, 26.0, 112.0, bw, 46.0, "Cancel", cards::Face::Usual, 12.0, Act::NotNow);
        m.button(p, 36.0 + bw, 112.0, bw, 46.0, &q.yes, cards::Face::Chosen, 12.0, Act::Yes);
    }
    let fixed = popup.then(|| m.px(height + strip));
    let (w, head, body, foot, over) = (m.px(width), m.px(head), m.px(body), m.px(foot), m.px(over));
    let lights = match &state.view {
        View::Grid { tiles, .. } => crate::app::tiles::lights(p, state.online, tiles, head as f32 / s),
        View::Page { id, device, .. } if state.online || windowsill::core::pc::is_own(id) => {
            look::light(p, id, device, width / 2.0, head as f32 / s + 90.0, false).into_iter().collect()
        }
        _ => vec![],
    };
    Plan { els: m.els, w, head, body, foot, fixed, over, lights }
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
    /// Where the mouse is over a graph.
    over: Option<i32>,
    pressed: Option<Act>,
    /// Only shown once the keyboard is used.
    focus: Option<Act>,
    hidden_at: u64,
    /// Dragged away from its icon: it stays at this place until it is closed.
    at: Option<(i32, i32)>,
    /// The popup itself is being dragged: from where on the screen, where it was then, and whether it moved yet.
    moving: Option<(POINT, (i32, i32), bool)>,
    /// The page that is leaving: what was on it, to which side it goes, and since when.
    flip: Option<(Vec<El>, i32, u64)>,
    /// Something is typed into the text field.
    typed: bool,
    /// How loud the user speaks, 0 to 100.
    level: u8,
    /// Turns of the wheel that were not a whole notch yet, and when it flipped last.
    wheel: (i32, u64),
}

/// How long a page takes to come in.
const FLIP_MS: u64 = 190;
const FLIP_TIMER: usize = 7;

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
            Zone::Over => self.h - self.plan.over,
        };
        RECT { top: e.r.top + dy, bottom: e.r.bottom + dy, ..e.r }
    }

    /// How much of the flip is still to come, 1 to 0, and its side.
    fn flipping(&self) -> Option<(f32, i32)> {
        let (_, side, since) = self.flip.as_ref()?;
        let k = 1.0 - mono_ms().saturating_sub(*since) as f32 / FLIP_MS as f32;
        (k > 0.0).then_some((k * k * k, *side))
    }

    fn view_height(&self) -> i32 {
        self.h - self.plan.head - self.plan.foot
    }

    fn max_scroll(&self) -> i32 {
        (self.plan.body - self.view_height()).max(0)
    }

    fn hit(&self, x: i32, y: i32) -> Option<&El> {
        let in_body = y >= self.plan.head && y < self.h - self.plan.foot;
        let asks = self.plan.over > 0;
        self.plan.els.iter().rev().find(|e| e.act.is_some() && asks == (e.zone == Zone::Over) && (e.zone != Zone::Body || in_body) && inside(&self.spot(e), x, y))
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
        let Draw::Slider { low, .. } = e.draw else {
            return None;
        };
        let (r, low) = (e.r, low as f32);
        let k = (8.0 * self.s) as i32;
        let (l, w) = (r.left + k, r.right - r.left - 2 * k);
        Some((low + (x - l) as f32 / w as f32 * (100.0 - low)).round().clamp(low, 100.0) as u8)
    }

    /// The background, from `y` on, as wide as the window.
    fn behind(&self, dc: HDC, y: i32, h: i32) {
        let (w, s) = (self.plan.w, self.s);
        fill(dc, rect(0, y, w, h), colorref(self.pal.bg));
        if self.plan.lights.is_empty() {
            return;
        }
        let g = G::new(dc);
        g.only(Some((0, y, w, h)));
        for l in &self.plan.lights {
            g.light(l.x * s, l.y * s, l.r * s, l.color, l.k);
        }
        g.only(None);
    }

    fn paint(&self, dc: HDC) {
        let p = &self.pal;
        let s = self.s;
        self.behind(dc, 0, self.h);
        let is = |x: &Option<Act>, e: &El| matches!((x, &e.act), (Some(a), Some(b)) if same(a, b));
        for zone in [Zone::Body, Zone::Head, Zone::Foot, Zone::Over] {
            // GDI+ and GDI do not agree on the clip region: text of the body may have gone past it
            if zone == Zone::Head {
                unsafe {
                    SelectClipRgn(dc, None);
                }
                self.behind(dc, 0, self.plan.head);
                self.behind(dc, self.h - self.plan.foot, self.plan.foot);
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
            // (while a page comes in, the one before it leaves beside it)
            let flip = self.flipping().filter(|_| zone == Zone::Body);
            let (dx, gone) = match flip {
                Some((k, side)) => ((k * (side * self.plan.w) as f32) as i32, self.flip.as_ref().map_or(&[][..], |f| &f.0[..])),
                None => (0, &[][..]),
            };
            let side = flip.map_or(0, |f| f.1);
            let all = gone.iter().map(|e| (e, dx - side * self.plan.w)).chain(self.plan.els.iter().filter(|e| e.zone == zone).map(|e| (e, dx)));
            for (e, dx) in all {
                let mut r = self.spot(e);
                (r.left, r.right) = (r.left + dx, r.right + dx);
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
                        // (what has the color of the background is not seen: there may be light behind it)
                        if c != p.bg || border.is_some() {
                            g.round_rect(r.left, r.top, w, h.max(1), radius * s, c, 255);
                        }
                        if let Some(b) = border {
                            g.round_outline(r.left, r.top, w, h, radius * s, *b, s.max(1.0).floor());
                        }
                    }
                    Draw::Tile { color, radius, raised, glow } => {
                        let rs = radius * s;
                        if *raised {
                            let e = look::relief(p, *color);
                            if let Some(c) = glow {
                                g.round_soft(r.left, r.top, w, h, rs, *c, look::HALO.0 * s, look::HALO.1);
                            }
                            let (down, blur, dark) = e.shadow;
                            g.round_soft(r.left, r.top + (down * s).round() as i32, w, h, rs, 0x000000, blur * s, dark);
                            let line = s.max(1.0).floor() as i32;
                            g.round_blend(r.left, r.top, w, h, rs, mix(e.top, e.edge & 0xffffff, 1.0 - (e.edge >> 24) as f32 / 255.0), e.bottom);
                            g.round_blend(r.left, r.top + line, w, h - line, rs, e.top, e.bottom);
                        } else {
                            g.round_rect(r.left, r.top, w, h, rs, *color, 255);
                        }
                        if hot {
                            g.round_rect(r.left, r.top, w, h, radius * s, if p.dark { 0xffffff } else { 0x000000 }, if is(&self.pressed, e) { 34 } else { 16 });
                        }
                    }
                    Draw::Icon { name, color, size } => {
                        let px = glyph::premultiplied(name, *size as u32, 1.0, *color);
                        g.image(&px, *size, *size, r.left + (w - size) / 2, r.top + (h - size) / 2);
                    }
                    Draw::Dim => {
                        let r = rect(0, 0, self.plan.w, self.h);
                        g.round_rect(r.left, r.top, r.right, r.bottom, 0.0, 0x000000, if p.dark { 150 } else { 90 });
                    }
                    // (Windows draws it)
                    Draw::Field => {}
                    Draw::Halo { color } => {
                        let r = w as f32 / 2.0 + (3.0 + 6.0 * self.level as f32 / 100.0) * s;
                        g.circle(cx, cy, r, mix(p.bg, *color, 0.32));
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
                    Draw::Graph { graph, color } => graph::paint(&g, dc, r, s, p, *color, graph, self.over),
                    Draw::Picture { art, radius, shade } => {
                        g.image(&art.cut(w as u32, h as u32, (radius * s).round() as u32, *shade), w, h, r.left, r.top);
                        if hot && e.act.is_some() {
                            g.round_rect(r.left, r.top, w, h, radius * s, 0xffffff, if is(&self.pressed, e) { 34 } else { 16 });
                        }
                    }
                    Draw::Slider { level, low, track, fill } => {
                        let k = 8.0 * s;
                        let (l, len) = (r.left as f32 + k, w as f32 - 2.0 * k);
                        let x = l + len * (*level as f32 - *low as f32).max(0.0) / (100 - *low) as f32;
                        let th = (6.0 * s).round() as i32;
                        let y = cy as i32 - th / 2;
                        g.round_rect(l as i32, y, len as i32, th, th as f32 / 2.0, *track, 255);
                        g.round_rect(l as i32, y, (x - l) as i32, th, th as f32 / 2.0, *fill, 255);
                        g.circle(x, cy, if hot { 9.0 * s } else { k }, 0xffffff);
                        g.ring(x, cy, if hot { 9.0 * s } else { k }, clear(0x000000, 0.25), s);
                    }
                    Draw::Tall { level, back, fill, radius, .. } => {
                        g.round_level(r.left, r.top, w, h, radius * s, *back, *fill, *level as f32 / 100.0);
                        if *level < 100 {
                            g.round_outline(r.left, r.top, w, h, radius * s, if hot { p.text_faint } else { p.line }, s.max(1.0).floor());
                        }
                    }
                    Draw::Swatch { color, chosen } => {
                        g.circle(cx, cy, 11.0 * s, look::tone(*color));
                        if *chosen {
                            g.ring(cx, cy, 14.0 * s, p.text, 2.0 * s);
                        } else {
                            g.ring(cx, cy, 11.0 * s, if hot { p.text } else { clear(p.text, 0.25) }, s);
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
        if self.max_scroll() > 0 && self.plan.over == 0 {
            let view = self.view_height();
            let bar = (view * view / self.plan.body).max((24.0 * s) as i32);
            let y = self.plan.head + (view - bar) * self.scroll / self.max_scroll();
            let bw = (3.0 * s).round() as i32;
            G::new(dc).round_rect(self.plan.w - bw - (3.0 * s) as i32, y, bw, bar, bw as f32 / 2.0, p.text_faint, 160);
        }
    }

    /// The window for what is in it now.
    fn place(&mut self) -> Rect {
        let w = (popup_size(self.state.grid.0, self.state.grid.1).0 * self.s) as i32;
        // (where it was dragged to: the screen that has most of its top)
        let near = self.at.map_or(self.anchor, |(x, y)| Rect::new(x, y, w, w / 4));
        let mon = crate::app::sys::monitors()
            .into_iter()
            .filter(|m| m.full.intersects(&near))
            .max_by_key(|m| m.full.overlap_area(&near))
            .unwrap_or_else(|| crate::app::sys::monitor_for(""));
        self.s = crate::app::sys::scale_at(mon.work);
        self.plan = plan(&self.state, self.s, &self.pal, self.at.is_some(), self.typed);
        let edge = (EDGE * self.s) as i32;
        // (a small screen: everything on the popup gets smaller, so that all of it is there)
        if let Some(h) = self.plan.fixed {
            let k = ((mon.work.h - 2 * edge) as f32 / h as f32).min((mon.work.w - 2 * edge) as f32 / self.plan.w as f32);
            if k < 1.0 {
                self.s *= k;
                self.plan = plan(&self.state, self.s, &self.pal, self.at.is_some(), self.typed);
            }
        }
        let want = self.plan.fixed.unwrap_or(self.plan.head + self.plan.body + self.plan.foot).max(self.plan.over);
        let r = match self.at {
            // (the same place, unless it would stick out below)
            Some((x, y)) => {
                let (w, h) = (self.plan.w, want.min(mon.work.h));
                Rect::new(x.clamp(mon.work.x, (mon.work.right() - w).max(mon.work.x)), y.clamp(mon.work.y, mon.work.bottom() - h), w, h)
            }
            None => flyout_rect(self.anchor, mon.work, self.plan.w, want, edge),
        };
        self.h = r.h;
        self.scroll = self.scroll.clamp(0, self.max_scroll());
        r
    }

    /// To the page after or before this one, if there is one.
    fn beside(&self, next: bool) -> Option<Act> {
        let View::Grid { page, pages, .. } = self.state.view else {
            return None;
        };
        let to = if next { page + 1 } else { page.checked_sub(1)? };
        (to < pages && self.plan.over == 0).then_some(Act::Flip(to))
    }

    /// Moves the keyboard's place through everything that can be pressed.
    fn step(&mut self, back: bool) {
        let mut acts: Vec<Act> = vec![];
        let asks = self.plan.over > 0;
        for e in self.plan.els.iter().filter(|e| asks == (e.zone == Zone::Over) && !matches!(e.draw, Draw::Dim)) {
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

/// A picture of one tile for Settings: its size, and premultiplied pixels.
pub fn picture(t: &TileView, now: &Now, pal: &Palette, s: f32) -> (i32, i32, Vec<u32>) {
    let (columns, rows) = t.size.cells();
    let (w, h) = grid_size(columns, rows);
    let mut m = Maker::new(s, Zone::Head, W);
    let (left, top) = (crate::app::tiles::LEFT, crate::app::tiles::TOP);
    m.one(pal, now, t, (0.0, 0.0));
    let (w, h) = (m.px(w - 2.0 * left), m.px(h - top));
    let plan = Plan { els: m.els, w, head: h, body: 0, foot: 0, fixed: None, over: 0, lights: vec![] };
    let state = State {
        mates: vec![],
        song: None,
        grid: (0, 0),
        view: View::Welcome,
        online: now.online,
        light: Light::Ok,
        status: String::new(),
        note: None,
        bell: None,
        update: None,
        ask: None,
        assistant: false,
        mute: None,
        ran: None,
        art: vec![],
        graph: None,
        timers: vec![],
    };
    let mut p = Panel {
        hwnd: HWND::default(),
        state,
        pal: *pal,
        s,
        icon: 0,
        anchor: Rect::default(),
        plan,
        h,
        scroll: 0,
        hover: None,
        over: None,
        pressed: None,
        focus: None,
        hidden_at: 0,
        at: None,
        moving: None,
        flip: None,
        typed: !field::is_empty(),
        level: 0,
        wheel: (0, 0),
    };
    // painted on black and on white: the difference is what shows through
    let mut on = |back: u32| {
        p.pal.bg = back;
        crate::app::gdi::pixels(w, h, |dc| p.paint(dc))
    };
    let (black, white) = (on(0), on(0xffffff));
    let px = black.iter().zip(&white).map(|(b, w)| {
        let a = 255 - ((w >> 8 & 0xff) as i32 - (b >> 8 & 0xff) as i32).clamp(0, 255) as u32;
        a << 24 | [16, 8, 0].iter().fold(0, |c, s| c | (b >> s & 0xff).min(a) << s)
    });
    (w, h, px.collect())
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
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, PCWSTR(c.as_ptr()), PCWSTR(t.as_ptr()), WS_POPUP | WS_CLIPCHILDREN, 0, 0, 10, 10, None, None, hinst, None)
            .expect("panel");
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
/// keyboard. `quiet`: beside the icon, but the keyboard stays where it is, too.
pub fn show(state: State, icon: u32, at: Option<(i32, i32)>, quiet: bool) {
    let hwnd = window();
    let anchor = crate::app::tray::icon_rect(icon).unwrap_or_else(|| {
        let m = crate::app::sys::monitor_for("").work;
        Rect::new(m.right() - 40, m.bottom() + 4, 24, 24)
    });
    let pal = look::popup(&theme::palette());
    theme_frame(hwnd, &pal);
    let plan = Plan { els: vec![], w: 0, head: 0, body: 0, foot: 0, fixed: None, over: 0, lights: vec![] };
    let mut p = Panel {
        hwnd,
        state,
        pal,
        s: 1.0,
        icon,
        anchor,
        plan,
        h: 0,
        scroll: 0,
        hover: None,
        over: None,
        pressed: None,
        focus: None,
        hidden_at: 0,
        at,
        moving: None,
        flip: None,
        typed: !field::is_empty(),
        level: 0,
        wheel: (0, 0),
    };
    let r = p.place();
    PANEL.with(|x| *x.borrow_mut() = Some(p));
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, r.x, r.y, r.w, r.h, if at.is_some() || quiet { SWP_SHOWWINDOW | SWP_NOACTIVATE } else { SWP_SHOWWINDOW });
        put_field();
        if at.is_some() || quiet {
            return;
        }
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
    }
}

/// Puts the text field where the plan has it, or takes it away.
fn put_field() {
    let where_ = with(|p| {
        let r = p.plan.els.iter().find(|e| matches!(e.draw, Draw::Field)).map(|e| p.spot(e));
        (p.hwnd, r, font(BUBBLE, 400, p.s), p.pal.text, field_back(&p.pal))
    });
    if let Some((h, r, f, color, back)) = where_ {
        field::place(h, r, f, color, back);
    }
}

/// The keyboard is with it.
pub fn is_active() -> bool {
    is_open() && PANEL.with(|p| p.borrow().as_ref().is_some_and(|p| unsafe { GetForegroundWindow() } == p.hwnd))
}

/// The mouse is on it.
pub fn pointed_at() -> bool {
    let (mut pt, mut r) = (POINT::default(), RECT::default());
    let h = PANEL.with(|p| p.borrow().as_ref().map(|p| p.hwnd));
    h.is_some_and(|h| unsafe { GetCursorPos(&mut pt).is_ok() && GetWindowRect(h, &mut r).is_ok() } && inside(&r, pt.x, pt.y))
}

pub fn level(l: u8) {
    let h = with(|p| {
        p.level = l;
        p.hwnd
    });
    if let Some(h) = h {
        unsafe {
            let _ = InvalidateRect(h, None, false);
        }
    }
}

/// Shows something newer in the open panel.
pub fn update(state: State) {
    let place = PANEL.with(|x| {
        let mut x = x.borrow_mut();
        let p = x.as_mut()?;
        if !unsafe { IsWindowVisible(p.hwnd) }.as_bool() || (p.state == state && p.pal == look::popup(&theme::palette())) {
            return None;
        }
        let which = |s: &State| match &s.view {
            View::Notices(_) => (5, String::new()),
            View::Assistant(_) => (7, String::new()),
            View::Welcome => (0, String::new()),
            View::Grid { .. } => (1, String::new()),
            View::Empty { .. } => (3, String::new()),
            View::Page { id, alone, .. } => (if alone.is_some() { 6 } else { 2 }, id.clone()),
            View::Room { row, .. } => (4, row.id.clone()),
        };
        if which(&p.state) != which(&state) {
            (p.scroll, p.hover, p.pressed) = (0, None, None);
            p.focus = None;
            p.flip = None;
        }
        if state.ask.is_some() != p.state.ask.is_some() {
            (p.hover, p.pressed, p.focus) = (None, None, None);
        }
        if let (View::Assistant(new), old) = (&state.view, &p.state.view) {
            let same = matches!(old, View::Assistant(old) if old.lines == new.lines && old.doing == new.doing);
            if !same {
                // (what was said last is in view)
                (p.scroll, p.level) = (i32::MAX / 4, 0);
            }
        }
        // (not while it is dragged: it would jump back)
        let still = p.moving.is_none_or(|m| !m.2);
        let turned = match (&p.state.view, &state.view) {
            (View::Grid { page: a, .. }, View::Grid { page: b, .. }) if a != b && moves() => Some(if b > a { 1 } else { -1 }),
            _ => None,
        };
        p.state = state;
        p.pal = look::popup(&theme::palette());
        let old = std::mem::take(&mut p.plan.els);
        let r = p.place();
        if let Some(side) = turned {
            p.flip = Some((old.into_iter().filter(|e| e.zone == Zone::Body).collect(), side, mono_ms()));
            (p.hover, p.focus) = (None, None);
            unsafe {
                SetTimer(p.hwnd, FLIP_TIMER, 12, None);
            }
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
        put_field();
    }
}

/// Whether Windows is set to show animations.
fn moves() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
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
        (p.hover, p.pressed, p.moving, p.flip) = (None, None, None, None);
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

/// Test hook: as if the mouse was there, over a graph.
pub fn point_at(x: i32) {
    with(|p| p.over = Some(x));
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
                if let Some(a @ Act::Slide { device, .. }) = p.pressed.clone().as_ref() {
                    slide = p.level_at(a, x, y).map(|level| Act::Slide { device: device.clone(), level, done: false });
                    return false;
                }
                let h = p.hit(x, y).and_then(|e| e.act.clone());
                let on_graph = p.plan.over == 0 && p.plan.els.iter().any(|e| matches!(e.draw, Draw::Graph { .. }) && inside(&p.spot(e), x, y));
                let over = on_graph.then_some(x);
                let changed = h != p.hover || over != p.over;
                (p.hover, p.over) = (h, over);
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
            with(|p| (p.hover, p.over) = (None, None));
            again();
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let act = with(|p| {
                p.focus = None;
                p.pressed = p.hit(x, y).and_then(|e| e.act.clone());
                if p.pressed.is_none() && p.plan.over == 0 {
                    // the free space of the popup is its handle
                    let (mut pt, mut r) = (POINT::default(), RECT::default());
                    let _ = GetCursorPos(&mut pt);
                    let _ = GetWindowRect(hwnd, &mut r);
                    p.moving = Some((pt, (r.left, r.top), false));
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
                match p.pressed.take()? {
                ref a @ Act::Slide { ref device, .. } => p.level_at(a, x, y).map(|level| Act::Slide { device: device.clone(), level, done: true }),
                // (what the button does now: a report may have come since it was pressed)
                a => p.hit(x, y).and_then(|e| e.act.clone()).filter(|b| same(&a, b)),
                }
            });
            let _ = ReleaseCapture();
            if let Some(r) = place {
                let _ = SetWindowPos(hwnd, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE);
                put_field();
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
                View::Grid { tiles, .. } if p.pressed.is_none() && p.plan.over == 0 && y >= p.plan.head && y < p.h - p.plan.foot => {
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
            with(|p| (p.pressed, p.moving) = (None, None));
            again();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = (wp.0 >> 16 & 0xffff) as i16 as i32;
            let act = with(|p| {
                if p.pressed.is_some() || p.moving.is_some() || p.plan.over > 0 {
                    return None;
                }
                if let View::Grid { page, pages, .. } = p.state.view {
                    // a notch is a page, and a quick turn does not run through all of them
                    let now = mono_ms();
                    if (p.wheel.0 > 0) != (delta > 0) {
                        p.wheel.0 = 0;
                    }
                    p.wheel.0 += delta;
                    if p.wheel.0.abs() < 120 || now < p.wheel.1 + 160 {
                        return None;
                    }
                    let to = if p.wheel.0 < 0 { page + 1 } else { page.saturating_sub(1) };
                    p.wheel = (0, now);
                    return (to != page && to < pages).then_some(Act::Flip(to));
                } else {
                    p.scroll = (p.scroll - delta * (60.0 * p.s) as i32 / 120).clamp(0, p.max_scroll());
                }
                None
            });
            again();
            if let Some(Some(a)) = act {
                push(Cmd::Panel(a));
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let act = with(|p| match wp.0 as u32 {
                0x1B => Some(match p.state.view {
                    _ if p.plan.over > 0 => Act::NotNow,
                    View::Page { alone: None, .. } | View::Assistant(_) => Act::Back,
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
                    _ => p.beside(key == 0x27),
                },
                0x21 | 0x22 if !matches!(p.state.view, View::Grid { .. }) => {
                    let far = p.view_height() * 4 / 5 * if wp.0 == 0x22 { 1 } else { -1 };
                    p.scroll = (p.scroll + far).clamp(0, p.max_scroll());
                    None
                }
                0x21 | 0x22 => p.beside(wp.0 == 0x22),
                0x0D if p.focus.is_none() && matches!(p.state.view, View::Assistant(_)) => p.typed.then(|| Act::Ask(String::new())),
                0x0D | 0x20 => p.focus.as_ref().and_then(|f| p.find(f)).and_then(|e| e.act.clone()).filter(|a| !matches!(a, Act::Slide { .. })),
                _ => None,
            });
            again();
            if let Some(Some(a)) = act {
                push(Cmd::Panel(a));
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == FLIP_TIMER => {
            let done = with(|p| {
                let done = p.flipping().is_none();
                if done {
                    p.flip = None;
                }
                done
            });
            if done != Some(false) {
                let _ = KillTimer(hwnd, FLIP_TIMER);
            }
            again();
            LRESULT(0)
        }
        // something was typed
        WM_COMMAND if wp.0 >> 16 == EN_CHANGE as usize => {
            let typed = !field::is_empty();
            with(|p| {
                p.focus = None;
                if p.typed != typed {
                    p.typed = typed;
                    p.place();
                }
            });
            again();
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => field::colors(HDC(wp.0 as *mut _)),
        WM_SETFOCUS => {
            field::focus();
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // (it stays behind a menu of its own)
            if (wp.0 & 0xffff) as u32 != WA_INACTIVE {
                let _ = SetFocus(hwnd);
            } else if !crate::app::tray::menu_open() {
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
