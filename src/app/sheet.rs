//! What a window of the app shows: a list of `El`ements, how they are painted, and which of them the mouse is on.
//! The panel and the notifications are both such sheets.

use crate::app::gdi::fill;
use crate::app::graph::{self, Graph};
use crate::app::look;
use crate::app::paint::G;
use crate::app::panel::Act;
use crate::app::pictures::Art;
use crate::app::sys::mono_ms;
use crate::app::text::{self, colorref, font, Align, Font};
use crate::app::theme::Palette;
use std::collections::HashMap;
use std::sync::Arc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windowsill::core::appearance::{clear, mix};
use windowsill::core::glyph;
use windowsill::core::protocol::Action;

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
    /// A tile that is a slider: from bottom to top, or from left to right.
    Level {
        across: bool,
        level: u8,
        low: u8,
        /// Where blinds are open that close both ways: the nearer to it, the more of `fill` is seen.
        middle: Option<u8>,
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
}

pub struct El {
    pub zone: Zone,
    pub r: RECT,
    pub draw: Draw,
    pub act: Option<Act>,
    /// The number of the tile it is part of.
    pub tile: Option<usize>,
    /// The color of a text where the slider of its tile has reached it.
    pub over: Option<u32>,
}

/// Whether `e` is on the slider `s`.
fn behind(s: &El, e: &El) -> bool {
    let (x, y) = ((e.r.left + e.r.right) / 2, (e.r.top + e.r.bottom) / 2);
    s.zone == e.zone && matches!(s.draw, Draw::Level { .. }) && inside(&s.r, x, y)
}

/// How long a slider takes to its place.
const GLIDE_MS: u64 = 240;

/// The device of a slider, and where it stands.
fn slider(e: &El) -> Option<(&str, u8)> {
    match (&e.act, &e.draw) {
        (Some(Act::Slide { device, .. }), Draw::Level { level, .. } | Draw::Slider { level, .. }) => Some((device, *level)),
        _ => None,
    }
}

#[derive(Default)]
pub struct Plan {
    pub els: Vec<El>,
    pub w: i32,
    pub head: i32,
    pub body: i32,
    pub foot: i32,
    /// Its height never changes, whatever is on it.
    pub fixed: Option<i32>,
    /// The open list: its width and height. Where it is and how much of it is seen is only known with the window.
    pub over: (i32, i32),
    pub fly: RECT,
    /// Names that a tile does not show, for the mouse.
    pub tips: Vec<(RECT, String)>,
    /// Behind it all.
    pub lights: Vec<look::Light>,
}

pub fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

pub fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// The same button, whatever its level or direction is at the moment.
pub fn same(a: &Act, b: &Act) -> bool {
    match (a, b) {
        (Act::Slide { device: a, .. }, Act::Slide { device: b, .. }) => a == b,
        (Act::Do { device: a, action: Action::On | Action::Off }, Act::Do { device: b, action: Action::On | Action::Off }) => a == b,
        (Act::Do { device: a, action: Action::Press("play" | "pause") }, Act::Do { device: b, action: Action::Press("play" | "pause") }) => a == b,
        (Act::Do { device: a, action: Action::Group(x, _) }, Act::Do { device: b, action: Action::Group(y, _) }) => a == b && x == y,
        (Act::Do { device: a, action: Action::Mute(_) }, Act::Do { device: b, action: Action::Mute(_) }) => a == b,
        _ => a == b,
    }
}

/// A slider that is held: where the mouse was, where the slider was, and how far it is to the full level.
#[derive(Clone, Copy)]
pub struct Grip {
    pub from: (i32, i32),
    level: f32,
    far: (f32, f32),
    low: f32,
}

impl Grip {
    pub fn level(&self, x: i32, y: i32) -> f32 {
        let part = |now: i32, from: i32, far: f32| if far == 0.0 { 0.0 } else { (now - from) as f32 / far * 100.0 };
        (self.level + part(x, self.from.0, self.far.0) + part(y, self.from.1, self.far.1)).clamp(self.low, 100.0)
    }
}

