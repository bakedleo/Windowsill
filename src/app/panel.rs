//! The popup beside the clock: the tiles, one of their devices, a room, the notifications or the assistant.
//!
//! What it shows is laid out as a list of `El`ements; painting, clicking and the keyboard all work from
//! that one list. A click leaves here as an `Act`.

use crate::app::cards;
use crate::app::field;
use crate::app::frame;
use crate::app::gdi::Buffer;
use crate::app::graph::{self, Graph};
use crate::app::hand::{Carry, Hand};
use crate::app::lists::{List, Shown};
use crate::app::live::Line as LiveLine;
use crate::app::look;
use crate::app::pictures::Art;
use crate::app::sheet::{inside, same, El, Grip, Plan, Sheet};
pub use crate::app::sheet::{Draw, Maker, Zone};
use crate::app::sys::{mono_ms, wide};
use crate::app::text::{self, colorref, font, measure, Align};
use crate::app::theme::{self, Palette};
use crate::app::tiles::{grid_size, Mate, Now, TileView};
use crate::app::ui_queue::{push, Cmd};
use crate::app::weather::Forecast;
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
use windowsill::core::button::is_button;
use windowsill::core::chat::{Doing, Line};
use windowsill::core::hand::{Lies, Spot, Table};
use windowsill::core::pc::is_own;
use windowsill::core::place::{flyout_rect, Rect};
use windowsill::core::protocol::{Action, Device};
use windowsill::core::settings::Bar;
use windowsill::core::tiles::Style;

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// A button beside a running timer.
    Timer(String, windowsill::core::timers::Do),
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
    /// What a camera sees, in a window of its own.
    Camera(String),
    /// Settings, where the popup is designed.
    Design,
    /// On a notification.
    Note(crate::app::notes::Do),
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
    /// An arrow key on a slider that is at `level`.
    Nudge {
        device: String,
        level: u8,
        up: bool,
    },
    /// Minus or plus beside a temperature or a number.
    Step {
        device: String,
        up: bool,
    },
    /// Opens a list beside what was clicked, or closes it.
    List(List),
    /// What was chosen on the card of a tile: a monitor, or whose settings.
    Monitor {
        tile: String,
        id: String,
    },
    Way {
        tile: String,
        way: windowsill::core::picture::Way,
    },
    /// The answers to a question. "NotNow" closes any list.
    Yes,
    NotNow,
    /// A card is held over the table, so high (None: over the hand), or was put down there.
    Lay {
        device: String,
        across: u8,
        high: Option<u8>,
        done: bool,
    },
    /// The table becomes a card.
    Keep,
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
    /// What was understood so far of what is being said.
    pub hearing: String,
    /// It understands speech.
    pub voice: bool,
    /// What could be asked.
    pub ideas: Vec<String>,
    /// For each line the devices in it that can be set there.
    pub live: Vec<Vec<LiveWord>>,
}

/// The value of a device in an answer of the assistant. It can be clicked, and dragged like a slider.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveWord {
    /// Where it is in the text. None: below it, with the name.
    pub at: Option<std::ops::Range<usize>>,
    pub name: String,
    pub text: String,
    /// (as for its tile)
    pub hue: (u32, u32),
    pub tap: Option<Act>,
    /// The slider, where it stands, its low end, and how many pixels the mouse goes for all of it.
    pub slide: Option<(Act, u8, u8, f32)>,
    pub on: bool,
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
        /// It is a page of cards.
        hand: Option<Hand>,
    },
    Page {
        id: String,
        name: String,
        device: Device,
    },
    Notices(Vec<NoticeRow>),
    Assistant(Talk),
    /// The room that a notification is about.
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
    pub text: String,
    /// What it is about, if the question itself does not say it.
    pub more: String,
    pub yes: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    /// Columns and rows of the popup.
    pub grid: (usize, usize),
    /// The style of the popup itself.
    pub style: Style,
    /// How large everything on it is: 1 is as large as Windows makes everything.
    pub scale: f32,
    /// On the other side of the screen, away from the mouse.
    pub aside: bool,
    pub view: View,
    pub online: bool,
    pub light: Light,
    pub status: String,
    /// Something that went wrong with the last click.
    pub note: Option<String>,
    /// A newer version to change to.
    pub update: Option<String>,
    pub list: Option<Shown>,
    /// The assistant can be used.
    pub assistant: bool,
    /// The text box for it among the tiles: above them, or below. None: there is none.
    pub bar: Option<Bar>,
    /// The popup has so many pages.
    pub pages: usize,
    /// It can be spoken to.
    pub voice: bool,
    /// Whether listening for "Okay Nabu" is muted. None: it is not on.
    pub mute: Option<bool>,
    /// Whether there are new notifications. None: there are none at all.
    pub bell: Option<bool>,
    /// The scene or button that was just pressed.
    pub ran: Option<String>,
    /// Covers of what the media players play, and what the cameras see.
    pub art: Vec<(String, Arc<Art>)>,
    /// How old the pictures of the cameras are.
    pub ages: Vec<(String, String)>,
    /// The speakers that can play together with those on the screen.
    pub mates: Vec<(String, Vec<Mate>)>,
    /// Where the songs are, and how long they are.
    pub songs: Vec<(String, (u32, u32))>,
    /// The last day of the sensor whose page is open.
    pub graph: Option<Arc<Graph>>,
    /// What the weather service whose page is open expects.
    pub forecast: Option<Arc<Forecast>>,
    pub timers: Vec<windowsill::core::timers::Row>,
    /// Live cards.
    pub lines: Vec<LiveLine>,
}

impl State {
    /// How high the lower end of the popup is.
    fn foot(&self) -> f32 {
        match self.bar {
            // (what went wrong is said where the dots are)
            Some(Bar::Bottom) if self.pages > 1 || self.note.is_some() => BOX + DOTS,
            Some(Bar::Bottom) => BOX + NO_DOTS,
            _ => FOOT,
        }
    }

    fn now(&self) -> Now<'_> {
        Now { online: self.online, ran: self.ran.as_deref(), art: &self.art, ages: &self.ages, mates: &self.mates, songs: &self.songs }
    }
}

