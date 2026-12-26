//! Live cards: one notification that keeps itself up to date, and a line in the popup until it is over. Some are
//! of devices chosen in Settings, others come from an automation.

use crate::app::designer::{model, renew};
use crate::app::notes::{self, Bar, Card, Then};
use crate::app::notify::When;
use crate::app::panel::{self, Act};
use crate::app::state::App;
use crate::app::ui::s;
use crate::app::{look, sys, theme};
use crate::{LiveRow, SettingsWindow};
use slint::Model;
use std::collections::HashMap;
use windowsill::core::button::titled;
use windowsill::core::glyph;
use windowsill::core::home::{number, short_name};
use windowsill::core::limit::typed;
use windowsill::core::live::{suits, Step, Track, Wish, Words, AFTER};
use windowsill::core::notice::Notice;
use windowsill::core::pc::is_own;
use windowsill::core::protocol::Device;

const LOOK_MS: u64 = 1000;
/// An automation that forgot to end one.
const FORGOTTEN_MS: u64 = 24 * 3_600_000;
pub const BAR: u32 = 0xff9a5c;

/// A line in the popup.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub icon: String,
    pub color: u32,
    pub title: String,
    pub short: String,
    /// Below it: how far it is, or words.
    pub part: Option<f32>,
    pub below: String,
    pub act: Act,
}

#[derive(Default)]
struct Watched {
    track: Track,
    words: Words,
    goes: bool,
    /// Its card has been on the screen.
    shown: bool,
}

#[derive(Default)]
pub struct Live {
    devices: HashMap<String, Watched>,
    /// From automations, by their tags, and when each was last heard of.
    sent: Vec<(Notice, u64)>,
    looked: u64,
    lines: Vec<Line>,
    /// The device whose target could not be read in Settings.
    note: String,
    /// What "Add a Device" offers.
    offered: Vec<String>,
}

fn key(id: &str) -> String {
    format!("live:{id}")
}

/// When that was, as a clock shows it.
fn clock(ago: u64) -> String {
    let t = chrono::Local::now() - chrono::Duration::milliseconds(ago as i64);
    t.format(if sys::twelve_hours() { "%-I:%M %p" } else { "%H:%M" }).to_string()
}

impl App {
    pub(super) fn live_tick(&mut self, now: u64) {
        if now < self.live.looked + LOOK_MS {
            return;
        }
        self.live.looked = now;
        self.live.sent.retain(|(_, at)| now < at + FORGOTTEN_MS);
        // (without Home Assistant nobody knows; what is there stays)
        if self.is_online() {
            let all: Vec<(String, Wish)> = self.settings.live.iter().map(|(id, w)| (id.clone(), *w)).collect();
            for (id, wish) in all {
                if let Some(d) = self.home.device(&id) {
                    self.live_look(&id, &d, wish, now);
                }
            }
        }
        let lines = self.live_lines();
        if lines != self.live.lines {
            self.live.lines = lines;
            if panel::is_open() {
                panel::update(self.panel_state());
            }
        }
    }

    fn live_look(&mut self, id: &str, d: &Device, wish: Wish, now: u64) {
        let name = self.name_of(id, d);
        let waits = self.live_waits(id);
        let w = self.live.devices.entry(id.into()).or_default();
        if w.track.is_there() && w.shown && !waits && !notes::has(&key(id)) {
            w.track.closed();
        }
        let step = w.track.look(d, wish, now);
        w.goes = matches!(step, Step::Goes | Step::Rings);
        if step == Step::None {
            return;
        }
        // (of one that does not answer for a moment, the last that was known)
        if d.available || w.words == Words::default() {
            w.words = w.track.words(d, &name, now, clock);
        }
        match step {
            Step::Rings => {
                let (title, text, first) = (w.words.title.clone(), w.words.text.clone(), w.words.bar.is_some() && !w.track.is_there());
                log::info!("a live card");
                if !first {
                    self.remember(&title, &text, &format!("device:{id}"));
                }
                match self.when(false) {
                    When::Now => self.live_show(id),
                    When::Later => self.hold_live(id),
                    When::Bell => {}
                }
            }
            Step::Over(word) => {
                self.live_never_mind(id);
                if word {
                    if let Some(c) = self.live_card(id, true) {
                        notes::change(c, true);
                    }
                } else {
                    notes::close_key(&key(id));
                }
                self.live.devices.entry(id.into()).and_modify(|w| w.shown = false);
            }
            _ => {
                if let Some(c) = self.live_card(id, false) {
                    notes::change(c, false);
                }
            }
        }
    }

    /// With a sound. Again if it is there already.
    pub(super) fn live_show(&mut self, id: &str) {
        if !self.live.devices.get(id).is_some_and(|w| w.goes) {
            return;
        }
        if let Some(c) = self.live_card(id, false) {
            notes::show(c);
            self.live.devices.entry(id.into()).and_modify(|w| w.shown = true);
        }
    }

    fn live_look_of(&self, id: &str, d: &Device) -> (String, u32) {
        let color = if d.kind == "sensor" { notes::ORANGE } else { look::hues(&theme::palette(), id, d).1 };
        (self.icon_of(id, d), color)
    }

    fn live_card(&self, id: &str, over: bool) -> Option<Card> {
        let d = self.home.device(id)?;
        let w = &self.live.devices.get(id)?.words;
        let (icon, color) = self.live_look_of(id, &d);
        let mut c = Card::new(&key(id), &icon, color, &w.title, &w.text);
        c.click = Some(Then::Used(windowsill::core::notice::Used::Device(id.into())));
        if over {
            return Some(c);
        }
        c.seconds = None;
        c.bar = w.bar.clone().map(|(part, left, right)| Bar { part, color: BAR, left, right });
        if let Some((name, _)) = &w.end {
            let state = w.title.rsplit(' ').next().unwrap_or_default();
            c.buttons = vec![(name.to_string(), Then::Live(id.into(), true)), (format!("Leave It {}", titled(state)), Then::Live(id.into(), false))];
        }
        Some(c)
    }