/// Adds elements with positions in unscaled pixels.
pub struct Maker {
    pub els: Vec<El>,
    pub s: f32,
    pub zone: Zone,
    pub tile: Option<usize>,
    /// Left edge and width of the controls of a device.
    pub at: (f32, f32),
    /// Width of what is laid out, and how far it is moved to the right.
    pub w: f32,
    pub dx: f32,
    /// And down.
    pub dy: f32,
}

impl Maker {
    pub fn new(s: f32, zone: Zone, w: f32) -> Maker {
        Maker { els: vec![], s, zone, tile: None, at: (60.0, w - 84.0), w, dx: 0.0, dy: 0.0 }
    }
    pub fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    pub fn put(&mut self, x: f32, y: f32, w: f32, h: f32, draw: Draw, act: Option<Act>) {
        let r = RECT { left: self.px(x + self.dx), top: self.px(y + self.dy), right: self.px(x + self.dx + w), bottom: self.px(y + self.dy + h) };
        self.els.push(El { zone: self.zone, r, draw, act, tile: self.tile, over: None });
    }
    pub fn text(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, size: f32, weight: u16, color: u32) {
        let font = font(size, weight, self.s);
        self.put(x, y, w, h, Draw::Text { text: text.into(), font, color, align: Align::Left }, None);
    }
    pub fn icon(&mut self, x: f32, y: f32, w: f32, h: f32, name: &str, size: f32, color: u32) {
        let size = self.px(size);
        self.put(x, y, w, h, Draw::Icon { name: name.into(), color, size }, None);
    }
}

/// How long a page takes to come in.
pub const FLIP_MS: u64 = 190;

pub struct Sheet {
    pub pal: Palette,
    pub s: f32,
    pub plan: Plan,
    /// Height of the window.
    pub h: i32,
    pub scroll: i32,
    /// The same for the open list.
    pub list_scroll: i32,
    /// The tip that is shown.
    pub tip: Option<usize>,
    pub hover: Option<Act>,
    /// Where the mouse is over a graph.
    pub over: Option<i32>,
    pub pressed: Option<Act>,
    /// Only shown once the keyboard is used.
    pub focus: Option<Act>,
    /// The page that is leaving: what was on it, to which side it goes, and since when.
    pub flip: Option<(Vec<El>, i32, u64)>,
    /// How loud the user speaks, 0 to 100.
    pub level: u8,
    /// Where the mouse holds the slider that is pressed. What it does may be a step beside that.
    pub held: Option<f32>,
    /// Sliders on their way: from where, to where, and since when.
    pub glides: HashMap<String, (f32, u8, u64)>,
}

impl Sheet {
    pub fn new(pal: Palette, s: f32, plan: Plan, h: i32) -> Sheet {
        Sheet {
            pal,
            s,
            plan,
            h,
            scroll: 0,
            list_scroll: 0,
            tip: None,
            hover: None,
            over: None,
            pressed: None,
            focus: None,
            flip: None,
            level: 0,
            held: None,
            glides: HashMap::new(),
        }
    }

    /// Where an element is in the window.
    pub fn spot(&self, e: &El) -> RECT {
        let (fly, dy) = match e.zone {
            Zone::Head => (0, 0),
            Zone::Body => (0, self.plan.head - self.scroll),
            Zone::Foot => (0, self.h - self.plan.foot),
            Zone::Over => (self.plan.fly.left, self.plan.fly.top - self.list_scroll),
        };
        RECT { left: e.r.left + fly, top: e.r.top + dy, right: e.r.right + fly, bottom: e.r.bottom + dy }
    }

    /// How much of the flip is still to come, 1 to 0, and its side.
    pub fn flipping(&self) -> Option<(f32, i32)> {
        let (_, side, since) = self.flip.as_ref()?;
        let k = 1.0 - mono_ms().saturating_sub(*since) as f32 / FLIP_MS as f32;
        (k > 0.0).then_some((k * k * k, *side))
    }