pub const AMBER: u32 = 0xffd76a;

/// Width of a room's panel, and of the popup with four columns.
pub const W: f32 = 362.0;
const HEAD: f32 = 54.0;
const FOOT: f32 = 38.0;
/// The text box above the tiles, with as much space to them as they have between them.
const BAR: f32 = 50.0;
/// The same below them, and then the dots of the pages, or only an edge.
const BOX: f32 = 54.0;
const DOTS: f32 = 32.0;
const NO_DOTS: f32 = 14.0;
/// From the popup to the edges of the screen.
const EDGE: f32 = 12.0;

/// Width and height of the popup.
pub fn popup_size(columns: usize, rows: usize) -> (f32, f32) {
    let (w, h) = grid_size(columns, rows);
    (w, HEAD + h + FOOT)
}

/// The switch for listening for "Okay Nabu": crossed out and red while it is muted.
fn mute(p: &Palette, muted: bool) -> (&'static str, u32, Act) {
    let (icon, color) = if muted { ("microphone-off", p.err) } else { ("microphone", p.text) };
    (icon, color, Act::Mute)
}

/// The most timers that are shown; the others wait their turn.
const TIMERS: usize = 3;
const LINES: usize = 2;

impl Maker {
    /// Live cards, one below the other, and the running timers. Returns the height.
    fn strip(&mut self, p: &Palette, lines: &[LiveLine], timers: &[windowsill::core::timers::Row]) -> f32 {
        let w = self.w - 28.0;
        let mut y = 6.0;
        for (i, l) in lines.iter().take(LINES).enumerate() {
            self.put(14.0, y, w, 58.0, Draw::Box { color: p.card, border: Some(p.line), radius: 14.0, hot: Some(p.card_hover) }, Some(l.act.clone()));
            self.icon(26.0, y, 24.0, if l.part.is_some() || !l.below.is_empty() { 38.0 } else { 58.0 }, &l.icon, 22.0, l.color);
            let f = font(14.0, 650, self.s);
            let short = measure(&l.short, f) as f32 / self.s + 4.0;
            let title = if i + 1 == LINES && lines.len() > LINES { format!("{} (+{} more)", l.title, lines.len() - LINES) } else { l.title.clone() };
            let one = if l.part.is_some() || !l.below.is_empty() { 24.0 } else { 44.0 };
            self.text(60.0, y + 7.0, w - 68.0 - short, one, &title, 13.5, 400, p.text);
            self.put(w - short, y + 7.0, short, one, Draw::Text { text: l.short.clone(), font: f, color: p.text, align: Align::Right }, None);
            if let Some(part) = l.part {
                self.put(60.0, y + 39.0, w - 60.0, 6.0, Draw::Box { color: mix(p.card, p.text, 0.16), border: None, radius: 3.0, hot: None }, None);
                if part > 0.0 {
                    self.put(60.0, y + 39.0, ((w - 60.0) * part).max(6.0), 6.0, Draw::Box { color: l.color, border: None, radius: 3.0, hot: None }, None);
                }
            } else if !l.below.is_empty() {
                self.text(60.0, y + 30.0, w - 64.0, 20.0, &l.below, 12.5, 400, p.text_dim);
            }
            y += 64.0;
        }
        self.timers(p, timers, y)
    }

