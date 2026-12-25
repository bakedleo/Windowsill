//! What cameras see: a picture on their tiles that is renewed now and then, live video on the page of a camera and
//! in its own window (`camwin`), and a card with live video when somebody is at the door.

use crate::app::film::Player;
use crate::app::notes::{self, Bar, Card, Sound, Then};
use crate::app::notify::When;
use crate::app::panel;
use crate::app::pictures::Art;
use crate::app::state::{App, Screen};
use crate::app::ui::s;
use crate::app::{camwin, designer::model, sys};
use crate::SettingsWindow;
use slint::Model;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use windows::Win32::Foundation::HWND;
use windowsill::core::home::short_name;
use windowsill::core::notice::Used;
use windowsill::core::protocol::{self, Action, Device};
use windowsill::core::tiles::Size;

const DOOR: &str = "door";
/// Home Assistant sends the video of so many cameras to a PC at once (MAX_WATCHES in video.py).
const AT_ONCE: usize = 3;
/// A picture on a tile is renewed after so long, while the popup is open.
const STILL_MS: u64 = 15_000;
/// So long an answer may take.
const LATE_MS: u64 = 20_000;
/// A camera that sends nothing is tried again.
const AGAIN_MS: u64 = 10_000;
/// How long the card for the door stays.
const DOOR_SECONDS: u64 = 20;
/// An event that is older than this many seconds is no news.
const JUST_NOW: f64 = 30.0;

/// A lamp with a button beside the video.
#[derive(Debug, Clone, PartialEq)]
pub struct Lamp {
    pub id: String,
    pub name: String,
    pub on: bool,
}

#[derive(Default)]
struct Still {
    /// And when it came.
    art: Option<(Arc<Art>, u64)>,
    /// When to ask for another one.
    next: u64,
}

/// A camera that is being looked at.
struct Watch {
    id: String,
    seq: u32,
    /// None: it sends nothing at the moment.
    player: Option<Player>,
    /// Stays the same when the video begins again.
    art: Arc<Art>,
    video: bool,
    live: bool,
    shape: u32,
    /// When to try again.
    again: u64,
}

#[derive(Default)]
pub struct Cameras {
    stills: HashMap<String, Still>,
    watches: Vec<Watch>,
    /// Those with a window of their own, the first one first.
    open: Vec<String>,
    /// One that is about to get one.
    opening: Option<String>,
    /// Those whose sound is on. (Each window begins without it, as in Porchlight.)
    loud: Vec<String>,
    /// How old the pictures in the popup are, as it says now.
    ages: Vec<(String, String)>,
    /// What Settings offers: doorbells, cameras, lights.
    offered: [Vec<String>; 3],
}

fn ago(ms: u64) -> String {
    match ms / 1000 {
        0..=4 => "Just now".into(),
        s if s < 60 => format!("{} s ago", s / 5 * 5),
        s => format!("{} min ago", s / 60),
    }
}

/// What the window of a camera is called among the notifications.
fn key(id: &str) -> String {
    format!("camera:{id}")
}

/// Width by height, in thousandths.
fn shape(a: &Art) -> u32 {
    (a.shape() * 1000.0) as u32
}

/// What could be a doorbell.
fn rings(d: &Device) -> bool {
    const NOT: [&str; 20] = [
        "door",
        "window",
        "garage_door",
        "opening",
        "lock",
        "battery",
        "battery_charging",
        "connectivity",
        "plug",
        "power",
        "moisture",
        "smoke",
        "gas",
        "carbon_monoxide",
        "problem",
        "tamper",
        "update",
        "heat",
        "cold",
        "light",
    ];
    d.kind == "event" || d.kind == "binary_sensor" && !d.class.as_deref().is_some_and(|c| NOT.contains(&c))
}

fn is_camera(d: &Device) -> bool {
    d.kind == "camera"
}

impl App {
    /// The camera whose page is open.
    fn page_camera(&self) -> Option<String> {
        self.page_device().filter(|id| panel::is_open() && self.home.device(id).is_some_and(|d| is_camera(&d)))
    }

