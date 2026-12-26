//! Windowsill's own notifications. They stack in a corner together with the windows of Porchlight and Tapline
//! (docs/popup-stack.md of Porchlight); one that is dragged out of the stack stays until it is closed.
//!
//! They never take the keyboard, except for a reply that somebody clicks into.

use crate::app::gdi::Buffer;
use crate::app::panel::{self, Act};
use crate::app::pictures::Art;
use crate::app::popupstack;
use crate::app::sheet::{inside, same, Draw, Maker, Plan, Sheet, Zone};
use crate::app::sys::{self, mono_ms, wide};
use crate::app::text::{font, measure, wrap, Align};
use crate::app::theme::{self, Palette};
use crate::app::tray::{self, MenuItem};
use crate::app::ui_queue::{push, Chosen, Cmd};
use crate::app::{camwin, field, look, slotmark};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FLAGS, SND_LOOP, SND_NODEFAULT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windowsill::core::appearance::mix;
use windowsill::core::notice::Used;
use windowsill::core::place::Rect;
use windowsill::core::settings::Notes as Wanted;
use windowsill::core::stack::{self, Corner, Member, Values};

/// So many are in the stack at once; then the oldest gives way.
const MOST: usize = 5;
pub const SECONDS: u64 = 8;
pub const SECONDS_WITH_BUTTONS: u64 = 20;
/// While something is in the stack it is looked at again this often.
const LOOK_MS: u64 = 2000;
const SLIDE_MS: u64 = 200;
const SLIDE_TIMER: usize = 1;
/// A timer that nobody hears stops ringing, but its card stays.
const RING_MS: u64 = 5 * 60_000;

pub const BLUE: u32 = 0x436fdc;
pub const INDIGO: u32 = 0x5c6ad8;
pub const ORANGE: u32 = 0xe0633a;
pub const PURPLE: u32 = 0x8052dc;
pub const RED: u32 = 0xdf5767;
/// The same behind white words.
const DEEP_RED: u32 = 0xc93a4b;
pub const GREEN: u32 = 0x2a9f5e;

/// What can be done with one.
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    Click,
    Close,
    CloseAll,
    Button(usize),
    Send,
    /// From where it was dragged to, back into the stack.
    Back,
}