    /// Where a slider is drawn.
    fn stands(&self, e: &El) -> f32 {
        let Some((device, level)) = slider(e) else {
            return match e.draw {
                Draw::Level { level, .. } | Draw::Slider { level, .. } => level as f32,
                _ => 0.0,
            };
        };
        if let (Some(at), Some(Act::Slide { device: pressed, .. })) = (self.held, &self.pressed) {
            if pressed == device {
                return at;
            }
        }
        match self.glides.get(device) {
            Some((from, _, since)) => {
                let k = 1.0 - (mono_ms().saturating_sub(*since) as f32 / GLIDE_MS as f32).min(1.0);
                level as f32 + (from - level as f32) * k * k * k
            }
            None => level as f32,
        }
    }

    /// How near blinds are to where they are open, 0 to 1. None: a slider that only fills.
    fn nearness(&self, e: &El) -> Option<f32> {
        let Draw::Level { middle: Some(open), .. } = e.draw else { return None };
        let (at, open) = (self.stands(e), open as f32);
        let side = if at > open { 100.0 - open } else { open };
        Some(if side > 0.0 { (1.0 - (at - open).abs() / side).clamp(0.0, 1.0) } else { 1.0 })
    }

    /// Where all of them are now, for `glide`.
    pub fn standing(&self) -> HashMap<String, f32> {
        self.plan.els.iter().filter_map(|e| Some((slider(e)?.0.to_string(), self.stands(e)))).collect()
    }

    /// The sliders go to their new places from where they were. True: some are on their way.
    pub fn glide(&mut self, was: HashMap<String, f32>) -> bool {
        let now = mono_ms();
        let mut on = HashMap::new();
        for (device, level) in self.plan.els.iter().filter_map(slider) {
            match (self.glides.get(device), was.get(device)) {
                (Some(g), _) if g.1 == level => _ = on.insert(device.to_string(), *g),
                (_, Some(from)) if (from - level as f32).abs() >= 1.0 => _ = on.insert(device.to_string(), (*from, level, now)),
                _ => {}
            }
        }
        self.glides = on;
        self.gliding()
    }

    /// Whether some are still on their way; forgets those that are there.
    pub fn gliding(&mut self) -> bool {
        self.glides.retain(|_, g| mono_ms() < g.2 + GLIDE_MS);
        !self.glides.is_empty()
    }

    /// A list is open.
    pub fn lists(&self) -> bool {
        self.plan.over.1 > 0
    }

    /// Puts the open list beside `at`, below it where there is room.
    pub fn put_list(&mut self, at: RECT) {
        let ((w, h), k) = (self.plan.over, (8.0 * self.s) as i32);
        let view = h.min(self.h - 2 * k);
        let x = at.left.min(self.plan.w - k - w).max(k);
        let gap = k / 2;
        let y = if at.bottom + gap + view <= self.h - k { at.bottom + gap } else { at.top - gap - view };
        let y = if y < k { (at.bottom + gap).min(self.h - k - view).max(k) } else { y };
        self.plan.fly = rect(x, y, w, view);
        self.list_scroll = self.list_scroll.clamp(0, h - view);
    }

    pub fn view_height(&self) -> i32 {
        self.h - self.plan.head - self.plan.foot
    }

    pub fn max_scroll(&self) -> i32 {
        (self.plan.body - self.view_height()).max(0)
    }