    fn timers(&mut self, p: &Palette, rows: &[windowsill::core::timers::Row], mut y: f32) -> f32 {
        use windowsill::core::timers::Do;
        let w = self.w - 28.0;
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
        let last = talk.live.iter().rposition(|l| l.iter().any(|w| w.slide.is_some()));
        for (i, l) in talk.lines.iter().enumerate() {
            if let Some(live) = talk.live.get(i).filter(|l| !l.is_empty()) {
                y += self.answer(p, &l.text, live, y, most) + 8.0;
                if last == Some(i) {
                    self.text(24.0, y - 5.0, w - 10.0, 16.0, "Drag a colored word to change it.", 11.0, 400, p.text_dim);
                    y += 16.0;
                }
                continue;
            }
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
        if !talk.hearing.is_empty() {
            // (paler and without a filling: it is not final)
            let lines = text::wrap(&talk.hearing, f, self.px(most - 26.0), 200);
            let wide = lines.iter().map(|t| measure(t, f)).max().unwrap_or(0) as f32 / self.s;
            let (bw, bh) = ((wide + 28.0).min(most), LINE * lines.len() as f32 + 16.0);
            let x = 14.0 + w - bw;
            self.put(x, y, bw, bh, Draw::Box { color: p.bg, border: Some(mine), radius: 15.0, hot: None }, None);
            for (i, t) in lines.iter().enumerate() {
                self.text(x + 13.0, y + 8.0 + LINE * i as f32, bw - 20.0, LINE, t, BUBBLE, 400, p.text_dim);
            }
            y += bh + 8.0;
        }
        match talk.doing {
            Doing::Listening if talk.hearing.is_empty() => {
                let bw = 96.0;
                self.put(14.0 + w - bw, y, bw, 35.0, Draw::Box { color: p.bg, border: Some(mine), radius: 15.0, hot: None }, None);
                self.put(14.0 + w - bw, y, bw, 35.0, Draw::Text { text: "Listening".into(), font: f, color: p.text_dim, align: Align::Center }, None);
                y += 43.0;
            }
            Doing::Thinking if !talk.hearing.is_empty() || talk.lines.last().is_none_or(|l| l.mine) => {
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
    fn field(&mut self, p: &Palette, style: Style, (doing, voice): (Doing, bool), y: f32, typed: bool, online: bool) {
        let busy = doing != Doing::Nothing;
        let (icon, act) = match doing {
            Doing::Listening => ("microphone", Act::Listen),
            _ if typed || !voice && !busy => ("send", Act::Ask(String::new())),
            Doing::Thinking => ("stop", Act::Listen),
            Doing::Nothing => ("microphone", Act::Listen),
        };
        let can = online && (typed || voice || busy);
        let lit = (can && doing == Doing::Listening).then_some((RED, 0x2d0703));
        self.typing(p, style, y, icon, lit, can.then_some(act));
    }
}

impl Maker {
    /// The same among the tiles. (A list in front of it covers it, which a real text box would not let happen.)
    fn ask_bar(&mut self, p: &Palette, state: &State, y: f32, typed: bool) {
        self.field(p, state.style, (Doing::Nothing, state.voice), y, typed, state.online);
        if state.list.is_some() {
            if !typed {
                self.hint_for_typing(p, state.style);
            }
            self.els.retain(|e| !matches!(e.draw, Draw::Field));
        }
    }
}

const RED: u32 = 0xff7a6b;

fn plan(state: &State, s: f32, p: &Palette, floats: bool, typed: bool) -> Plan {
    let popup = matches!(state.view, View::Grid { .. } | View::Page { .. } | View::Notices(_) | View::Assistant(_));
    let (width, height) = if popup { popup_size(state.grid.0, state.grid.1) } else { (W, 0.0) };
    let height = height - FOOT + state.foot() + if state.bar == Some(Bar::Top) { BAR } else { 0.0 };
    let mut m = Maker::new(s, Zone::Head, width);
    let border = mix(p.line, p.text, 0.04);
    let card = Draw::Box { color: p.card, border: Some(p.line), radius: 7.0, hot: None };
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
    // (the top bar has colors of its own in one style)
    let below = p;
    let above = frame::above(p, state.style);
    let p = &above;
    m.sign_all(p, state.style);
    let status_color = match state.light {
        Light::Ok => p.ok,
        Light::Busy => p.warn,
        Light::Bad => p.err,
    };
    let back = ("arrow-left", p.text, Act::Back);
    // (where the name beside it begins)
    let after = if frame::seen(state.style) { 58.0 } else { 50.0 };
    let close = ("close", p.text, Act::Close);
    let head;
    match &state.view {
        View::Room { row, .. } => {
            m.tools(p, state.style, 8.0, vec![back]);
            let x = after;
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
                m.put(edge - 90.0, 12.0, 74.0, 36.0, Draw::Text { text: "All Off".into(), font: f, color: p.text, align: Align::Center }, None);
            }
            if floats {
                m.tools(p, state.style, W - 44.0, vec![close]);
            }
            head = 58.0;
        }
        View::Page { name, device, .. } => {
            m.tools(p, state.style, 8.0, vec![back]);
            let mut right = width - 14.0;
            if floats {
                m.tools(p, state.style, width - 44.0, vec![close]);
                right -= 36.0;
            }
            m.text(after, 8.0, right - after - 8.0, 22.0, name, 15.0, 600, p.text);
            m.text(after, 29.0, right - after - 8.0, 18.0, &cards::sub(device), 12.0, 400, p.text_dim);
            head = 56.0;
        }
        View::Notices(rows) => {
            m.tools(p, state.style, 8.0, vec![back]);
            let mut tools = vec![];
            if !rows.is_empty() {
                tools.push(("delete-outline", p.text, Act::ClearNotices));
            }
            tools.extend(floats.then_some(close));
            let right = width - 6.0 - frame::STEP * tools.len() as f32;
            m.tools(p, state.style, right, tools);
            m.text(after, 10.0, right - after - 6.0, 36.0, "Notifications", 15.0, 600, p.text);
            head = HEAD;
        }
        View::Assistant(talk) => {
            m.tools(p, state.style, 8.0, vec![back]);
            let mut tools: Vec<_> = state.mute.map(|muted| mute(p, muted)).into_iter().collect();
            if !talk.lines.is_empty() {
                tools.push(("delete-outline", p.text, Act::StartOver));
            }
            tools.extend(floats.then_some(close));
            let right = width - 6.0 - frame::STEP * tools.len() as f32;
            m.tools(p, state.style, right, tools);
            m.text(after, 10.0, right - after - 6.0, 36.0, "Assistant", 15.0, 600, p.text);
            head = HEAD;
        }
        view => {
            let mut tools = vec![("cog-outline", p.text, Act::Settings), if floats { close } else { ("power", p.text, Act::List(List::Power)) }];
            let mut title = state.status.as_str();
            if let View::Empty { home: name } | View::Grid { title: name, .. } = view {
                if state.light == Light::Ok {
                    title = name;
                } else {
                    tools.insert(0, ("refresh", p.text, Act::TryAgain));
                }
            }
            if let Some(new) = state.bell {
                tools.insert(0, (if new { "bell-badge-outline" } else { "bell-outline" }, p.text, Act::Notices));
            }
            if state.update.is_some() {
                tools.insert(0, ("arrow-up-circle-outline", p.text, Act::Update));
            }
            if state.assistant {
                tools.insert(0, ("message-processing", p.text, Act::Assistant));
            }
            // (a narrow popup has it on the page of the assistant only)
            let left = width - 8.0 - 38.0 * tools.len() as f32;
            let muted = state.mute.filter(|_| state.light == Light::Ok && left >= 150.0);
            tools.splice(0..0, muted.map(|muted| mute(p, muted)));
            let end = if muted.is_some() { left - 38.0 } else { left };
            m.sign(p, state.style, end - 8.0);
            m.lamp(state.style, status_color);
            let (size, weight, mono, color) = Maker::title(state.style, p);
            let (size, weight) = if state.light == Light::Ok { (size, weight) } else { (12.0, 400) };
            // (a screen is one also when there is something to say)
            let mono = mono && (state.light == Light::Ok || state.style == Style::Display);
            let written = text::Font { mono, ..font(size, weight, s) };
            let start = match state.style {
                Style::Display => 38.0,
                Style::Switch => 45.0,
                _ => 34.0,
            };
            // the pages by name
            let several = state.light == Light::Ok && matches!(view, View::Grid { pages, .. } if *pages > 1);
            let room = end - start - 4.0 - if several { 22.0 } else { 0.0 } - if state.style == Style::Display { 10.0 } else { 0.0 };
            if several {
                let wide = (measure(title, written) as f32 / s + 2.0).min(room);
                m.put(start - 5.0, 12.0, wide + 30.0, 32.0, Draw::Box { color: p.bg, border: None, radius: 8.0, hot: Some(p.hover) }, Some(Act::List(List::Pages)));
                m.icon(start + wide + 3.0, 10.0, 18.0, 37.0, "chevron-down", 17.0, if mono { color } else { p.text_dim });
            }
            m.put(start, 10.0, room, 36.0, Draw::Text { text: title.into(), font: written, color, align: Align::Left }, None);
            m.tools(p, state.style, end, tools);
            head = if matches!(state.view, View::Grid { .. }) && state.bar == Some(Bar::Top) {
                m.ask_bar(below, state, HEAD, typed);
                HEAD + BAR
            } else {
                HEAD
            };
        }
    }

    let p = below;
    m.zone = Zone::Body;
    let mut tips = vec![];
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
            m.button(p, 30.0, y + 94.0, 124.0, 38.0, "Design It", cards::Face::Chosen, 9.0, Act::Design);
            y += 164.0;
        }
        View::Grid { hand: Some(hand), .. } => {
            let table = hand.table(width, height - head - state.foot());
            m.hand(p, hand, table, |id| state.online || is_own(id) || is_button(id));
        }
        View::Grid { tiles, .. } => {
            m.grid(p, &state.now(), tiles);
            tips = crate::app::tiles::tips(tiles, s);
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
            if let Some(f) = &state.forecast {
                y = m.forecast(p, f, look::graph(p, id, device), y);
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
                m.text(16.0, y, W - 32.0, 30.0, "There are no devices in this room.", 13.0, 400, p.text_dim);
                y += 36.0;
            }
            y += 6.0;
        }
    }
    let body = y;

    m.zone = Zone::Foot;
    let mut foot = 0.0;
    // (the popup gets that much higher: what is on it stays as it is)
    let strip =
        if (popup || matches!(state.view, View::Empty { .. })) && !(state.timers.is_empty() && state.lines.is_empty()) { m.strip(p, &state.lines, &state.timers) } else { 0.0 };
    m.dy = strip;
    if let Some(n) = &state.note {
        let y = if matches!(state.view, View::Grid { .. }) && state.bar == Some(Bar::Bottom) { BOX } else { 5.0 };
        m.icon(16.0, y, 18.0, 22.0, "alert-circle-outline", 17.0, p.err);
        m.text(40.0, y, width - 56.0, 22.0, n, 12.0, 400, p.err);
        foot += 34.0;
    }
    if let View::Assistant(talk) = &state.view {
        m.field(p, state.style, (talk.doing, talk.voice), foot + 8.0, typed, state.online);
        foot += FIELD_FOOT;
    }
    if let View::Grid { page, pages, .. } = &state.view {
        // (always as high: the tiles stay where they are)
        foot = state.foot();
        let below = state.bar == Some(Bar::Bottom);
        let y = if below { BOX + 2.0 } else { 7.0 };
        if *pages > 1 && state.note.is_none() {
            m.page_marks(p, state.style, y, *page, *pages);
        }
        if below {
            m.ask_bar(p, state, BOX - 44.0, typed);
        }
    }
    foot += strip;
    m.dy = 0.0;
    let mut over = (0.0, 0.0);
    if let Some(l) = &state.list {
        m.zone = Zone::Over;
        over = m.list(p, l, width - 16.0);
    }
    let fixed = popup.then(|| m.px(height + strip));
    let (w, head, body, foot, over) = (m.px(width), m.px(head), m.px(body), m.px(foot), (m.px(over.0), m.px(over.1)));
    let mut lights = match &state.view {
        View::Grid { tiles, .. } => crate::app::tiles::lights(p, state.online, tiles, head as f32 / s),
        View::Page { id, device, .. } if state.online || windowsill::core::pc::is_own(id) => {
            look::light(p, id, device, width / 2.0, head as f32 / s + 90.0, false).into_iter().collect()
        }
        _ => vec![],
    };
    let high = fixed.unwrap_or(head + body + foot) as f32 / s;
    lights.splice(0..0, frame::light(p, state.style, width, high));
    Plan { els: m.els, w, head, body, foot, fixed, over, fly: RECT::default(), tips, lights, weave: frame::weave(p, state.style), head_ink: Some(above.text) }
}

struct Panel {
    hwnd: HWND,
    state: State,
    sheet: Sheet,
    /// Where the icon beside the clock is.
    anchor: Rect,
    hidden_at: u64,
    /// Dragged away from its icon: it stays at this place until it is closed.
    at: Option<(i32, i32)>,
    /// The popup itself is being dragged: from where on the screen, where it was then, and whether it moved yet.
    moving: Option<(POINT, (i32, i32), bool)>,
    /// The slider that is held.
    grip: Option<Grip>,
    /// The slider below the mouse: until the mouse moves it is only a click, and may be one on the icon.
    tapped: Option<Act>,
    /// What was clicked last: a list opens beside it.
    clicked: RECT,
    /// Something is typed into the text field.
    typed: bool,
    /// Turns of the wheel that were not a whole notch yet, and when it flipped last.
    wheel: (i32, u64),
}

const FLIP_TIMER: usize = 7;

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

impl std::ops::Deref for Panel {
    type Target = Sheet;
    fn deref(&self) -> &Sheet {
        &self.sheet
    }
}

impl std::ops::DerefMut for Panel {
    fn deref_mut(&mut self) -> &mut Sheet {
        &mut self.sheet
    }
}

impl Panel {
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
        let screen = crate::app::sys::scale_at(mon.work);
        self.s = screen * self.state.scale;
        self.plan = plan(&self.state, self.s, &self.pal, self.at.is_some(), self.typed);
        let edge = (EDGE * screen) as i32;
        // (a small screen: everything on the popup gets smaller, so that all of it is there)
        if let Some(h) = self.plan.fixed {
            let k = ((mon.work.h - 2 * edge) as f32 / h as f32).min((mon.work.w - 2 * edge) as f32 / self.plan.w as f32);
            if k < 1.0 {
                self.s *= k;
                self.plan = plan(&self.state, self.s, &self.pal, self.at.is_some(), self.typed);
            }
        }
        let list = if self.lists() { self.plan.over.1 + (16.0 * self.s) as i32 } else { 0 };
        let want = self.plan.fixed.unwrap_or(self.plan.head + self.plan.body + self.plan.foot).max(list);
        let r = match self.at {
            // (the same place, unless it would stick out below)
            Some((x, y)) => {
                let (w, h) = (self.plan.w, want.min(mon.work.h));
                Rect::new(x.clamp(mon.work.x, (mon.work.right() - w).max(mon.work.x)), y.clamp(mon.work.y, mon.work.bottom() - h), w, h)
            }
            None => {
                let r = flyout_rect(self.anchor, mon.work, self.plan.w, want, edge);
                Rect { x: if self.state.aside { mon.work.x + mon.work.right() - r.right() } else { r.x }, ..r }
            }
        };
        self.h = r.h;
        self.scroll = self.scroll.clamp(0, self.max_scroll());
        if self.lists() {
            let at = self.clicked;
            self.put_list(at);
        }
        r
    }