    /// Looks at the cameras that are shown live, and at no other.
    pub(super) fn look_at_cameras(&mut self) {
        let now = sys::mono_ms();
        let opening = self.cameras.opening.clone();
        self.cameras.open.retain(|id| notes::has(&key(id)) || opening.as_ref() == Some(id));
        self.cameras.loud.retain(|id| self.cameras.open.contains(id));
        let mut want: Vec<String> = vec![];
        if self.is_online() && !self.locked() {
            let door = notes::has(DOOR).then(|| self.settings.door.camera.clone());
            for id in door.into_iter().chain(self.cameras.open.iter().rev().cloned()).chain(self.page_camera()) {
                if !want.contains(&id) && self.home.device(&id).is_some_and(|d| is_camera(&d) && d.available) {
                    want.push(id);
                }
            }
            for id in want.iter().skip(AT_ONCE) {
                notes::pause(&key(id), "Only three cameras can be live at once");
            }
            want.truncate(AT_ONCE);
        }
        let (keep, gone): (Vec<Watch>, Vec<Watch>) = std::mem::take(&mut self.cameras.watches).into_iter().partition(|w| want.contains(&w.id));
        self.cameras.watches = keep;
        for w in gone.iter().filter(|w| w.player.is_some()) {
            self.say(protocol::watch_stop(w.seq));
        }
        for w in &gone {
            notes::pause(&key(&w.id), "");
        }
        for id in want {
            let art = match self.cameras.watches.iter().find(|w| w.id == id) {
                Some(w) if w.player.is_some() || now < w.again => continue,
                Some(w) => Some((w.art.clone(), w.video)),
                None => None,
            };
            self.watch_camera(&id, art);
        }
        self.set_sound();
    }

    fn set_sound(&self) {
        for w in &self.cameras.watches {
            w.art.sound.volume.store(self.volume(&w.id), Ordering::Relaxed);
            w.art.sound.on.store(self.cameras.loud.contains(&w.id), Ordering::Relaxed);
        }
    }

    fn volume(&self, id: &str) -> u32 {
        self.settings.volumes.get(id).copied().unwrap_or(100)
    }

    /// The camera that this window shows.
    fn camera_in(&self, h: HWND) -> Option<String> {
        notes::note(h, |n| n.card.key.strip_prefix("camera:").map(String::from)).flatten()
    }

    /// Turns the sound of a window on or off.
    pub(super) fn camera_sound(&mut self, h: HWND) {
        let Some(id) = self.camera_in(h) else { return };
        if self.cameras.loud.contains(&id) {
            self.cameras.loud.retain(|l| *l != id);
        } else if self.cameras.watches.iter().any(|w| w.id == id && w.live && !w.art.sound.there.load(Ordering::Relaxed)) {
            return camwin::toast(h, "This camera sends no sound");
        } else {
            self.cameras.loud.push(id);
        }
        self.set_sound();
        self.camera_cards();
    }

    /// Ten percent louder, which also turns it on, or less loud.
    pub(super) fn camera_volume(&mut self, h: HWND, up: bool) {
        let Some(id) = self.camera_in(h) else { return };
        let was = self.volume(&id);
        let new = if up { (was + 10).min(100) } else { was.saturating_sub(10) };
        if new == 100 {
            self.settings.volumes.remove(&id);
        } else {
            self.settings.volumes.insert(id.clone(), new);
        }
        self.save();
        self.set_sound();
        camwin::toast(h, &format!("Volume {new}%"));
        if up && !self.cameras.loud.contains(&id) {
            self.camera_sound(h);
        }
    }

    /// Asks for what a camera sees. `was`: it goes on from there.
    fn watch_camera(&mut self, id: &str, was: Option<(Arc<Art>, bool)>) {
        let seq = self.next_seq() as u32;
        let (art, video) = was.unwrap_or_else(|| (Arc::new(Art::moving()), true));
        self.cameras.watches.retain(|w| w.id != id);
        self.say(protocol::watch(seq, id, video));
        let shape = shape(&art);
        self.cameras.watches.push(Watch { id: id.into(), seq, player: Some(Player::new(seq, art.clone())), art, video, live: false, shape, again: 0 });
    }

    pub(super) fn film_came(&mut self, seq: u32, kind: u8, data: Vec<u8>) {
        if let Some(p) = self.cameras.watches.iter().find(|w| w.seq == seq).and_then(|w| w.player.as_ref()) {
            p.put(kind, data);
        }
    }