/// What a button or a click leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Then {
    Used(Used),
    Countdown(Chosen),
    /// On the live card of a device: ends what it is about, or leaves it.
    Live(String, bool),
    /// The light at the door, on or off.
    Lamp,
    /// What an automation asks before it does something risky.
    Auto(u32, bool),
    /// A camera, in a window of its own.
    Camera(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Sound {
    None,
    #[default]
    Default,
    Message,
    Mail,
    Reminder,
    /// Again and again.
    Alarm,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// 0 to 1.
    pub part: f32,
    pub color: u32,
    pub left: String,
    pub right: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    /// A later one with the same takes its place.
    pub key: String,
    /// What it is called in the history. Empty: it is not in it.
    pub past: String,
    pub icon: String,
    pub color: u32,
    pub title: String,
    pub text: String,
    pub picture: Option<Arc<Art>>,
    pub bar: Option<Bar>,
    pub buttons: Vec<(String, Then)>,
    /// What stands in the empty field, and what sending it is.
    pub reply: Option<(String, Then)>,
    /// None: a click does nothing.
    pub click: Option<Then>,
    /// None: it stays until something is done with it.
    pub seconds: Option<u64>,
    pub closes: bool,
    pub sound: Sound,
    /// The picture is live video: its width by height, in thousandths, and whether it runs.
    pub live: Option<(u32, bool)>,
    /// Its bar shows the time that is left.
    pub counts: bool,
    /// It is the window of a camera, and not a notification.
    pub camera: bool,
    /// Its sound is on.
    pub loud: bool,
}

impl Card {
    pub fn new(key: &str, icon: &str, color: u32, title: &str, text: &str) -> Card {
        Card {
            key: key.into(),
            past: String::new(),
            icon: icon.into(),
            color,
            title: title.into(),
            text: text.into(),
            picture: None,
            bar: None,
            buttons: vec![],
            reply: None,
            click: None,
            seconds: Some(SECONDS),
            closes: true,
            sound: Sound::Default,
            live: None,
            counts: false,
            camera: false,
            loud: false,
        }
    }
}

struct Drag {
    from: POINT,
    was: (i32, i32),
    moved: bool,
}

pub(super) struct Note {
    id: u32,
    hwnd: HWND,
    pub card: Card,
    pub sheet: Sheet,
    /// The window of a camera.
    pub cam: Option<camwin::View>,
    order: u64,
    published: Option<Values>,
    /// Dragged out of the stack.
    pub out: bool,
    /// Where it is, or slides to.
    at: Rect,
    slide: Option<(Rect, u64)>,
    drag: Option<Drag>,
    /// Milliseconds it is still shown.
    left: Option<u64>,
    /// Since when it rings.
    rings: Option<u64>,
}

#[derive(Default)]
struct Notes {
    all: Vec<Note>,
    wanted: Wanted,
    last: u32,
    ticked: u64,
    looked: u64,
    /// The popup beside the clock, while it is open.
    popup: Option<(isize, Rect)>,
    popup_told: Option<(isize, Values)>,
}

thread_local! {
    static NOTES: RefCell<Notes> = RefCell::default();
}

/// Not when Windows calls a window while the notes are in use already.
fn with<R>(f: impl FnOnce(&mut Notes) -> R) -> Option<R> {
    NOTES.with(|n| n.try_borrow_mut().ok().map(|mut n| f(&mut n)))
}

/// Where they stack.
struct Place {
    work: Rect,
    corner: Corner,
    monitor: u64,
    dpi: u32,
}

impl Place {
    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    fn values(&self, order: u64, size: (i32, i32)) -> Values {
        let gap = stack::shared_gap(self.dpi);
        let size = stack::limit_size(size, (self.work.w - 2 * gap, self.work.h - 2 * gap));
        Values { order, corner: stack::corner_value(self.corner), monitor: self.monitor, size: stack::size_value(size) }
    }
}

// ---------------------------------------------------------------- how one looks

const SIDE: f32 = 14.0;

fn key_color(p: &Palette) -> u32 {
    if p.dark {
        mix(p.card, p.text, 0.08)
    } else {
        mix(p.bg, p.text, 0.11)
    }
}

fn act(d: Do) -> Option<Act> {
    Some(Act::Note(d))
}

fn plan(c: &Card, p: &Palette, s: f32, w: f32, out: bool, room: f32) -> Plan {
    let mut m = Maker::new(s, Zone::Head, w);
    m.put(SIDE, 12.0, 38.0, 38.0, Draw::Dot { color: c.color }, None);
    m.icon(SIDE, 12.0, 38.0, 38.0, &c.icon, 22.0, 0xffffff);
    let mut right = w - SIDE;
    let mut corner = |m: &mut Maker, icon: &str, d: Do| {
        right -= 28.0;
        m.put(right + 6.0, 8.0, 28.0, 28.0, Draw::Box { color: p.bg, border: None, radius: 7.0, hot: Some(p.hover) }, act(d));
        m.icon(right + 6.0, 8.0, 28.0, 28.0, icon, 16.0, p.text_dim);
    };
    if c.closes {
        corner(&mut m, "close", Do::Close);
    }
    if out {
        corner(&mut m, "tray-arrow-down", Do::Back);
    }
    let (x, wide) = (SIDE + 49.0, right - SIDE - 49.0);
    let mut y = 12.0;
    let (bold, plain) = (font(14.5, 650, s), font(13.5, 400, s));
    let title = wrap(&c.title, bold, m.px(wide), 2);
    let text = wrap(&c.text, plain, m.px(wide), if c.picture.is_some() { 4 } else { 8 });
    if title.len() + text.len() < 2 {
        // (one line alone is beside the middle of the icon)
        y += 9.0;
    }
    for l in &title {
        m.text(x, y, wide, 19.0, l, 14.5, 650, p.text);
        y += 19.0;
    }
    for l in &text {
        m.text(x, y, wide, 19.0, l, 13.5, 400, p.text_dim);
        y += 19.0;
    }
    y = y.max(50.0);
    let inner = w - 2.0 * SIDE;
    if let Some(art) = &c.picture {
        // (one from a camera loses a little above and below; a tall one stays recognizable)
        let shape = if let Some((shape, _)) = c.live {
            (shape as f32 / 1000.0).clamp(0.75, 2.4)
        } else if art.shape() >= 1.6 {
            art.shape().clamp(2.0, 2.6)
        } else {
            art.shape().max(1.2)
        };
        // (what a camera at the door sees may be higher than wide; there is no use in a card as high as the screen)
        let most = if c.live.is_some() { (inner * 0.95).min(room - y - 80.0) } else { room - y - 80.0 };
        let h = (inner / shape).min(most.max(60.0));
        y += 9.0;
        if c.live.is_some() {
            m.put(SIDE, y, inner, h, Draw::Box { color: 0x141b1f, border: None, radius: 10.0, hot: None }, None);
            let f = font(13.0, 400, s);
            m.put(SIDE, y, inner, h, Draw::Text { text: "Waiting for the picture".into(), font: f, color: 0xc3ccd0, align: Align::Center }, None);
        }
        m.put(SIDE, y, inner, h, Draw::Picture { art: art.clone(), round: crate::app::paint::ALL, radius: 10.0, shade: false }, None);
        if c.live.is_some_and(|l| l.1) {
            m.badge(SIDE + 8.0, y + 8.0, "Live");
        }
        y += h;
    }
    if let Some(b) = c.bar.as_ref().filter(|_| !(c.counts && out)) {
        y += 10.0;
        m.put(SIDE, y, inner, 6.0, Draw::Box { color: mix(p.bg, p.text, 0.16), border: None, radius: 3.0, hot: None }, None);
        let part = b.part.clamp(0.0, 1.0);
        if part > 0.0 {
            m.put(SIDE, y, (inner * part).max(6.0), 6.0, Draw::Box { color: b.color, border: None, radius: 3.0, hot: None }, None);
        }
        y += 6.0;
        let f = font(13.0, 400, s);
        let words = !(b.left.is_empty() && b.right.is_empty());
        y += if words { 4.0 } else { 0.0 };
        for (t, align) in [(&b.left, Align::Left), (&b.right, Align::Right)] {
            m.put(SIDE, y, inner, 18.0, Draw::Text { text: t.clone(), font: f, color: p.text_dim, align }, None);
        }
        y += if words { 18.0 } else { 0.0 };
    }
    let button = |m: &mut Maker, x: f32, y: f32, w: f32, t: &str, first: bool, d: Do| {
        // (what cannot be taken back is red)
        let last = matches!(d, Do::Button(i) if matches!(c.buttons[i].1, Then::Countdown(Chosen::Now)));
        let (back, ink, hot) = match first {
            _ if last => (DEEP_RED, 0xffffff, mix(DEEP_RED, 0xffffff, 0.12)),
            true => (mix(p.text, p.bg, 0.05), p.bg, mix(p.text, p.bg, 0.18)),
            false => (key_color(p), p.text, mix(key_color(p), p.text, 0.08)),
        };
        m.put(x, y, w, 34.0, Draw::Box { color: back, border: None, radius: 10.0, hot: Some(hot) }, act(d));
        let f = font(13.5, if first || last { 600 } else { 400 }, m.s);
        m.put(x + 6.0, y, w - 12.0, 34.0, Draw::Text { text: t.into(), font: f, color: ink, align: Align::Center }, None);
    };
    if c.reply.is_some() {
        y += 11.0;
        let send = 74.0;
        m.put(SIDE, y, inner - send - 8.0, 34.0, Draw::Box { color: field_back(p), border: Some(p.line), radius: 10.0, hot: None }, None);
        m.put(SIDE + 11.0, y + 8.0, inner - send - 30.0, 19.0, Draw::Field, None);
        button(&mut m, w - SIDE - send, y, send, "Send", false, Do::Send);
        y += 34.0;
    }
    if !c.buttons.is_empty() {
        y += 11.0;
        // as many in a row as fit; what is left over is shared out
        let need: Vec<f32> = c.buttons.iter().map(|b| (measure(&b.0, font(13.5, 600, s)) as f32 / s + 24.0).clamp(48.0, inner)).collect();
        let mut from = 0;
        while from < need.len() {
            let (mut to, mut sum) = (from + 1, need[from]);
            while to < need.len() && sum + 8.0 + need[to] <= inner {
                sum += 8.0 + need[to];
                to += 1;
            }
            let more = (inner - sum) / (to - from) as f32;
            let mut x = SIDE;
            for i in from..to {
                button(&mut m, x, y, need[i] + more, &c.buttons[i].0, i == 0 && c.reply.is_none(), Do::Button(i));
                x += need[i] + more + 8.0;
            }
            y += 34.0;
            from = to;
            if from < need.len() {
                y += 8.0;
            }
        }
    }
    let (w, h) = (m.px(w), m.px(y + 13.0));
    Plan { els: m.els, w, head: h, ..Plan::default() }
}

fn field_back(p: &Palette) -> u32 {
    mix(p.bg, if p.dark { 0x000000 } else { 0xffffff }, if p.dark { 0.28 } else { 0.7 })
}

impl Note {
    fn handle(&self) -> u64 {
        self.hwnd.0 as usize as u64
    }

    fn size(&self) -> (i32, i32) {
        if let Some(v) = &self.cam {
            return v.size;
        }
        (self.sheet.plan.w, self.sheet.h)
    }

    /// Lays it out for a screen of this scale.
    fn fit(&mut self, s: f32, columns: usize, room: i32) {
        self.sheet.pal = look::popup(&theme::palette());
        let old = std::mem::replace(&mut self.sheet.s, s);
        let shape = camwin::shape(self);
        if let Some(v) = &mut self.cam {
            v.resized &= old > 0.0;
            v.size = if v.resized {
                let w = v.size.0 as f32 * s / old;
                (w.round() as i32, (w / shape).round() as i32)
            } else {
                camwin::usual(shape, s)
            };
            return;
        }
        let w = panel::popup_size(columns, 1).0;
        self.sheet.plan = plan(&self.card, &self.sheet.pal, s, w, self.out, room as f32 / s);
        self.sheet.h = self.sheet.plan.head;
    }

    fn full(&self) -> bool {
        self.cam.as_ref().is_some_and(|v| v.full)
    }

    fn field(&self) -> Option<Spot> {
        let hint = &self.card.reply.as_ref()?.0;
        let e = self.sheet.plan.els.iter().find(|e| matches!(e.draw, Draw::Field))?;
        let p = &self.sheet.pal;
        Some(Spot { parent: self.hwnd, r: self.sheet.spot(e), s: self.sheet.s, color: p.text, back: field_back(p), hint: hint.clone() })
    }
}

/// Where the field for a reply goes.
struct Spot {
    parent: HWND,
    r: RECT,
    s: f32,
    color: u32,
    back: u32,
    hint: String,
}

impl Spot {
    fn put(self) {
        field::place_in(self.parent, Some(self.r), font(13.5, 400, self.s), self.color, self.back, &self.hint);
    }
}

// ---------------------------------------------------------------- the stack

impl Notes {
    fn place(&self) -> Place {
        let m = sys::chosen_monitor(&self.wanted.monitor, &self.wanted.monitor_id).unwrap_or_else(|| sys::monitor_for(""));
        let dpi = (sys::scale_at(m.work) * 96.0).round() as u32;
        Place { work: m.work, corner: self.wanted.corner, monitor: stack::monitor_value(m.full.x, m.full.y), dpi }
    }

    fn find(&mut self, hwnd: HWND) -> Option<&mut Note> {
        self.all.iter_mut().find(|n| n.hwnd == hwnd)
    }

    fn by_id(&mut self, id: u32) -> Option<&mut Note> {
        self.all.iter_mut().find(|n| n.id == id)
    }

    /// What the popup beside the clock takes of the stack. Its place is the corner itself, whatever comes.
    fn popup_values(&self, p: &Place) -> Option<(isize, Values)> {
        let (h, r) = self.popup?;
        let gap = stack::shared_gap(p.dpi);
        let there = p.corner.right() && (r.right() - (p.work.right() - gap)).abs() <= 2 && p.work.contains_rect(&r);
        let tall = p.work.h - 2 * gap;
        let height = match p.corner.bottom() {
            true if (r.bottom() - (p.work.bottom() - gap)).abs() <= 2 => r.h,
            // (it is at the other end of the column: nothing else fits into it)
            _ => tall,
        };
        there.then(|| (h, p.values(1, (r.w, height))))
    }

    /// The stack in order, with what other apps have in it and without `skip`.
    fn read(&self, p: &Place, skip: Option<u32>) -> Vec<Member> {
        let monitors: Vec<u64> = sys::monitors().iter().map(|m| stack::monitor_value(m.full.x, m.full.y)).collect();
        let member = |hwnd: u64, v: &Values| Member { hwnd, order: v.order, size: stack::size_of(v.size) };
        let here = |v: &Values| v.monitor == p.monitor && v.corner == stack::corner_value(p.corner);
        let mut all: Vec<Member> = popupstack::others(&monitors).iter().filter(|(_, v)| here(v)).map(|(h, v)| member(*h, v)).collect();
        all.extend(self.popup_values(p).map(|(h, v)| member(h as usize as u64, &v)));
        all.extend(self.all.iter().filter(|n| !n.out && Some(n.id) != skip).map(|n| member(n.handle(), &p.values(n.order, n.size()))));
        stack::sort(&mut all);
        all
    }

    /// Tells the other apps what changed.
    fn publish(&mut self, p: &Place) {
        let mut changed = false;
        let popup = self.popup_values(p);
        if popup != self.popup_told {
            if let Some((h, _)) = self.popup_told.filter(|t| popup.map(|n| n.0) != Some(t.0)) {
                popupstack::unpublish(HWND(h as *mut _));
            }
            if let Some((h, v)) = popup {
                popupstack::publish(HWND(h as *mut _), &v);
            }
            self.popup_told = popup;
            changed = true;
        }
        for n in &mut self.all {
            let now = (!n.out).then(|| p.values(n.order, n.size()));
            if now != n.published {
                match now {
                    Some(v) => popupstack::publish(n.hwnd, &v),
                    None => popupstack::unpublish(n.hwnd),
                }
                n.published = now;
                changed = true;
            }
        }
        if changed {
            popupstack::tell_all();
        }
    }

    /// Where a dragged one would come into the stack: its order there, and the place.
    fn slot(&self, id: u32, at: Rect) -> Option<(u64, Rect)> {
        let p = self.place();
        let n = self.all.iter().find(|n| n.id == id)?;
        let others = self.read(&p, Some(id));
        let sizes: Vec<_> = others.iter().map(|m| m.size).collect();
        // (one that is outside may be laid out for another screen)
        let size = match n.out {
            true if n.cam.is_some() => camwin::usual(camwin::shape(n), p.scale()),
            true => (at.w, at.h),
            false => n.size(),
        };
        let (pos, slot) = stack::drop_slot(p.work, p.corner, &sizes, stack::shared_gap(p.dpi), at, size, stack::drop_reach(p.dpi))?;
        let orders: Vec<u64> = others.iter().map(|m| m.order).collect();
        Some((stack::drop_order(&orders, pos, popupstack::tick()), slot))
    }

    fn end(&self, p: &Place, id: u32) -> u64 {
        let orders: Vec<u64> = self.read(p, Some(id)).iter().map(|m| m.order).collect();
        stack::join_order(&orders, popupstack::tick())
    }
}

struct Move {
    hwnd: HWND,
    to: Rect,
    /// It has been somewhere already, and slides.
    slides: bool,
}

/// Lays the stack out, and moves what is not where it belongs.
pub(super) fn arrange() {
    let done = with(|x| {
        if x.all.is_empty() && x.popup.is_none() && x.popup_told.is_none() {
            return None;
        }
        x.looked = mono_ms();
        let p = x.place();
        let gap = stack::shared_gap(p.dpi);
        let (columns, room) = (x.wanted.columns, p.work.h - 2 * gap);
        let pal = look::popup(&theme::palette());
        let screens: Vec<Rect> = sys::monitors().iter().map(|m| m.work).collect();
        let mut again = vec![];
        for n in &mut x.all {
            // (its screen is gone)
            if n.out && n.drag.is_none() && !screens.iter().any(|s| s.intersects(&n.at)) {
                n.out = false;
                n.sheet.s = 0.0;
            }
            let wide = (panel::popup_size(columns, 1).0 * n.sheet.s).round() as i32;
            let other = !n.out && n.sheet.s != p.scale() || n.sheet.pal != pal || n.cam.is_none() && n.sheet.plan.w != wide;
            if other && n.drag.is_none() {
                let s = if n.out { n.sheet.s } else { p.scale() };
                n.fit(s, columns, room);
                again.push(n.hwnd);
                if n.out {
                    let (w, h) = n.size();
                    n.at = Rect { w, h, ..n.at };
                }
            }
        }
        let all = x.read(&p, None);
        let rects = stack::stack_rects(p.work, p.corner, &all.iter().map(|m| m.size).collect::<Vec<_>>(), gap);
        let mut moves = vec![];
        for (m, r) in all.iter().zip(rects) {
            let Some(n) = x.all.iter_mut().find(|n| n.handle() == m.hwnd && n.drag.is_none()) else {
                continue;
            };
            if n.full() {
                n.at = r;
            } else if n.at != r {
                moves.push(Move { hwnd: n.hwnd, to: r, slides: n.at.w > 0 && n.at.w == r.w && n.at.h == r.h });
                n.at = r;
            }
        }
        for n in x.all.iter().filter(|n| n.out && again.contains(&n.hwnd)) {
            moves.push(Move { hwnd: n.hwnd, to: n.at, slides: false });
        }
        let fields: Vec<Spot> = x.all.iter().filter(|n| again.contains(&n.hwnd) || moves.iter().any(|m| m.hwnd == n.hwnd && !m.slides)).filter_map(Note::field).collect();
        Some((moves, again, fields))
    });
    let Some(Some((moves, again, fields))) = done else { return };
    for m in moves {
        if m.slides && panel::moves() {
            slide(m.hwnd);
        } else {
            jump(m.hwnd, m.to);
        }
    }
    for h in again {
        paint_again(h);
    }
    fields.into_iter().for_each(Spot::put);
    // (other apps count only what can be seen)
    with(|x| {
        let p = x.place();
        x.publish(&p);
    });
}

/// The video on these has a new picture.
pub fn again(art: &Arc<Art>) {
    let all = with(|x| x.all.iter().filter(|n| n.card.picture.as_ref() == Some(art)).map(|n| n.hwnd).collect::<Vec<_>>());
    all.unwrap_or_default().into_iter().for_each(paint_again);
}

fn paint_again(h: HWND) {
    unsafe {
        let _ = InvalidateRect(h, None, false);
    }
}

fn jump(h: HWND, r: Rect) {
    let is = with(|x| {
        x.find(h).map(|n| {
            n.slide = None;
            (n.full(), n.cam.as_ref().is_none_or(|v| v.on_top))
        })
    });
    let (full, top) = is.flatten().unwrap_or((false, true));
    if full {
        return;
    }
    unsafe {
        let _ = SetWindowPos(h, if top { HWND_TOPMOST } else { HWND_NOTOPMOST }, r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(h, None, false);
    }
}

fn now_at(h: HWND) -> Rect {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

fn slide(h: HWND) {
    let from = now_at(h);
    with(|x| x.find(h).map(|n| n.slide = Some((from, mono_ms()))));
    unsafe {
        SetTimer(h, SLIDE_TIMER, 10, None);
    }
}

pub(super) fn slide_on(h: HWND) {
    let to = with(|x| {
        let n = x.find(h)?;
        let (from, since) = n.slide?;
        let left = 1.0 - (mono_ms().saturating_sub(since) as f32 / SLIDE_MS as f32).min(1.0);
        let k = left * left * left;
        if left <= 0.0 {
            n.slide = None;
        }
        Some((n.at.x + ((from.x - n.at.x) as f32 * k) as i32, n.at.y + ((from.y - n.at.y) as f32 * k) as i32, left <= 0.0))
    });
    unsafe {
        match to.flatten() {
            Some((x, y, over)) => {
                let _ = SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                if over {
                    let _ = KillTimer(h, SLIDE_TIMER);
                }
            }
            None => {
                let _ = KillTimer(h, SLIDE_TIMER);
            }
        }
    }
}

// ---------------------------------------------------------------- from the app

/// Settings changed.
pub fn set(wanted: &Wanted) {
    with(|x| x.wanted = wanted.clone());
    arrange();
}

/// The popup is open beside the clock, or no longer.
pub fn popup(at: Option<(HWND, Rect)>) {
    let at = at.map(|(h, r)| (h.0 as isize, r));
    if with(|x| std::mem::replace(&mut x.popup, at) != at) == Some(true) {
        arrange();
    }
}

/// Shows one. If there is one with the same key, that one changes.
pub fn show(card: Card) {
    let sound = card.sound;
    let there = with(|x| x.all.iter().any(|n| n.card.key == card.key));
    if there == Some(true) {
        change(card, true);
    } else {
        let hwnd = if card.camera { camwin::window(&card.title) } else { window() };
        let old = with(|x| {
            x.last += 1;
            let mut n = Note {
                id: x.last,
                hwnd,
                sheet: Sheet::new(look::popup(&theme::palette()), 1.0, Plan::default(), 0),
                cam: card.camera.then(camwin::View::new),
                order: 0,
                published: None,
                out: false,
                at: Rect::default(),
                slide: None,
                drag: None,
                left: card.seconds.map(|s| s * 1000),
                rings: (sound == Sound::Alarm).then(mono_ms),
                card,
            };
            let p = x.place();
            n.fit(p.scale(), x.wanted.columns, p.work.h - 2 * stack::shared_gap(p.dpi));
            n.order = x.end(&p, n.id);
            x.all.push(n);
            let stacked = x.all.iter().filter(|n| !n.out && n.cam.is_none()).count();
            let oldest = x.all.iter().filter(|n| !n.out && n.card.seconds.is_some() && n.drag.is_none()).min_by_key(|n| n.id);
            oldest.filter(|_| stacked > MOST).map(|n| n.id)
        });
        // (Windows makes the window known to others only once it is shown, which arranging does)
        if let Some(Some(id)) = old {
            close(id);
        }
        arrange();
    }
    play(sound);
}

/// Changes one that is there. `anew`: its time starts again. Returns whether there is one.
pub fn change(mut card: Card, anew: bool) -> bool {
    let changed = with(|x| {
        let columns = x.wanted.columns;
        let p = x.place();
        let n = x.all.iter_mut().find(|n| n.card.key == card.key)?;
        if card.counts && !anew {
            card.bar = n.card.bar.clone();
        }
        if n.card == card && !anew {
            return Some(None);
        }
        let before = n.size();
        if anew {
            n.left = card.seconds.map(|s| s * 1000);
            n.rings = (card.sound == Sound::Alarm).then(mono_ms);
        }
        n.card = card;
        n.fit(n.sheet.s, columns, p.work.h - 2 * stack::shared_gap(p.dpi));
        let after = n.size();
        if n.out {
            (n.at.w, n.at.h) = after;
        }
        Some(Some((n.hwnd, n.at, n.out, before != after, n.field())))
    });
    match changed.flatten() {
        None => false,
        Some(None) => true,
        Some(Some((h, at, out, grew, spot))) => {
            if grew && out {
                jump(h, at);
            } else if grew {
                arrange();
            }
            match spot {
                Some(s) => s.put(),
                None => field::place_in(h, None, font(13.5, 400, 1.0), 0, 0, ""),
            }
            paint_again(h);
            true
        }
    }
}

/// The window of a camera gets no pictures at the moment; `why`: if there is more to say.
pub fn pause(key: &str, why: &str) {
    let h = with(|x| {
        let n = x.all.iter_mut().find(|n| n.card.key == key)?;
        let live = n.card.live.map(|l| (l.0, false));
        let same = n.card.live == live && (why.is_empty() || n.card.text == why);
        n.card.live = live;
        if !why.is_empty() {
            n.card.text = why.into();
        }
        (!same).then_some(n.hwnd)
    });
    if let Some(h) = h.flatten() {
        paint_again(h);
    }
}

/// In front of the other windows.
pub fn front(key: &str) {
    let Some(Some((h, top))) = with(|x| x.all.iter().find(|n| n.card.key == key).map(|n| (n.hwnd, n.cam.as_ref().is_none_or(|v| v.on_top || v.full)))) else {
        return;
    };
    unsafe {
        let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        if !top {
            let _ = SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

pub fn has(key: &str) -> bool {
    with(|x| x.all.iter().any(|n| n.card.key == key)).unwrap_or(true)
}

pub fn close_key(key: &str) {
    close_where(|c| c.key == key);
}

pub fn close_where(which: impl Fn(&Card) -> bool) {
    let ids = with(|x| x.all.iter().filter(|n| which(&n.card)).map(|n| n.id).collect::<Vec<_>>());
    ids.unwrap_or_default().into_iter().for_each(close);
}

fn close(id: u32) {
    let gone = with(|x| {
        let i = x.all.iter().position(|n| n.id == id)?;
        let n = x.all.remove(i);
        if n.published.is_some() {
            popupstack::unpublish(n.hwnd);
            popupstack::tell_all();
        }
        if let (Some(_), Some(a)) = (&n.cam, &n.card.picture) {
            a.look_at(None);
        }
        let silent = n.rings.is_some() && x.all.iter().all(|n| n.rings.is_none());
        Some((n.hwnd, silent))
    });
    let Some((h, silent)) = gone.flatten() else { return };
    if silent {
        hush();
    }
    slotmark::show(None, h);
    field::forget(h);
    unsafe {
        let _ = DestroyWindow(h);
    }
    arrange();
}

/// Something was pressed. Returns what the card is called in the history, what follows from it, and what was typed.
pub fn done(id: u32, what: Do) -> Option<(String, Option<Then>, String)> {
    let (card, h) = with(|x| x.by_id(id).map(|n| (n.card.clone(), n.hwnd)))??;
    let then = match what {
        Do::Close if !card.closes => return None,
        Do::Close => None,
        Do::CloseAll => {
            close_where(|c| c.closes && !c.camera);
            return Some((card.past, None, String::new()));
        }
        Do::Back => {
            back(id);
            return None;
        }
        Do::Click => Some(card.click?),
        Do::Button(i) => Some(card.buttons.get(i)?.1.clone()),
        Do::Send => {
            if field::is_empty_in(h) {
                return None;
            }
            Some(card.reply?.1)
        }
    };
    let typed = if what == Do::Send { field::take_from(h) } else { String::new() };
    // (the countdown goes when the app says so, and a live card says what comes of it)
    if !matches!(then, Some(Then::Countdown(_) | Then::Live(_, true) | Then::Lamp)) {
        close(id);
    }
    Some((card.past, then, typed))
}

/// Into the stack again, at its end, with all of its time.
fn back(id: u32) {
    let h = with(|x| {
        let p = x.place();
        let order = x.end(&p, id);
        let n = x.by_id(id).filter(|n| n.out)?;
        (n.out, n.order, n.left) = (false, order, n.card.seconds.map(|s| s * 1000));
        n.sheet.s = 0.0;
        Some(n.hwnd)
    });
    if h.flatten().is_some() {
        arrange();
    }
}

/// `away`: nobody can see them now.
pub fn tick(now: u64, away: bool) {
    let pt = pointer();
    let over = with(|x| {
        let since = now.saturating_sub(std::mem::replace(&mut x.ticked, now)).min(1000);
        // (the mouse on one of them stops the clock of all: they would move away below it)
        let busy = x.all.iter().any(|n| n.drag.is_some() || !n.out && n.cam.is_none() && inside_rect(&n.at, pt) || field::has_focus(n.hwnd));
        let (mut over, mut fewer) = (vec![], vec![]);
        if !busy && !away && !tray::menu_open() {
            // (a reply that is half written waits)
            for n in x.all.iter_mut().filter(|n| !n.out && field::is_empty_in(n.hwnd)) {
                if let Some(left) = &mut n.left {
                    *left = left.saturating_sub(since);
                    if *left == 0 {
                        over.push(n.id);
                    }
                    if let (true, Some(b), Some(all)) = (n.card.counts, &mut n.card.bar, n.card.seconds) {
                        b.part = *left as f32 / (all * 1000) as f32;
                        fewer.push(n.id);
                    }
                }
            }
        }
        if !fewer.is_empty() {
            let (p, columns) = (x.place(), x.wanted.columns);
            for n in x.all.iter_mut().filter(|n| fewer.contains(&n.id)) {
                n.fit(n.sheet.s, columns, p.work.h - 2 * stack::shared_gap(p.dpi));
                paint_again(n.hwnd);
            }
        }
        let mut quiet = false;
        for n in &mut x.all {
            if n.rings.is_some_and(|r| now >= r + RING_MS) {
                n.rings = None;
                quiet = true;
            }
        }
        if quiet && x.all.iter().all(|n| n.rings.is_none()) {
            hush();
        }
        let look = (!x.all.is_empty() || x.popup_told.is_some()) && now >= x.looked + LOOK_MS;
        (over, look)
    });
    let Some((over, look)) = over else { return };
    over.into_iter().for_each(close);
    if look {
        arrange();
    }
}

pub fn close_all() {
    popup(None);
    close_where(|_| true);
}

fn pointer() -> POINT {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    pt
}

fn inside_rect(r: &Rect, pt: POINT) -> bool {
    pt.x >= r.x && pt.x < r.right() && pt.y >= r.y && pt.y < r.bottom()
}

// ---------------------------------------------------------------- sounds

/// A timer rings.
pub static RINGS: AtomicBool = AtomicBool::new(false);

pub fn play(s: Sound) {
    let alias = match s {
        Sound::None => return,
        Sound::Default => w!("Notification.Default"),
        Sound::Message => w!("Notification.IM"),
        Sound::Mail => w!("Notification.Mail"),
        Sound::Reminder => w!("Notification.Reminder"),
        Sound::Alarm => w!("Notification.Looping.Alarm2"),
    };
    // (Windows plays one at a time: a timer that rings goes on)
    if s != Sound::Alarm && RINGS.load(Relaxed) {
        return;
    }
    let more = if s == Sound::Alarm { SND_LOOP } else { SND_FLAGS(0) };
    if s == Sound::Alarm {
        RINGS.store(true, Relaxed);
    }
    unsafe {
        let _ = PlaySoundW(alias, None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT | more);
    }
}

fn hush() {
    RINGS.store(false, Relaxed);
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
    }
}

// ---------------------------------------------------------------- the windows

const CLASS: &str = "WindowsillNote";

fn window() -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let (c, t) = (wide(CLASS), wide("Windowsill notification"));
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc_),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(c.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        let h = CreateWindowExW(ex, PCWSTR(c.as_ptr()), PCWSTR(t.as_ptr()), WS_POPUP | WS_CLIPCHILDREN, 0, 0, 10, 10, None, None, hinst, None).expect("notification");
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const _, 4);
        panel::theme_frame(h, &look::popup(&theme::palette()));
        h
    }
}

pub(super) fn say(h: HWND, what: Do) {
    if let Some(Some(id)) = with(|x| x.find(h).map(|n| n.id)) {
        push(Cmd::Note(id, what));
    }
}

// for the windows of cameras

pub(super) fn note<R>(h: HWND, f: impl FnOnce(&mut Note) -> R) -> Option<R> {
    with(|x| x.find(h).map(f)).flatten()
}

/// Back to its place, from full screen.
pub(super) fn settle(h: HWND) {
    if let Some(at) = note(h, |n| n.at) {
        jump(h, at);
    }
    arrange();
}

pub(super) fn drag_begins(h: HWND) {
    let r = now_at(h);
    note(h, |n| {
        n.slide = None;
        n.drag = Some(Drag { from: pointer(), was: (r.x, r.y), moved: true });
    });
}

/// `resized`: an edge of it was pulled.
pub(super) fn drag_ends(h: HWND, resized: bool) {
    let r = now_at(h);
    let far = note(h, |n| {
        let was = n.drag.take().map_or((r.x, r.y), |d| d.was);
        let far = (r.x - was.0).abs().max((r.y - was.1).abs()) as f32 > 6.0 * n.sheet.s;
        if let Some(v) = n.cam.as_mut().filter(|_| resized) {
            (v.size, v.resized) = ((r.w, r.h), true);
        }
        n.at = r;
        far && !resized
    });
    slotmark::show(None, h);
    if far == Some(true) {
        dropped(h);
    } else {
        arrange();
    }
}

/// Where it would come into the stack, if it was let go there.
pub(super) fn slot_at(h: HWND, at: Rect) -> Option<Rect> {
    with(|x| {
        let id = x.find(h)?.id;
        x.slot(id, at).map(|s| s.1)
    })
    .flatten()
}

/// What a dragged one snaps to: the screen it is on, and the other windows of cameras.
pub(super) fn around(h: HWND, at: Rect) -> (Rect, Vec<Rect>) {
    let screen = sys::monitors().into_iter().map(|m| m.work).max_by_key(|m| m.overlap_area(&at)).unwrap_or(at);
    (screen, with(|x| x.all.iter().filter(|n| n.hwnd != h && n.cam.is_some() && !n.full()).map(|n| n.at).collect()).unwrap_or_default())
}

/// The end of a drag: into the stack where it was let go, or out of it.
fn dropped(h: HWND) {
    slotmark::show(None, h);
    let r = now_at(h);
    let resized = with(|x| {
        let id = x.find(h)?.id;
        let slot = x.slot(id, r);
        let columns = x.wanted.columns;
        let n = x.by_id(id)?;
        n.slide = None;
        if let Some((order, _)) = slot {
            if n.out {
                n.sheet.s = 0.0;
            }
            (n.out, n.order, n.left) = (false, order, n.card.seconds.map(|s| s * 1000));
            // (from where it was let go it slides to its place, or at once when it has another size)
            n.at = r;
            return None;
        }
        // (the screen it is on now may have another scale)
        let screen = sys::monitors().into_iter().map(|m| m.work).max_by_key(|m| m.overlap_area(&r)).unwrap_or(r);
        n.out = true;
        n.fit(sys::scale_at(screen), columns, screen.h);
        let (w, h) = n.size();
        if n.cam.is_some() {
            n.at = Rect::new(r.x, r.y, w, h);
            return Some((n.at, None));
        }
        let within = |v: i32, from: i32, to: i32| v.clamp(from, to.max(from));
        n.at = Rect::new(within(r.x, screen.x, screen.right() - w), within(r.y, screen.y, screen.bottom() - h), w, h);
        Some((n.at, n.field()))
    });
    if let Some(Some((at, spot))) = resized {
        jump(h, at);
        if let Some(s) = spot {
            s.put();
        }
    }
    arrange();
}

fn menu(h: HWND) {
    let Some(Some((id, out, closes, many))) = with(|x| {
        let many = x.all.iter().filter(|n| n.card.closes && n.cam.is_none()).count() > 1;
        x.find(h).map(|n| (n.id, n.out, n.card.closes, many))
    }) else {
        return;
    };
    let item = |id: u32, text: &str| MenuItem { id, text: text.into(), checked: false };
    let mut items = vec![];
    if out {
        items.push(item(1, "Back to Stack"));
    }
    if closes {
        items.push(item(2, "Close"));
    }
    if many {
        items.push(item(3, "Close All"));
    }
    if !items.is_empty() {
        tray::show_menu(items, None, move |n| {
            Cmd::Note(
                id,
                match n {
                    1 => Do::Back,
                    2 => Do::Close,
                    _ => Do::CloseAll,
                },
            )
        });
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp.0 & 0xffff) as i16 as i32, (lp.0 >> 16 & 0xffff) as i16 as i32);
    let sheet = |f: &mut dyn FnMut(&mut Note)| {
        with(|n| n.find(hwnd).map(f));
    };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let buf = Buffer::new(dc, r.right, r.bottom);
            sheet(&mut |n| n.sheet.paint(buf.dc));
            buf.blit(dc, r.right, r.bottom);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        // (for screenshots with PrintWindow)
        WM_PRINTCLIENT => {
            sheet(&mut |n| n.sheet.paint(HDC(wp.0 as *mut _)));
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let pt = pointer();
            let mut go = None;
            let mut changed = false;
            sheet(&mut |n| {
                let far = (5.0 * n.sheet.s) as i32;
                if let Some(d) = &mut n.drag {
                    let (dx, dy) = (pt.x - d.from.x, pt.y - d.from.y);
                    if d.moved || dx.abs().max(dy.abs()) > far {
                        d.moved = true;
                        go = Some((n.id, d.was.0 + dx, d.was.1 + dy));
                    }
                    return;
                }
                let h = n.sheet.hit(x, y).and_then(|e| e.act.clone());
                changed = h != n.sheet.hover;
                n.sheet.hover = h;
            });
            if let Some((id, x, y)) = go {
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                let slot = with(|n| n.slot(id, now_at(hwnd))).flatten();
                slotmark::show(slot.map(|s| s.1), hwnd);
            }
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            if changed {
                paint_again(hwnd);
            }
            LRESULT(0)
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            sheet(&mut |n| n.sheet.hover = None);
            paint_again(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (pt, r) = (pointer(), now_at(hwnd));
            sheet(&mut |n| {
                n.sheet.pressed = n.sheet.hit(x, y).and_then(|e| e.act.clone());
                if n.sheet.pressed.is_none() {
                    n.drag = Some(Drag { from: pt, was: (r.x, r.y), moved: false });
                    n.slide = None;
                }
            });
            SetCapture(hwnd);
            paint_again(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (mut moved, mut what) = (false, None);
            sheet(&mut |n| {
                if let Some(d) = n.drag.take() {
                    moved = d.moved;
                    what = (!moved).then_some(Do::Click);
                    return;
                }
                if let Some(a) = n.sheet.pressed.take() {
                    if let Some(Act::Note(d)) = n.sheet.hit(x, y).and_then(|e| e.act.clone()).filter(|b| same(&a, b)) {
                        what = Some(d);
                    }
                }
            });
            let _ = ReleaseCapture();
            if moved {
                dropped(hwnd);
            }
            paint_again(hwnd);
            if let Some(d) = what {
                say(hwnd, d);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            menu(hwnd);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            let mut moved = false;
            sheet(&mut |n| {
                n.sheet.pressed = None;
                moved = n.drag.take().is_some_and(|d| d.moved);
            });
            if moved {
                dropped(hwnd);
            }
            paint_again(hwnd);
            LRESULT(0)
        }
        // (the keyboard stays where it is, unless somebody wants to type a reply)
        WM_MOUSEACTIVATE => {
            let mut pt = pointer();
            let _ = ScreenToClient(hwnd, &mut pt);
            let mut types = false;
            sheet(&mut |n| types = n.sheet.plan.els.iter().any(|e| matches!(e.draw, Draw::Field) && inside(&n.sheet.spot(e), pt.x, pt.y)));
            if types {
                let _ = SetForegroundWindow(hwnd);
                field::focus_in(hwnd);
                return LRESULT(MA_ACTIVATE as isize);
            }
            LRESULT(MA_NOACTIVATE as isize)
        }
        // from the field for a reply
        WM_KEYDOWN if wp.0 == 0x0D => {
            say(hwnd, Do::Send);
            LRESULT(0)
        }
        WM_KEYDOWN if wp.0 == 0x1B => {
            say(hwnd, Do::Close);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => field::colors(HWND(lp.0 as *mut _), HDC(wp.0 as *mut _)),
        WM_TIMER if wp.0 == SLIDE_TIMER => {
            slide_on(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            say(hwnd, Do::Close);
            LRESULT(0)
        }
        m if m == popupstack::changed_message() => {
            arrange();
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Test hook.
pub fn type_reply(text: &str) {
    if let Some(Some(h)) = with(|x| x.all.iter().find(|n| n.card.reply.is_some()).map(|n| n.hwnd)) {
        field::set_in(h, text);
    }
}

/// Test hook: where they are, the first one first.
pub fn places() -> Vec<(String, Rect, bool)> {
    let all: HashMap<u32, _> = with(|x| x.all.iter().map(|n| (n.id, (n.card.key.clone(), now_at(n.hwnd), n.out))).collect()).unwrap_or_default();
    let mut ids: Vec<_> = all.into_iter().collect();
    ids.sort_by_key(|(id, _)| *id);
    ids.into_iter().map(|(_, n)| n).collect()
}