    /// To the page after or before this one, if there is one.
    fn beside(&self, next: bool) -> Option<Act> {
        let View::Grid { page, pages, .. } = self.state.view else {
            return None;
        };
        let to = if next { page + 1 } else { page.checked_sub(1)? };
        (to < pages && !self.lists()).then_some(Act::Flip(to))
    }

    /// What moves the slider `e` is, or the one that covers this tile.
    fn slider(&self, e: &El) -> Option<Act> {
        match &e.draw {
            Draw::Word { slide, .. } => return slide.as_ref().map(|s| s.0.clone()),
            Draw::Card { slide, .. } => return slide.clone(),
            _ => {}
        }
        let mut here = self.plan.els.iter().filter(|b| b.r == e.r && b.zone == e.zone);
        here.find_map(|b| b.act.clone().filter(|a| matches!(a, Act::Slide { .. })))
    }

    /// The card at this place of the window is held now, if there is one.
    fn take_card(&self, x: i32, y: i32) -> Option<Carry> {
        let e = self.hit(x, y)?;
        let Draw::Card { id, face, .. } = &e.draw else { return None };
        let at = self.card_at(e)?;
        Some(Carry { id: id.clone(), from: (x, y), was: (at.x, at.y), at, moved: None, face: face.clone() })
    }