    /// There is a new picture.
    pub(super) fn frame(&mut self, art: Arc<Art>) {
        let Some(w) = self.cameras.watches.iter_mut().find(|w| w.art == art && w.player.is_some()) else {
            return;
        };
        let new = shape(&art);
        if !std::mem::replace(&mut w.live, true) | (std::mem::replace(&mut w.shape, new) != new) {
            return self.refresh();
        }
        if self.page_camera().is_some_and(|id| self.cameras.watches.iter().any(|w| w.id == id && w.art == art)) {
            panel::again();
        }
        notes::again(&art);
    }

    /// Windows cannot decode it: single pictures then.
    pub(super) fn no_video(&mut self, seq: u32) {
        if let Some(w) = self.cameras.watches.iter().find(|w| w.seq == seq && w.video) {
            let (id, art) = (w.id.clone(), w.art.clone());
            self.say(protocol::watch_stop(seq));
            self.watch_camera(&id, Some((art, false)));
        }
    }

    pub(super) fn watch_over(&mut self, seq: u32) {
        if let Some(w) = self.cameras.watches.iter_mut().find(|w| w.seq == seq) {
            (w.player, w.live, w.again) = (None, false, sys::mono_ms() + AGAIN_MS);
        }
    }

    /// The connection is gone.
    pub(super) fn forget_cameras(&mut self) {
        for w in &mut self.cameras.watches {
            (w.player, w.live, w.again) = (None, false, 0);
        }
        self.cameras.stills.values_mut().for_each(|s| s.next = 0);
    }

    // ---------------------------------------------------------------- the pictures on the tiles

    /// The cameras on the screen that are shown by a picture.
    fn still_cameras(&self) -> Vec<String> {
        let all: Vec<String> = match &self.screen {
            Screen::Grid => {
                self.settings.popup.pages.get(self.page).map(|p| p.tiles.iter().filter(|t| t.size != Size::Small).map(|t| t.device.clone()).collect()).unwrap_or_default()
            }
            _ => self.shown_devices(),
        };
        all.into_iter().filter(|id| self.home.device(id).is_some_and(|d| is_camera(&d) && d.available)).collect()
    }

    pub(super) fn want_stills(&mut self) {
        if !self.is_online() {
            return;
        }
        let now = sys::mono_ms();
        for id in self.still_cameras() {
            // (it is live already)
            if self.page_camera().as_ref() == Some(&id) && self.cameras.watches.iter().any(|w| w.id == id && w.live) {
                continue;
            }
            let still = self.cameras.stills.entry(id.clone()).or_default();
            if now >= still.next {
                still.next = now + LATE_MS;
                self.say(protocol::picture(&id));
            }
        }
    }

    pub(super) fn still_came(&mut self, id: &str, art: Option<Arc<Art>>) {
        let now = sys::mono_ms();
        let still = self.cameras.stills.entry(id.into()).or_default();
        still.next = now + STILL_MS;
        if let Some(a) = art {
            still.art = Some((a, now));
        }
    }

    /// What there is of the cameras on the screen, and how old it is.
    pub(super) fn camera_views(&self) -> Vec<(String, Arc<Art>, String)> {
        let now = sys::mono_ms();
        let page = self.page_camera();
        let view = |id: String| {
            let w = self.cameras.watches.iter().find(|w| w.id == id && page.as_ref() == Some(&id) && !w.art.is_empty());
            let (art, age) = match w {
                Some(w) => (w.art.clone(), if w.live { "Live".to_string() } else { "Not live".into() }),
                None => self.cameras.stills.get(&id)?.art.as_ref().map(|(a, at)| (a.clone(), ago(now.saturating_sub(*at))))?,
            };
            Some((id, art, age))
        };
        self.still_cameras().into_iter().filter_map(view).collect()
    }

    pub(super) fn camera_tick(&mut self) {
        self.look_at_cameras();
        if !panel::is_open() {
            return;
        }
        self.want_stills();
        let ages: Vec<(String, String)> = self.camera_views().into_iter().map(|v| (v.0, v.2)).collect();
        if ages != self.cameras.ages {
            self.cameras.ages = ages;
            panel::update(self.panel_state());
        }
    }

    // ---------------------------------------------------------------- windows with live video