    /// Everything that can be pressed there, from top to bottom.
    pub fn at(&self, x: i32, y: i32) -> impl Iterator<Item = &El> {
        let in_body = y >= self.plan.head && y < self.h - self.plan.foot;
        let lists = self.lists();
        let in_list = lists && inside(&self.plan.fly, x, y);
        let there = move |e: &El| match e.zone {
            Zone::Over => in_list,
            Zone::Body => !lists && in_body,
            _ => !lists,
        };
        self.plan.els.iter().rev().filter(move |e| e.act.is_some() && there(e) && inside(&self.spot(e), x, y))
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<&El> {
        self.at(x, y).next()
    }

    pub fn find(&self, act: &Act) -> Option<&El> {
        let lists = self.lists();
        self.plan.els.iter().find(|e| lists == (e.zone == Zone::Over) && e.act.as_ref().is_some_and(|a| same(a, act)))
    }

    /// Takes hold of a slider at a place in the window.
    pub fn grip(&self, e: &El, x: i32, y: i32) -> Option<Grip> {
        let (w, h) = ((e.r.right - e.r.left) as f32, (e.r.bottom - e.r.top) as f32);
        match e.draw {
            // (it goes on from where it is)
            Draw::Level { across, low, .. } => Some(Grip { from: (x, y), level: self.stands(e), far: if across { (w, 0.0) } else { (0.0, -h) }, low: low as f32 }),
            Draw::Slider { low, .. } => {
                let (k, low) = (8.0 * self.s, low as f32);
                let w = (w - 2.0 * k) * 100.0 / (100.0 - low);
                let level = low + (x as f32 - self.spot(e).left as f32 - k) / w * 100.0;
                Some(Grip { from: (x, y), level, far: (w, 0.0), low })
            }
            _ => None,
        }
    }

    /// The background, from `y` on, as wide as the window.
    pub fn behind(&self, dc: HDC, y: i32, h: i32) {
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

    /// What the open list stands on.
    fn list_back(&self, dc: HDC) {
        let (p, s, f) = (&self.pal, self.s, self.plan.fly);
        let (w, h, r) = (f.right - f.left, f.bottom - f.top, 14.0 * s);
        let g = G::new(dc);
        g.round_soft(f.left, f.top + (4.0 * s) as i32, w, h, r, 0x000000, 14.0 * s, if p.dark { 0.55 } else { 0.28 });
        g.round_rect(f.left, f.top, w, h, r, crate::app::lists::back(p), 255);
        g.round_outline(f.left, f.top, w, h, r, mix(p.line, p.text, 0.08), s.max(1.0).floor());
        if self.plan.over.1 > h {
            let bar = (h * h / self.plan.over.1).max((24.0 * s) as i32);
            let y = f.top + (h - bar) * self.list_scroll / (self.plan.over.1 - h);
            let bw = (3.0 * s).round() as i32;
            g.round_rect(f.right - bw - (3.0 * s) as i32, y, bw, bar, bw as f32 / 2.0, p.text_faint, 160);
        }
    }

    /// The name of a tile that does not show it, below the tile.
    fn name(&self, dc: HDC, r: &RECT, name: &str) {
        let (p, s) = (&self.pal, self.s);
        let f = font(12.0, 600, s);
        let (w, h) = (text::measure(name, f) + (20.0 * s) as i32, (26.0 * s) as i32);
        let x = ((r.left + r.right - w) / 2).min(self.plan.w - w - 4).max(4);
        let y = (r.bottom + self.plan.head - self.scroll - h / 5).min(self.h - h - 4);
        let g = G::new(dc);
        g.round_rect(x, y, w, h, 8.0 * s, crate::app::lists::back(p), 255);
        g.round_outline(x, y, w, h, 8.0 * s, p.line, s.max(1.0).floor());
        drop(g);
        text::draw(dc, rect(x, y, w, h), name, f, p.text, Align::Center);
    }

    pub fn paint(&self, dc: HDC) {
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
                    Zone::Over if self.lists() => {
                        SelectClipRgn(dc, None);
                        self.list_back(dc);
                        let (f, line) = (self.plan.fly, s.max(1.0) as i32);
                        CreateRectRgn(f.left + line, f.top + line, f.right - line, f.bottom - line)
                    }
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
                    Draw::Text { text, font, color, align } => {
                        let l = e.over.and_then(|over| self.plan.els.iter().find(|s| behind(s, e)).map(|s| (over, s)));
                        match l {
                            // (where the slider is behind it, in the other color)
                            Some((over, l)) => {
                                if let Some(near) = self.nearness(l) {
                                    text::draw(dc, r, text, *font, if near > 0.5 { over } else { *color }, *align);
                                    continue;
                                }
                                let at = self.spot(l);
                                let end = (at.left + dx + ((at.right - at.left) as f32 * self.stands(l) / 100.0).round() as i32).clamp(r.left, r.right);
                                for (left, right, c) in [(r.left, end, over), (end, r.right, *color)].into_iter().filter(|p| p.0 < p.1) {
                                    unsafe {
                                        let was = SaveDC(dc);
                                        IntersectClipRect(dc, left, r.top, right, r.bottom);
                                        text::draw(dc, r, text, *font, c, *align);
                                        let _ = RestoreDC(dc, was);
                                    }
                                }
                            }
                            None => text::draw(dc, r, text, *font, *color, *align),
                        }
                    }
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
                    Draw::Slider { low, track, fill, .. } => {
                        let k = 8.0 * s;
                        let (l, len) = (r.left as f32 + k, w as f32 - 2.0 * k);
                        let x = l + len * (self.stands(e) - *low as f32).max(0.0) / (100 - *low) as f32;
                        let th = (6.0 * s).round() as i32;
                        let y = cy as i32 - th / 2;
                        g.round_rect(l as i32, y, len as i32, th, th as f32 / 2.0, *track, 255);
                        g.round_rect(l as i32, y, (x - l) as i32, th, th as f32 / 2.0, *fill, 255);
                        g.circle(x, cy, if hot { 9.0 * s } else { k }, 0xffffff);
                        g.ring(x, cy, if hot { 9.0 * s } else { k }, clear(0x000000, 0.25), s);
                    }
                    Draw::Level { across, back, fill, radius, middle, .. } => {
                        let level = self.stands(e);
                        let near = self.nearness(e);
                        match (near, middle) {
                            (Some(near), Some(open)) => {
                                g.round_rect(r.left, r.top, w, h, radius * s, mix(*back, *fill, near), 255);
                                // a mark where it is open, and a handle where it is
                                let ink = mix(p.text, 0xffffff, near);
                                let (long, thick) = (if *across { w } else { h } as f32, if *across { h } else { w } as f32);
                                let pad = 5.5 * s;
                                let place = |at: f32| {
                                    let k = pad + (long - 2.0 * pad) * at / 100.0;
                                    if *across {
                                        k
                                    } else {
                                        long - k
                                    }
                                };
                                let bar = |at: f32, from: f32, len: f32, wide: f32, alpha: u8| {
                                    let (a, wide) = ((place(at) - wide / 2.0).round() as i32, (wide.round() as i32).max(1));
                                    let (x, y, bw, bh) = if *across { (a, from as i32, wide, len as i32) } else { (from as i32, a, len as i32, wide) };
                                    g.round_rect(r.left + x, r.top + y, bw, bh, wide as f32 / 2.0, ink, alpha);
                                };
                                let tick = (thick * 0.12).max(5.0 * s);
                                bar(*open as f32, 0.0, tick, 2.0 * s, 150);
                                bar(*open as f32, thick - tick, tick, 2.0 * s, 150);
                                if *across && thick > 60.0 * s {
                                    // (between its two ends there are words)
                                    bar(level, 4.0 * s, 14.0 * s, 5.0 * s, 200);
                                    bar(level, thick - 18.0 * s, 14.0 * s, 5.0 * s, 200);
                                } else {
                                    let inset = (thick * 0.2).max(7.0 * s);
                                    bar(level, inset, thick - 2.0 * inset, 5.0 * s, 140);
                                }
                            }
                            _ => g.round_level(r.left, r.top, w, h, radius * s, *back, *fill, level / 100.0, *across),
                        }
                        if level < 100.0 || near.is_some() {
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
        if let Some((r, name)) = self.tip.and_then(|i| self.plan.tips.get(i)).filter(|_| !self.lists()) {
            self.name(dc, r, name);
        }
        // a long list: how far down it is
        if self.max_scroll() > 0 && !self.lists() {
            let view = self.view_height();
            let bar = (view * view / self.plan.body).max((24.0 * s) as i32);
            let y = self.plan.head + (view - bar) * self.scroll / self.max_scroll();
            let bw = (3.0 * s).round() as i32;
            G::new(dc).round_rect(self.plan.w - bw - (3.0 * s) as i32, y, bw, bar, bw as f32 / 2.0, p.text_faint, 160);
        }
    }
}