    fn table(&self) -> Table {
        let (w, h) = (self.plan.w as f32 / self.s, self.view_height() as f32 / self.s);
        match &self.state.view {
            View::Grid { hand: Some(hand), .. } => hand.table(w, h),
            _ => Table { w, h, marked: false },
        }
    }

    /// The held card follows the mouse. What that means for its device, if it is a new place.
    fn carry_to(&mut self, x: i32, y: i32) -> Option<Act> {
        let (table, s, pal) = (self.table(), self.s, self.pal);
        let c = self.sheet.carry.as_mut()?;
        let (dx, dy) = (x - c.from.0, y - c.from.1);
        let first = c.moved.is_none();
        if first && dx.abs().max(dy.abs()) <= (5.0 * s) as i32 {
            return None;
        }
        c.moved.get_or_insert_with(mono_ms);
        let (px, py) = table.within((c.was.0 + dx as f32) / s, (c.was.1 + dy as f32) / s);
        let before = table.high(c.at.y / s);
        (c.at.x, c.at.y) = (px * s, py * s);
        let (at, id) = (c.at, c.id.clone());
        let high = table.high(py);
        if first {
            self.gather(Some(id), at);
        }
        let View::Grid { hand: Some(hand), .. } = &self.state.view else { return None };
        let c = self.sheet.carry.as_mut()?;
        let card = hand.cards.iter().find(|h| h.id == c.id)?;
        let device = card.device.as_ref()?;
        let level = high.filter(|h| windowsill::core::hand::slider(device, *h).is_some());
        c.face = card.face(&pal, &hand.colors, high.map_or(Lies::Hand, |_| Lies::Table(level)));
        (high != before && high.is_some()).then(|| Act::Lay { device: c.id.clone(), across: table.across(px), high, done: false })
    }

    /// The cards in the hand close the gap of the one that is held, or make room for it again.
    fn gather(&mut self, held: Option<String>, at: Spot) {
        let mut was = self.lying();
        if let View::Grid { hand: Some(hand), .. } = &mut self.state.view {
            was.extend(hand.held.take().map(|id| (id, at)));
            hand.held = held;
        }
        self.place();
        if moves() {
            self.fly(was);
            unsafe { SetTimer(self.hwnd, FLIP_TIMER, 12, None) };
        }
    }

    /// The held card was let go: from there it goes to its place.
    fn put_down(&mut self, c: Carry) -> Option<Act> {
        let (table, s) = (self.table(), self.s);
        let r = |v: f32, d: f32| ((v + d) * s) as i32;
        let (x, y) = (c.at.x / s, c.at.y / s);
        let top = self.plan.head as f32 / s;
        self.click_at(RECT { left: r(x, -35.0), top: r(y + top, -49.0), right: r(x, 35.0), bottom: r(y + top, 49.0) });
        // (from here, not from where it was taken)
        self.flights.remove(&c.id);
        self.gather(None, Spot { turn: 0.0, up: 1.0, ..c.at });
        Some(Act::Lay { device: c.id, across: table.across(x), high: table.high(y), done: true })
    }

    /// Something was clicked here. (What is in a list keeps its place.)
    fn click_at(&mut self, r: RECT) {
        if !self.lists() {
            self.clicked = r;
        }
    }