    /// The light at the door, for a camera that looks at it.
    pub(super) fn lamp(&self, camera: &str) -> Option<Lamp> {
        let door = &self.settings.door;
        let d = self.home.device(&door.light).filter(|d| d.available && door.camera == camera)?;
        Some(Lamp { id: door.light.clone(), name: self.name_of(&door.light, &d), on: d.on == Some(true) })
    }

    pub(super) fn lamp_pressed(&mut self) {
        let id = self.settings.door.light.clone();
        if let Some(d) = self.home.device(&id) {
            self.act(&id, if d.on == Some(true) { Action::Off } else { Action::On });
        }
    }

    fn camera_card(&self, key: &str, id: &str) -> Option<Card> {
        let d = self.home.device(id)?;
        let w = self.cameras.watches.iter().find(|w| w.id == id)?;
        let name = self.name_of(id, &d);
        let (title, text) = if key == DOOR { ("Someone is at the door", name.as_str()) } else { (name.as_str(), "") };
        let mut c = Card::new(key, if key == DOOR { "doorbell-video" } else { "cctv" }, notes::INDIGO, title, text);
        c.picture = Some(w.art.clone());
        c.live = Some((w.shape, w.live));
        c.camera = key != DOOR;
        c.loud = c.camera && self.cameras.loud.iter().any(|l| l == id);
        c.seconds = None;
        c.sound = Sound::None;
        if let Some(l) = self.lamp(id) {
            c.buttons.push((format!("{} {}", l.name, if l.on { "off" } else { "on" }), Then::Lamp));
            if c.camera {
                c.icon = if l.on { "lightbulb-on" } else { "lightbulb-outline" }.into();
            }
        }
        if key == DOOR {
            c.seconds = Some(DOOR_SECONDS);
            c.counts = true;
            c.bar = Some(Bar { part: 1.0, color: notes::INDIGO, left: String::new(), right: String::new() });
            c.sound = Sound::Reminder;
            c.click = Some(Then::Camera(id.into()));
            c.buttons.push(("Close".into(), Then::Used(Used::Stop)));
        }
        Some(c)
    }

    /// Brings the windows with live video up to date.
    pub(super) fn camera_cards(&mut self) {
        let door = self.settings.door.camera.clone();
        let windows = self.cameras.open.iter().map(|id| (key(id), id.clone()));
        for (key, id) in std::iter::once((DOOR.to_string(), door)).chain(windows) {
            if !notes::has(&key) {
                continue;
            }
            if let Some(c) = self.camera_card(&key, &id) {
                notes::change(c, false);
            }
        }
    }

    fn show_camera(&mut self, key: &str, id: &str) -> bool {
        if !self.cameras.watches.iter().any(|w| w.id == id) {
            self.watch_camera(id, None);
        }
        let Some(c) = self.camera_card(key, id) else { return false };
        notes::show(c);
        true
    }

    /// Opens the window of a camera, if it is not open yet.
    pub(super) fn open_camera(&mut self, id: &str) {
        if notes::has(&key(id)) {
            return notes::front(&key(id));
        }
        if !self.is_online() || !self.home.device(id).is_some_and(|d| is_camera(&d)) {
            return;
        }
        // (the oldest one gives way: Home Assistant would not send its video any more)
        self.cameras.open.retain(|id| notes::has(&key(id)));
        while self.cameras.open.len() >= AT_ONCE {
            notes::close_key(&key(&self.cameras.open.remove(0)));
        }
        self.cameras.open.push(id.into());
        self.cameras.opening = Some(id.into());
        self.look_at_cameras();
        self.show_camera(&key(id), id);
        self.cameras.opening = None;
        self.refresh();
    }

    /// A click on a camera: its window opens, or closes.
    pub(super) fn toggle_camera(&mut self, id: &str) {
        if notes::has(&key(id)) {
            notes::close_key(&key(id));
            self.refresh();
        } else {
            self.open_camera(id);
        }
    }

    // ---------------------------------------------------------------- the door

    pub(super) fn door_on(&self) -> bool {
        self.settings.door.on.unwrap_or(!sys::has_porchlight())
    }