    /// A button on it: ends it, or leaves it as it is.
    pub(super) fn live_pressed(&mut self, id: &str, end: bool) {
        let Some(w) = self.live.devices.get_mut(id) else { return };
        w.track.leave();
        if let Some((_, action)) = w.words.end.clone().filter(|_| end) {
            self.act(id, action);
        }
    }

    // ---------------------------------------------------------------- from an automation

    /// Notes that it is there. Returns whether it is only an update, which makes no sound.
    pub(super) fn live_sent(&mut self, n: &Notice) -> bool {
        let there = self.live.sent.iter().any(|(o, _)| o.tag == n.tag);
        self.live.sent.retain(|(o, _)| o.tag != n.tag);
        if !n.live || n.tag.is_none() {
            return false;
        }
        self.live.sent.push((Notice { picture: None, ..n.clone() }, sys::mono_ms()));
        there && !n.ring
    }

    pub(super) fn live_taken_back(&mut self, tag: &str) {
        self.live.sent.retain(|(n, _)| n.tag.as_deref() != Some(tag));
    }

    // ---------------------------------------------------------------- in the popup

    pub(super) fn live_lines(&self) -> Vec<Line> {
        let mut out: Vec<Line> = vec![];
        for id in self.settings.live.keys() {
            let (Some(w), Some(d)) = (self.live.devices.get(id).filter(|w| w.goes), self.home.device(id)) else {
                continue;
            };
            let (icon, color) = self.live_look_of(id, &d);
            out.push(Line {
                icon,
                color: if w.words.bar.is_some() { BAR } else { color },
                title: w.words.title.clone(),
                short: w.words.short.clone(),
                part: w.words.bar.as_ref().map(|b| b.0),
                below: w.words.below.clone(),
                act: Act::Open { device: id.clone() },
            });
        }
        for (n, _) in &self.live.sent {
            let title = n.title.as_deref().unwrap_or("").trim();
            out.push(Line {
                icon: glyph::known(n.icon.as_deref(), "message-text").into(),
                color: BAR,
                title: if title.is_empty() { n.message.trim().into() } else { title.into() },
                short: n.progress.map(|p| format!("{}%", p.round())).unwrap_or_default(),
                part: n.progress.map(|p| (p / 100.0) as f32),
                below: if title.is_empty() { String::new() } else { n.message.trim().into() },
                act: Act::Notice(n.id.clone()),
            });
        }
        out
    }

    // ---------------------------------------------------------------- Settings

    pub fn fill_live(&mut self, w: &SettingsWindow) {
        let mut rows = vec![];
        let mut offered = vec![];
        let mut names = vec![s("Add a Device")];
        for (room, devices) in self.by_room() {
            for (id, d) in devices.iter().filter(|(id, _)| !is_own(id)) {
                let Some(counts) = suits(d) else { continue };
                let name = short_name(&d.name, &room).to_string();
                let Some(wish) = self.settings.live.get(id) else {
                    offered.push(id.clone());
                    names.push(s(&format!("{name} ({room})")));
                    continue;
                };
                let after = wish.after.unwrap_or(0);
                rows.push(LiveRow {
                    id: s(id),
                    name: s(&name),
                    about: s(&room),
                    icon: self.icon_image(&self.icon_of(id, d)),
                    counts,
                    target: s(&wish.target.map(number).unwrap_or_default()),
                    index: AFTER.iter().position(|a| *a == after).unwrap_or(0) as i32,
                    note: s(if self.live.note == *id { "This is not a number, so it was not saved" } else { "" }),
                });
            }
        }
        renew(w.get_live_rows(), rows, |r| w.set_live_rows(r));
        // (a new list would close one that is open)
        if offered != self.live.offered || w.get_live_choices().row_count() != names.len() {
            self.live.offered = offered;
            w.set_live_choices(model(names));
        }
        w.set_live_choice(0);
    }

    pub fn add_live(&mut self, choice: i32) {
        let Some(id) = usize::try_from(choice - 1).ok().and_then(|i| self.live.offered.get(i)).cloned() else {
            return;
        };
        let counts = self.home.device(&id).and_then(|d| suits(&d)) == Some(true);
        self.put_live(&id, Some(Wish { target: None, after: (!counts).then_some(10) }));
    }

    pub fn set_live_target(&mut self, id: &str, text: &str) {
        match typed(text) {
            Ok(target) => {
                self.live.note.clear();
                if self.settings.live.get(id).is_some_and(|w| w.target != target) {
                    self.put_live(id, Some(Wish { target, after: None }));
                }
            }
            Err(()) => self.live.note = id.into(),
        }
        self.refresh();
    }

    pub fn set_live_after(&mut self, id: &str, index: i32) {
        let after = AFTER.get(index.max(0) as usize).copied();
        self.put_live(id, Some(Wish { target: None, after }));
    }

    /// None: no longer.
    pub fn put_live(&mut self, id: &str, wish: Option<Wish>) {
        match wish {
            Some(w) => self.settings.live.insert(id.into(), w),
            None => self.settings.live.remove(id),
        };
        self.live.devices.remove(id);
        self.live_never_mind(id);
        notes::close_key(&key(id));
        self.save();
        self.refresh();
    }
}