    /// Moves the keyboard's place through everything that can be pressed.
    fn step(&mut self, back: bool) {
        let mut acts: Vec<Act> = vec![];
        let lists = self.lists();
        for e in self.plan.els.iter().filter(|e| lists == (e.zone == Zone::Over) && !matches!(e.draw, Draw::Spot | Draw::Zone { .. })) {
            // (a tile and the slider that covers it are one stop)
            let covers = |b: &El| b.r == e.r && b.zone == e.zone && b.act.is_some();
            if matches!(e.act, Some(Act::Slide { .. })) && self.plan.els.iter().any(|b| covers(b) && !matches!(b.act, Some(Act::Slide { .. }))) {
                continue;
            }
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

/// A picture of the popup without its tiles for Settings: its size, and premultiplied pixels.
pub fn empty_picture(state: &State, pal: &Palette, s: f32) -> (i32, i32, Vec<u32>) {
    let mut plan = plan(state, s, pal, false, false);
    let (w, h) = (plan.w, plan.fixed.unwrap_or(plan.head + plan.body + plan.foot));
    let mut m = Maker::new(s, Zone::Head, W);
    m.els = std::mem::take(&mut plan.els);
    m.hint_for_typing(pal, state.style);
    plan.els = m.els;
    let p = Sheet::new(*pal, s, plan, h);
    let mut px = crate::app::gdi::pixels(w, h, |dc| p.paint(dc));
    // (the corners of the window)
    let r = frame::corners(state.style).1 * s;
    for y in 0..h {
        for x in 0..w {
            let far = |v: i32, all: i32| (r - v as f32 - 0.5).max(r - (all - v) as f32 + 0.5).max(0.0);
            let (dx, dy) = (far(x, w), far(y, h));
            let k = if dx > 0.0 && dy > 0.0 { (r + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0) } else { 1.0 };
            let c = &mut px[(y * w + x) as usize];
            *c = ((255.0 * k).round() as u32) << 24 | [16, 8, 0].iter().fold(0, |o, b| o | (((*c >> b & 0xff) as f32 * k).round() as u32) << b);
        }
    }
    (w, h, px)
}

/// A picture of one tile for Settings: its size, and premultiplied pixels.
pub fn picture(t: &TileView, now: &Now, pal: &Palette, s: f32) -> (i32, i32, Vec<u32>) {
    let (columns, rows) = t.cells;
    let (w, h) = grid_size(columns, rows);
    let mut m = Maker::new(s, Zone::Head, W);
    let (left, top) = (crate::app::tiles::LEFT, crate::app::tiles::TOP);
    m.one(pal, now, t, (0.0, 0.0));
    let (w, h) = (m.px(w - 2.0 * left), m.px(h - top));
    (w, h, see_through(pal, s, m.els, w, h))
}

/// What these draw on nothing, as premultiplied pixels.
pub fn see_through(pal: &Palette, s: f32, els: Vec<El>, w: i32, h: i32) -> Vec<u32> {
    let plan = Plan { els, w, head: h, ..Plan::default() };
    let mut p = Sheet::new(*pal, s, plan, h);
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
    px.collect()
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
        h
    })
}

/// The edge of a popup window in its style.
pub fn theme_frame(hwnd: HWND, pal: &Palette, style: Style) {
    unsafe {
        let dark: i32 = pal.dark as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4);
        let border = colorref(frame::edge(pal, style)).0;
        let round = frame::corners(style).0;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const _ as *const _, 4);
    }
}

/// Opens the panel beside the tray icon `icon`, or at the place it was dragged to: then without taking the
/// keyboard. `quiet`: beside the icon, but the keyboard stays where it is, too.
pub fn show(state: State, at: Option<(i32, i32)>, quiet: bool) {
    let hwnd = window();
    let anchor = crate::app::tray::icon_rect().unwrap_or_else(|| {
        let m = crate::app::sys::monitor_for("").work;
        Rect::new(m.right() - 40, m.bottom() + 4, 24, 24)
    });
    let pal = frame::palette(&theme::palette(), state.style);
    theme_frame(hwnd, &pal, state.style);
    let mut p = Panel {
        hwnd,
        state,
        sheet: Sheet::new(pal, 1.0, Plan::default(), 0),
        anchor,
        hidden_at: 0,
        at,
        moving: None,
        grip: None,
        tapped: None,
        clicked: RECT::default(),
        typed: !field::is_empty(),
        wheel: (0, 0),
    };
    let r = p.place();
    PANEL.with(|x| *x.borrow_mut() = Some(p));
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, r.x, r.y, r.w, r.h, if at.is_some() || quiet { SWP_SHOWWINDOW | SWP_NOACTIVATE } else { SWP_SHOWWINDOW });
        put_field();
        if at.is_some() || quiet {
        } else {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
        }
    }
    tell_stack();
}

/// Beside the clock it is part of the stack of notifications: they and the windows of other apps go beside it.
fn tell_stack() {
    let at = with(|p| p.at.is_none().then_some(p.hwnd)).flatten().filter(|_| is_open());
    crate::app::notes::popup(at.map(|h| (h, now_at(h))));
}