    /// A device is about to change to `new`: somebody may have rung.
    pub(super) fn door_rang(&mut self, id: &str, new: &Device) {
        if id != self.settings.door.bell || id.is_empty() || !new.available || !self.door_on() {
            return;
        }
        let Some(old) = self.home.device(id) else { return };
        let rang = match new.kind.as_str() {
            "event" => new.state != old.state && new.age.is_some_and(|a| a < JUST_NOW),
            // (one that was away for a moment has not rung)
            _ => old.available && old.state.as_deref() != Some("on") && new.state.as_deref() == Some("on"),
        };
        if rang {
            log::info!("somebody is at the door");
            self.at_the_door();
        }
    }

    pub(super) fn at_the_door(&mut self) {
        const PAST: &str = "Someone was at the door";
        let camera = self.settings.door.camera.clone();
        let name = self.home.device(&camera).filter(|d| d.available).map(|d| self.name_of(&camera, &d));
        let launch = if camera.is_empty() { String::new() } else { format!("device:{camera}") };
        match (name, self.when(false)) {
            (Some(name), When::Now) => {
                self.remember(PAST, &name, &launch);
                self.show_camera(DOOR, &camera);
            }
            (name, _) => self.report(PAST, &name.unwrap_or_default(), &launch),
        }
    }

    // ---------------------------------------------------------------- Settings

    pub fn fill_door(&mut self, w: &SettingsWindow) {
        let mut offered: [Vec<String>; 3] = Default::default();
        let mut names = [vec![s("Choose a doorbell")], vec![s("Choose a camera")], vec![s("No light")]];
        for (room, devices) in self.by_room() {
            for (id, d) in devices {
                let which = match d.kind.as_str() {
                    "camera" => 1,
                    "light" | "switch" => 2,
                    _ if rings(&d) => 0,
                    _ => continue,
                };
                names[which].push(s(&format!("{} ({room})", short_name(&d.name, &room))));
                offered[which].push(id);
            }
        }
        let door = &self.settings.door;
        let chosen = [&door.bell, &door.camera, &door.light];
        w.set_door_there(!offered[1].is_empty() || !door.camera.is_empty());
        w.set_door_on(self.door_on());
        w.set_door_porchlight(sys::has_porchlight());
        let at = |i: usize| offered[i].iter().position(|id| id == chosen[i]).map_or(0, |n| n as i32 + 1);
        let at = [at(0), at(1), at(2)];
        let [bells, cameras, lights] = names;
        // (a new list would close one that is open)
        if offered != self.cameras.offered || w.get_door_bells().row_count() != bells.len() {
            self.cameras.offered = offered;
            w.set_door_bells(model(bells));
            w.set_door_cameras(model(cameras));
            w.set_door_lights(model(lights));
        }
        w.set_door_bell(at[0]);
        w.set_door_camera(at[1]);
        w.set_door_light(at[2]);
    }

    /// `which`: doorbell, camera or light. `choice` 0: none.
    pub fn set_door(&mut self, which: usize, choice: i32) {
        let id = usize::try_from(choice - 1).ok().and_then(|i| self.cameras.offered[which].get(i)).cloned().unwrap_or_default();
        let door = &mut self.settings.door;
        *[&mut door.bell, &mut door.camera, &mut door.light][which] = id;
        notes::close_key(DOOR);
        self.save();
        self.refresh();
    }

    pub fn set_door_on(&mut self, on: bool) {
        self.settings.door.on = Some(on);
        self.save();
        self.refresh();
    }

    /// The button in Settings.
    pub fn try_door(&mut self) {
        let camera = self.settings.door.camera.clone();
        if self.is_online() && self.home.device(&camera).is_some_and(|d| d.available) {
            self.show_camera(DOOR, &camera);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_old_a_picture_is() {
        assert_eq!((ago(900), ago(14_000), ago(59_900), ago(125_000)), ("Just now".into(), "10 s ago".into(), "55 s ago".into(), "2 min ago".into()));
    }

    #[test]
    fn what_could_be_a_doorbell() {
        let d = |kind: &str, class: Option<&str>| Device { kind: kind.into(), class: class.map(Into::into), ..Default::default() };
        assert!(rings(&d("event", Some("doorbell"))) && rings(&d("binary_sensor", None)) && rings(&d("binary_sensor", Some("occupancy"))));
        assert!(!rings(&d("binary_sensor", Some("window"))) && !rings(&d("light", None)));
    }
}