fn now_at(h: HWND) -> Rect {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// Puts the text field where the plan has it, or takes it away.
fn put_field() {
    let where_ = with(|p| {
        let (f, color, back) = frame::typing(&p.pal, p.state.style, p.s);
        let r = p.plan.els.iter().find(|e| matches!(e.draw, Draw::Field)).map(|e| p.spot(e));
        (p.hwnd, r, f, color, back)
    });
    if let Some((h, r, f, color, back)) = where_ {
        field::place(h, r, f, color, back);
    }
}

/// Something on it was chosen with the Tab key: the arrows and Space are for that, not for the text field.
pub fn steers() -> bool {
    PANEL.with(|p| p.try_borrow().is_ok_and(|p| p.as_ref().is_some_and(|p| p.focus.is_some())))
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
    with(|p| {
        p.level = l;
        unsafe {
            let _ = InvalidateRect(p.hwnd, None, false);
        }
    });
}

/// Shows something newer in the open panel.
pub fn update(state: State) {
    let place = PANEL.with(|x| {
        let mut x = x.borrow_mut();
        let p = x.as_mut()?;
        if !unsafe { IsWindowVisible(p.hwnd) }.as_bool() || (p.state == state && p.pal == frame::palette(&theme::palette(), state.style)) {
            return None;
        }
        let which = |s: &State| match &s.view {
            View::Notices(_) => (5, String::new()),
            View::Assistant(_) => (7, String::new()),
            View::Welcome => (0, String::new()),
            View::Grid { .. } => (1, String::new()),
            View::Empty { .. } => (3, String::new()),
            View::Page { id, .. } => (2, id.clone()),
            View::Room { row, .. } => (4, row.id.clone()),
        };
        if which(&p.state) != which(&state) {
            (p.scroll, p.hover, p.pressed) = (0, None, None);
            p.focus = None;
            p.flip = None;
        }
        if state.list.as_ref().map(|l| &l.which) != p.state.list.as_ref().map(|l| &l.which) {
            (p.hover, p.pressed, p.focus, p.list_scroll) = (None, None, None, 0);
        }
        if let (View::Assistant(new), old) = (&state.view, &p.state.view) {
            let same = matches!(old, View::Assistant(old) if old.lines == new.lines && old.doing == new.doing);
            let grown = matches!(old, View::Assistant(old) if old.hearing != new.hearing);
            if !same {
                p.level = 0;
            }
            if !same || grown {
                // (what was said last is in view)
                p.scroll = i32::MAX / 4;
            }
        }
        // (not while it is dragged: it would jump back)
        let still = p.moving.is_none_or(|m| !m.2);
        let turned = match (&p.state.view, &state.view) {
            (View::Grid { page: a, .. }, View::Grid { page: b, .. }) if a != b && moves() => Some(if b > a { 1 } else { -1 }),
            _ => None,
        };
        p.state = state;
        // (it is still held)
        let held = p.carry.as_ref().filter(|c| c.moved.is_some()).map(|c| c.id.clone());
        if let View::Grid { hand: Some(hand), .. } = &mut p.state.view {
            hand.held = held;
        }
        p.pal = frame::palette(&theme::palette(), p.state.style);
        let (was, lay) = (p.standing(), p.lying());
        let old = std::mem::take(&mut p.plan.els);
        let r = p.place();
        // (what is open already)
        if moves() && unsafe { IsWindowVisible(p.hwnd) }.as_bool() && (p.glide(was) | p.fly(lay)) {
            unsafe {
                SetTimer(p.hwnd, FLIP_TIMER, 12, None);
            }
        }
        if let Some(side) = turned {
            p.flip = Some((old.into_iter().filter(|e| e.zone == Zone::Body).collect(), side, mono_ms()));
            (p.hover, p.focus) = (None, None);
            unsafe {
                SetTimer(p.hwnd, FLIP_TIMER, 12, None);
            }
        }
        Some((p.hwnd, p.pal, p.state.style, r, still))
    });
    // (outside of the borrow: Windows may call the window back)
    if let Some((h, pal, style, r, still)) = place {
        theme_frame(h, &pal, style);
        unsafe {
            let keep = if still { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOMOVE };
            let _ = SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_NOZORDER | keep);
            let _ = InvalidateRect(h, None, false);
        }
        put_field();
        if still {
            tell_stack();
        }
    }
}

/// Whether the mouse is where the popup opens, however large it is.
pub fn would_cover_the_mouse() -> bool {
    let m = crate::app::tray::icon_rect().and_then(|i| crate::app::sys::monitors().into_iter().find(|m| m.full.intersects(&i))).unwrap_or_else(|| crate::app::sys::monitor_for(""));
    let mut at = POINT::default();
    let ok = unsafe { GetCursorPos(&mut at) }.is_ok();
    ok && at.x < m.work.right() && at.x > m.work.x + m.work.w / 2
}

/// Whether Windows is set to show animations.
pub fn moves() -> bool {
    let mut on = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}

pub fn is_open() -> bool {
    PANEL.with(|p| p.borrow().as_ref().is_some_and(|p| unsafe { IsWindowVisible(p.hwnd) }.as_bool()))
}

/// It is open, or closed a moment ago because the icon was clicked (that click takes the focus away):
/// the click is meant to close it.
pub fn was_open() -> bool {
    PANEL.with(|p| p.borrow().as_ref().is_some_and(|p| unsafe { IsWindowVisible(p.hwnd) }.as_bool() || mono_ms().saturating_sub(p.hidden_at) < 350))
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
        tell_stack();
    }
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
    let act = with(|p| {
        let lists = p.lists();
        let (act, r) = p.plan.els.iter().filter(|e| lists == (e.zone == Zone::Over)).filter_map(|e| Some((e.act.clone()?, p.spot(e)))).nth(n)?;
        p.click_at(r);
        Some(act)
    })
    .flatten();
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
            let mut carry = None;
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
                if p.carry.is_some() {
                    carry = p.carry_to(x, y);
                    return true;
                }
                if let (Some(slide), Some(grip)) = (p.tapped.clone(), p.grip) {
                    if grip.moved(x, y) <= (5.0 * p.s) as i32 {
                        return false;
                    }
                    (p.pressed, p.tapped) = (Some(slide), None);
                }
                if let (Some(Act::Slide { device, .. }), Some(grip)) = (p.pressed.clone(), p.grip) {
                    p.held = Some(grip.level(x, y));
                    slide = p.held.map(|level| Act::Slide { device: device.clone(), level: level.round() as u8, done: false });
                    return true;
                }
                let h = p.click(x, y).and_then(|c| c.act);
                let on_graph = !p.lists() && p.plan.els.iter().any(|e| matches!(e.draw, Draw::Graph { .. }) && inside(&p.spot(e), x, y));
                let over = on_graph.then_some(x);
                let (dy, in_body) = (p.plan.head - p.scroll, y >= p.plan.head && y < p.h - p.plan.foot);
                let tip = p.plan.tips.iter().position(|t| in_body && inside(&t.0, x, y - dy));
                let changed = h != p.hover || over != p.over || tip != p.tip;
                (p.hover, p.over, p.tip) = (h, over, tip);
                changed
            });
            if let Some((x, y)) = go {
                let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            if let Some(a) = slide.or(carry) {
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
            with(|p| (p.hover, p.over, p.tip) = (None, None, None));
            again();
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let act = with(|p| {
                p.focus = None;
                if p.lists() && !inside(&p.plan.fly, x, y) {
                    return Some(Act::NotNow);
                }
                p.grip = None;
                p.carry = p.take_card(x, y);
                if let Some(c) = p.click(x, y) {
                    if let Some((slide, grip)) = c.slide {
                        // (a click beside a slider may be none at all)
                        p.pressed = c.act.or_else(|| Some(slide.clone()));
                        (p.grip, p.tapped) = (Some(grip), Some(slide));
                        return None;
                    }
                    p.pressed = c.act;
                }
                if p.pressed.is_none() && !p.lists() {
                    // the free space of the popup is its handle
                    let (mut pt, mut r) = (POINT::default(), RECT::default());
                    let _ = GetCursorPos(&mut pt);
                    let _ = GetWindowRect(hwnd, &mut r);
                    p.moving = Some((pt, (r.left, r.top), false));
                }
                let Some(Act::Slide { device, .. }) = p.pressed.clone() else { return None };
                p.grip = p.hit(x, y).and_then(|e| p.grip(e, x, y));
                p.held = p.grip.map(|g| g.level(x, y));
                p.held.map(|level| Act::Slide { device, level: level.round() as u8, done: false })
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
                if let Some(c) = p.carry.take().filter(|c| c.moved.is_some()) {
                    p.pressed = None;
                    return p.put_down(c);
                }
                let was = p.standing();
                let held = p.held.take();
                match p.pressed.take()? {
                    // (no drag: the slider goes there, or the icon of its tile was clicked)
                    a if p.tapped.take().is_some() => {
                        let c = p.click(x, y)?;
                        p.click_at(c.r);
                        c.act.filter(|b| same(&a, b))
                    }
                    Act::Slide { device, .. } => {
                        // (from where it was let go to the step that is nearest)
                        if moves() && p.glide(was) {
                            unsafe { SetTimer(p.hwnd, FLIP_TIMER, 12, None) };
                        }
                        held.map(|level| Act::Slide { device, level: level.round() as u8, done: true })
                    }
                    // (what the button does now: a report may have come since it was pressed)
                    a => {
                        let (act, r) = p.hit(x, y).map(|e| (e.act.clone(), p.spot(e)))?;
                        p.click_at(r);
                        act.filter(|b| same(&a, b))
                    }
                }
            });
            let _ = ReleaseCapture();
            if let Some(r) = place {
                let _ = SetWindowPos(hwnd, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE);
                put_field();
                tell_stack();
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
                _ if p.lists() => Some(Act::NotNow),
                View::Grid { hand: Some(hand), .. } if p.pressed.is_none() => {
                    let Draw::Card { id, .. } = &p.hit(x, y)?.draw else { return None };
                    let act = match hand.cards.iter().any(|c| c.id == *id && c.is_scene()) {
                        true if is_button(id) => Act::Open { device: id.clone() },
                        true => return None,
                        false => Act::List(List::Device(id.clone())),
                    };
                    p.click_at(RECT { left: x, top: y, right: x, bottom: y });
                    Some(act)
                }
                View::Grid { tiles, .. } if p.pressed.is_none() && y >= p.plan.head && y < p.h - p.plan.foot => {
                    let i = p.plan.els.iter().find(|e| e.tile.is_some() && inside(&p.spot(e), x, y))?.tile?;
                    let t = tiles.get(i)?;
                    // (on a card: what the mouse is on)
                    let on = p.at(x, y).find_map(|e| match &e.act {
                        Some(Act::Slide { device, .. }) if t.card.is_some() => Some(device.clone()),
                        Some(Act::List(List::Device(id))) if t.card.is_some() => Some(id.clone()),
                        _ => None,
                    });
                    let id = on.or(t.device.is_some().then(|| t.id.clone()))?;
                    p.click_at(RECT { left: x, top: y, right: x, bottom: y });
                    Some(Act::List(List::Device(id)))
                }
                _ => None,
            });
            if let Some(Some(a)) = act {
                push(Cmd::Panel(a));
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with(|p| {
                (p.pressed, p.moving) = (None, None);
                (p.tapped, p.held, p.carry) = (None, None, None);
            });
            again();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = (wp.0 >> 16 & 0xffff) as i16 as i32;
            let act = with(|p| {
                if p.pressed.is_some() || p.moving.is_some() {
                    return None;
                }
                if p.lists() {
                    let most = p.plan.over.1 - (p.plan.fly.bottom - p.plan.fly.top);
                    p.list_scroll = (p.list_scroll - delta * (60.0 * p.s) as i32 / 120).clamp(0, most);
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
                    _ if p.lists() => Act::NotNow,
                    View::Page { .. } | View::Room { .. } | View::Assistant(_) => Act::Back,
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
                key @ (0x25 | 0x27) => match p.focus.as_ref().and_then(|f| p.find(f)).and_then(|e| p.slider(e)) {
                    Some(Act::Slide { device, level, .. }) => Some(Act::Nudge { device, level, up: key == 0x27 }),
                    _ => p.beside(key == 0x27),
                },
                0x21 | 0x22 if !matches!(p.state.view, View::Grid { .. }) => {
                    let far = p.view_height() * 4 / 5 * if wp.0 == 0x22 { 1 } else { -1 };
                    p.scroll = (p.scroll + far).clamp(0, p.max_scroll());
                    None
                }
                0x21 | 0x22 => p.beside(wp.0 == 0x22),
                0x0D if p.focus.is_none() && matches!(p.state.view, View::Assistant(_) | View::Grid { .. }) => p.typed.then(|| Act::Ask(String::new())),
                0x0D | 0x20 => {
                    let (act, r) = p.focus.as_ref().and_then(|f| p.find(f)).map(|e| (e.act.clone(), p.spot(e)))?;
                    p.click_at(r);
                    act.filter(|a| !matches!(a, Act::Slide { .. }))
                }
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
                let still = p.flipping().is_some();
                if !still {
                    p.flip = None;
                }
                !(p.gliding() | p.flying()) && !still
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
        WM_CTLCOLOREDIT => field::colors(HWND(lp.0 as *mut _), HDC(wp.0 as *mut _)),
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
