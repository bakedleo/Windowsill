//! The app itself: what is shared, what is pinned, and what every command does.

use crate::app::assistant;
use crate::app::auto::Autos;
use crate::app::buttons::Editor;
use crate::app::cards;
use crate::app::designer::Designer;
use crate::app::ears::Ears;
use crate::app::net::{self, Link, NetMsg, Target};
use crate::app::notify::When;
use crate::app::numbers::Known;
use crate::app::weather::Forecast;
use crate::app::panel::{self, Act, Light, NoticeRow, Question, RoomRow, State, View};
use crate::app::pictures::Art;
use crate::app::tiles::{self, Mate, TileView};
use crate::app::timing::Timing;
use crate::app::tray::{self, Look, MenuItem, Spec};
use crate::app::ui::{PAGE_CONNECTION, PAGE_POPUP, PAGE_THIS_PC, PAGE_UPDATES};
use crate::app::ui_queue::{push, Chosen, Cmd};
use crate::app::updater::{self, UpdateMsg};
use crate::app::voice::Voice;
use crate::app::{camwin, notes, pc, sys, theme};
use crate::SettingsWindow;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use windowsill::core::button::{is_button, Run};
use windowsill::core::chat::Chat;
use windowsill::core::demo::Demo;
use windowsill::core::glyph;
use windowsill::core::home::{badge, from_level, group_volumes, short_name, song_at, stepped, Home, TOGETHER};
use windowsill::core::limit::Side;
use windowsill::core::notice::{self, History, Notice, Used};
use windowsill::core::picture::named;
use windowsill::core::pc::{self as pc_core, Facts, PcAction, Plan, Wish};
use windowsill::core::protocol::{self, Action, Device, FromHome, Room};
use windowsill::core::settings::{Pin, Settings};
use windowsill::core::shortcut::Shortcut;
use windowsill::core::tiles::Tile;
use windowsill::core::{risk, watch};

pub struct Args {
    pub after_update: Option<u32>,
}

#[derive(Default)]
pub struct Update {
    pub checking: bool,
    pub status: String,
    pub notes: String,
    pub available: Option<String>,
    pub ready: Option<String>,
    pub install_when_ready: bool,
    /// The user pressed "Check now": no notification about what they see anyway.
    pub asked: bool,
    next_check: u64,
}

/// What the popup shows.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Screen {
    /// The page of the popup it was left on.
    Grid,
    /// Everything about one device.
    Page(String),
    /// The notifications that came.
    Notices,
    Assistant,
    /// A room, mostly a pinned one.
    Room(String),
    /// A pinned device, from its own icon.
    Pinned(String),
}

enum Online {
    Yes,
    Connecting,
    No(String),
}

/// Between two messages while a slider moves.
const SLIDE_MS: u64 = 150;
pub(super) const NOTE_MS: u64 = 6000;
/// After the last press on plus or minus, until the number is sent.
const STEP_MS: u64 = 600;
/// How long a scene looks pressed.
pub(super) const RAN_MS: u64 = 1500;
/// After "Monitors off", until they go off: the hand is still on the mouse, and would wake them.
const DARK_MS: u64 = 1200;
/// A change this soon after it was asked for here is no news.
const OWN_MS: u64 = 60_000;
/// How long an answer to a notification waits for the connection.
const ANSWER_MS: u64 = 60_000;
/// Before Home Assistant's shutdown and the like.

fn history_file() -> std::path::PathBuf {
    sys::data_dir().join("notifications.json")
}

pub struct App {
    pub rt: Arc<tokio::runtime::Runtime>,
    pub settings: Settings,
    pub settings_win: Option<SettingsWindow>,
    pub styled: Cell<bool>,
    pub home: Home,
    pub pairing: bool,
    pub update: Update,
    args: Args,
    pub(super) started: u64,
    signalled: bool,
    pub(super) link: Option<Link>,
    runs: u64,
    online: Online,
    /// The version of the integration that was reached last.
    pub(super) integration: Option<semver::Version>,
    /// Home Assistant removed this PC.
    thrown_out: bool,
    seq: u64,
    pub(super) screen: Screen,
    /// The page of the popup.
    pub(super) page: usize,
    pub(super) design: Designer,
    pub(super) note: Option<(String, u64)>,
    slid_at: u64,
    /// When a picture slider was moved here.
    pub(super) pictured_at: u64,
    slide: Option<(String, u8)>,
    /// While the common volume of a group moves: whose, and the volumes it began with.
    together: Option<(String, Vec<(String, u8)>)>,
    /// Numbers that are still being changed with plus and minus: what to send, and when.
    steps: HashMap<String, (Action, u64)>,
    /// What waits for a yes.
    pub(super) ask: Option<(String, Action)>,
    pub(super) ran: Option<(String, u64)>,
    pub(super) chat: Chat,
    /// Whether Home Assistant lets this PC use the assistant, and whether that understands speech.
    pub(super) offer: (bool, bool),
    /// The assistant has a voice in Home Assistant.
    pub(super) speaks: bool,
    /// The answer that is being read out with it.
    pub(super) reading: Option<u32>,
    pub(super) ears: Ears,
    pub(super) voice: Voice,
    /// After this answer was read out, the microphone goes on again.
    pub(super) follow_up: bool,
    /// The popup came by itself. When it goes again, once that is known.
    pub(super) linger: Option<Option<u64>>,
    /// Why the microphone does not work.
    pub(super) mic_note: String,
    /// Buttons of the user's own that are at work.
    pub(super) runs_now: Vec<Run>,
    pub(super) editor: Editor,
    /// Covers by device: the mark of the one asked for, and the picture once it came.
    art: HashMap<String, (String, Option<Arc<Art>>)>,
    /// The last day of the sensors that were looked at, and when it was asked for.
    pub(super) days: HashMap<String, (u64, Known)>,
    /// What weather services expect, and when they were asked.
    pub(super) forecasts: HashMap<String, (u64, Arc<Forecast>)>,
    /// Sensors that are beyond a limit, and on which side.
    pub(super) beyond: HashMap<String, Side>,
    pub(super) live: crate::app::live::Live,
    pub(super) cameras: crate::app::camera::Cameras,
    /// What is wrong with a limit that was typed, and whose it is.
    pub(super) limit_note: (String, String),
    pub(super) facts: Option<Box<Facts>>,
    /// The last settled state of each device, and when something was last asked of one here.
    seen: HashMap<String, String>,
    did: HashMap<String, u64>,
    pub(super) history: History,
    /// Answers to notifications that wait for the connection: which, the action, the reply, until when.
    unsent: Vec<(String, String, Option<String>, u64)>,
    /// Those that Home Assistant has not confirmed yet.
    sent: HashSet<u64>,
    /// What Home Assistant was told of this PC over this connection.
    told: String,
    pub(super) timing: Timing,
    /// The settings before a setup file was loaded.
    pub(super) previous: Option<Box<Settings>>,
    countdown: Option<Plan>,
    countdown_shown: bool,
    pub(super) auto: Autos,
    pub(super) background: crate::app::service::Background,
}

impl App {
    pub fn new(rt: Arc<tokio::runtime::Runtime>, args: Args) -> App {
        let settings = if sys::is_demo() { Demo::default().settings() } else { Settings::load(&sys::config_dir().join("settings.json")) };
        theme::set_appearance(&settings.appearance);
        updater::tidy(settings.updates.bad.clone(), None);
        let now = sys::mono_ms();
        let mut a = App {
            rt,
            settings,
            settings_win: None,
            styled: Cell::new(true),
            home: Home::default(),
            pairing: false,
            update: Update { next_check: now + 10_000, ..Default::default() },
            args,
            started: now,
            signalled: false,
            link: None,
            runs: 0,
            online: Online::Connecting,
            thrown_out: false,
            seq: 0,
            screen: Screen::Grid,
            page: 0,
            design: Designer::default(),
            note: None,
            slid_at: 0,
            pictured_at: 0,
            slide: None,
            together: None,
            steps: HashMap::new(),
            ask: None,
            ran: None,
            chat: Chat::default(),
            offer: (false, false),
            speaks: false,
            reading: None,
            ears: Ears::default(),
            voice: Voice::default(),
            follow_up: false,
            linger: None,
            mic_note: String::new(),
            runs_now: vec![],
            editor: Editor::default(),
            art: HashMap::new(),
            integration: None,
            days: HashMap::new(),
            forecasts: HashMap::new(),
            beyond: HashMap::new(),
            live: Default::default(),
            cameras: Default::default(),
            limit_note: Default::default(),
            facts: None,
            seen: HashMap::new(),
            did: HashMap::new(),
            history: if sys::is_demo() { History::default() } else { History::load(&history_file()) },
            unsent: vec![],
            sent: HashSet::new(),
            told: String::new(),
            timing: Timing::default(),
            previous: None,
            countdown: None,
            countdown_shown: false,
            auto: Autos::default(),
            background: Default::default(),
        };
        a.set_shortcuts();
        a.refresh();
        a
    }

    pub fn save(&self) {
        if let Err(e) = self.settings.save(&sys::config_dir().join("settings.json")) {
            log::error!("settings cannot be saved: {e}");
        }
    }

    // ---------------------------------------------------------------- the connection

    /// Opens the connection anew, if this PC is paired.
    pub fn connect(&mut self) {
        self.link = None;
        self.runs += 1;
        self.forget_plans();
        self.online = Online::Connecting;
        if !self.settings.paired() {
            return;
        }
        if sys::is_demo() {
            self.link = Some(net::demo(&self.rt, self.runs));
            return;
        }
        let c = &self.settings.connection;
        let Some(address) = windowsill::core::address::parse(&c.address) else {
            self.online = Online::No("The address of Home Assistant is not valid".into());
            return;
        };
        match sys::unprotect(&c.key) {
            Ok(key) => {
                self.thrown_out = false;
                self.link = Some(net::open(&self.rt, self.runs, Target { address, pc_id: c.pc_id.clone(), key, certificates: c.certificates.clone() }));
            }
            Err(e) => {
                // (settings from another Windows account or PC)
                log::error!("the key cannot be read: {e:#}");
                self.online = Online::No("The saved key cannot be read here. Disconnect and pair again".into());
            }
        }
    }

    // ---------------------------------------------------------------- this PC as a device

    /// Tells Home Assistant about this PC, if something it may see is new.
    pub fn tell_pc(&mut self) {
        if let Some(f) = &mut self.facts {
            if f.presets != self.settings.presets {
                f.presets = self.settings.presets.clone();
            }
        }
        let (Online::Yes, Some(l), Some(f)) = (&self.online, &self.link, &self.facts) else {
            return;
        };
        // (one that happens at once is none)
        let text = self.settings.pc.message(f, self.countdown.as_ref().filter(|p| p.span > 0));
        if text != self.told {
            l.say(text.clone());
            self.told = text;
        }
    }

    /// A notification from Home Assistant, or taking one away again.
    fn notified(&mut self, seq: i64, action: &str, data: &serde_json::Value) {
        if !self.settings.pc.notify {
            return self.answer(seq, Some("This PC does not allow that"));
        }
        if action == "clear_notification" {
            let tag = data.get("tag").and_then(|t| t.as_str()).unwrap_or_default();
            self.history.remove(tag);
            self.never_mind(Some(tag));
            self.take_back(tag);
            self.live_taken_back(tag);
            self.answer(seq, None);
        } else {
            let Some(mut n) = Notice::read(data) else {
                return self.answer(seq, Some("This version of Windowsill does not understand it"));
            };
            log::info!("a notification from Home Assistant");
            if n.aloud && self.settings.pc.speak && (n.critical || !self.in_the_way()) {
                let text = [n.title.as_deref().unwrap_or(""), &n.message].iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(". ");
                self.announce(text, n.chime);
                if n.only_aloud {
                    return self.answer(seq, None);
                }
            }
            n.update = self.live_sent(&n);
            match n.update {
                true => self.history.update(&n, chrono::Utc::now().timestamp()),
                false => self.history.add(&n, chrono::Utc::now().timestamp()),
            }
            if n.update && self.notice_waits(n.tag.as_deref()) {
                // (nobody has seen it yet: it comes as it is now)
                n.update = false;
            }
            if panel::is_open() && self.screen == Screen::Notices {
                self.history.see();
            }
            // (the later one with a tag takes the place of the one before)
            if n.tag.is_some() {
                self.never_mind(n.tag.as_deref());
            }
            match self.when(n.critical) {
                _ if n.update => self.show_notice(n),
                When::Now => self.show_notice(n),
                When::Later => self.hold_back(n),
                When::Bell => {}
            }
            self.answer(seq, None);
        }
        self.save_history();
    }

    pub(super) fn save_history(&self) {
        if let Err(e) = self.history.save(&history_file()) {
            log::warn!("the notifications cannot be stored: {e}");
        }
    }

    /// Something was done with a notification.
    pub(super) fn used(&mut self, u: Used, typed: String) {
        match u {
            Used::Open(id) => self.open_notice(&id),
            Used::Press(id, n) => match self.history.get(&id).and_then(|p| p.actions.get(n)).cloned() {
                Some(action) => self.answer_notice(id, action, None),
                None => self.report("Not sent to Home Assistant", "This notification is too old.", ""),
            },
            // (sent without having typed anything)
            Used::Reply(_) if typed.trim().is_empty() => {}
            Used::Reply(id) => self.answer_notice(id, "reply".into(), Some(typed)),
            Used::Device(id) => {
                self.open_panel(tray::MAIN);
                if self.device(&id).is_some() {
                    self.screen = Screen::Page(id);
                    self.refresh();
                }
            }
            Used::Again(name) => self.once_more(&name),
            Used::Notices => self.show_notices(),
            Used::Stop => {}
            Used::Updates => self.open_settings(Some(PAGE_UPDATES)),
            Used::ThisPc => self.open_settings(Some(PAGE_THIS_PC)),
            Used::Nothing => self.open_settings(None),
        }
    }

    /// What a click on a notification leads to: its page or room, or else the list of them all.
    fn open_notice(&mut self, id: &str) {
        let (url, room, launch) = self.history.get(id).map(|p| (p.url.clone(), p.room.clone(), p.launch.clone())).unwrap_or_default();
        if !launch.is_empty() {
            return self.used(Used::read(&launch), String::new());
        }
        if let Some(page) = url.and_then(|u| notice::page(&u, &self.settings.connection.address)) {
            sys::open_url(&page);
            return;
        }
        self.open_panel(tray::MAIN);
        self.screen = match room.filter(|r| self.home.room(r).is_some()) {
            Some(r) => Screen::Room(r),
            None => {
                self.see_notices();
                Screen::Notices
            }
        };
        self.refresh();
    }

    pub(super) fn see_notices(&mut self) {
        if self.history.unseen() {
            self.history.see();
            self.save_history();
        }
    }

    fn answer_notice(&mut self, id: String, action: String, reply: Option<String>) {
        if self.is_online() {
            let seq = self.next_seq();
            if let Some(l) = &self.link {
                l.say(notice::answer(seq, &id, &action, reply.as_deref()));
                self.sent.insert(seq);
            }
        } else {
            // (the app may have been started by this very click)
            self.unsent.push((id, action, reply, sys::mono_ms() + ANSWER_MS));
        }
    }

    fn not_answered(&mut self, why: &str) {
        log::info!("an answer to a notification did not arrive: {why}");
        self.report("Not sent to Home Assistant", why, "");
    }

    fn asked(&mut self, seq: i64, action: &str, data: &serde_json::Value) {
        if matches!(action, "notify" | "clear_notification") {
            return self.notified(seq, action, data);
        }
        if let Some(w) = Wish::read(action, data) {
            return self.wished(seq, w);
        }
        let error = match PcAction::read(action, data) {
            None => "This version of Windowsill cannot do that",
            Some(a) if !self.settings.pc.allows(a) => "This PC does not allow that",
            Some(_) if data.get("force").and_then(serde_json::Value::as_bool) == Some(true) && !self.settings.pc.force => "This PC does not allow a shutdown despite unsaved work",
            Some(a) => {
                log::info!("Home Assistant asks: {a:?}");
                if !a.counts_down() {
                    pc::act(a, false, tray::window(), Some(seq));
                    return;
                }
                self.announce_power(Plan::new(a, data, sys::mono_ms(), self.settings.pc.delay));
                self.answer(seq, None);
                return;
            }
        };
        log::warn!("Home Assistant asked for {action}: {error}");
        self.answer(seq, Some(error));
    }

    pub(super) fn announce_power(&mut self, mut plan: Plan) {
        // (asked again: the time that runs already counts)
        if self.countdown.map(|c| c.action) == Some(plan.action) {
            return;
        }
        plan.ends = chrono::Utc::now().timestamp() + (plan.span / 1000) as i64;
        self.countdown = Some(plan);
        // (at once: the next tick does it, when the answer is on its way)
        self.countdown_shown = plan.span > 0;
        if self.countdown_shown {
            self.show_countdown(&plan);
        }
        self.tell_pc();
    }

    /// What an automation announced does not come after all.
    pub(super) fn cancel_power(&mut self, action: &str) {
        if self.countdown.is_some_and(|c| c.warning && Some(c.action) == PcAction::read(action, &serde_json::Value::Null)) {
            self.end_countdown(false);
        }
    }

    fn wished(&mut self, seq: i64, mut w: Wish) {
        let mut unknown = String::new();
        if let Wish::Preset(_, way, name, levels) = &mut w {
            match named(&self.settings.presets, *way, name) {
                Ok(l) => *levels = Some(l),
                Err(e) => unknown = e,
            }
        }
        let error = match &w {
            w if !self.settings.pc.grants(w) => "This PC does not allow that",
            _ if !unknown.is_empty() => &unknown,
            Wish::Cancel => {
                self.end_countdown(false);
                return self.answer(seq, None);
            }
            Wish::Camera(id) if self.home.device(id).is_some_and(|d| d.kind == "camera") => {
                self.open_camera(id);
                return self.answer(seq, None);
            }
            Wish::Camera(_) => "This PC does not have that camera",
            _ => {
                log::info!("Home Assistant asks: {w:?}");
                return pc::wish(w, Some(seq));
            }
        };
        log::warn!("Home Assistant asked for {w:?}: {error}");
        self.answer(seq, Some(error));
    }

    fn answer(&self, seq: i64, error: Option<&str>) {
        if let Some(l) = &self.link {
            l.say(pc_core::result(seq, error));
        }
    }

    pub(super) fn countdown_chosen(&mut self, c: Chosen) {
        if c != Chosen::Later {
            return self.end_countdown(c == Chosen::Now);
        }
        if let Some(plan) = self.countdown.as_mut().filter(|p| p.warning) {
            plan.put_off();
            log::info!("{:?}: put off", plan.action);
            // (it comes back that long before the new time)
            self.countdown_shown = plan.shows(sys::mono_ms());
            if !self.countdown_shown {
                self.hide_countdown();
            }
            self.tell_pc();
        }
    }

    /// Ends the countdown, and with `now` does what it was for.
    fn end_countdown(&mut self, now: bool) {
        let Some(Plan { action: a, force, .. }) = self.countdown.take() else {
            return;
        };
        self.countdown_shown = false;
        self.hide_countdown();
        self.tell_pc();
        log::info!("{a:?}: {}", if now { "now" } else { "cancelled" });
        if now {
            self.save();
            pc::act(a, force.unwrap_or(true) && self.settings.pc.force, tray::window(), None);
        }
    }

    /// What was asked for, or about to be, through a connection that is gone.
    fn forget_plans(&mut self) {
        self.home.forget_wishes();
        self.steps.clear();
        self.art.clear();
        // (what was missed meanwhile has to come from Home Assistant)
        self.days.clear();
        self.forecasts.clear();
        (self.slide, self.ask) = (None, None);
        self.forget_cameras();
        self.assistant_offline();
    }

    pub fn try_now(&mut self) {
        match &self.link {
            Some(l) => l.try_now(),
            None => self.connect(),
        }
        if !matches!(self.online, Online::Yes) {
            self.online = Online::Connecting;
        }
        self.refresh();
    }

    /// Forgets the pairing, and with it everything that came from Home Assistant.
    pub fn forget_home(&mut self) {
        self.link = None;
        self.runs += 1;
        let c = &mut self.settings.connection;
        c.key.clear();
        c.home.clear();
        c.certificates.clear();
        self.free_shortcuts();
        self.settings.pins.clear();
        self.set_shortcuts();
        self.settings.popup = Default::default();
        self.settings.watched.clear();
        self.settings.limits.clear();
        self.beyond.clear();
        self.settings.live.clear();
        self.live = Default::default();
        self.cameras = Default::default();
        self.settings.door = windowsill::core::settings::Door { on: self.settings.door.on, ..Default::default() };
        notes::close_where(|c| c.key.starts_with("live:"));
        self.unsent.clear();
        self.sent.clear();
        self.history.clear();
        self.save_history();
        self.never_mind(None);
        self.forget_timers();
        notes::close_where(|c| c.closes);
        self.design = Designer::default();
        self.seen.clear();
        self.page = 0;
        self.offer = (false, false);
        self.chat = Chat::default();
        self.home = Home::default();
        self.screen = Screen::Grid;
        self.save();
        self.refresh();
    }

    /// Test hook: as if the connection had broken off.
    /// Test hook.
    pub fn pretend_says(&mut self, id: &str, value: &str) {
        if let Some(mut d) = self.home.device(id) {
            match d.kind.as_str() {
                "sensor" => d.text = Some(value.into()),
                _ if d.on.is_some() => d.on = Some(value == "on"),
                _ => (d.state, d.text) = (Some(value.into()), Some(value.into())),
            }
            self.on_net(NetMsg::Message(FromHome::State { id: id.into(), device: d }));
        }
    }

    pub fn pretend_offline(&mut self) {
        self.on_net(NetMsg::Offline("Home Assistant cannot be reached".into()));
    }

    fn on_net(&mut self, m: NetMsg) {
        match m {
            NetMsg::Online { home, version } => {
                self.integration = semver::Version::parse(&version).ok();
                self.online = Online::Yes;
                self.told.clear();
                // (an older integration does not say whether it has one)
                self.offer = (false, false);
                self.tell_pc();
                for (id, action, reply, _) in std::mem::take(&mut self.unsent) {
                    self.answer_notice(id, action, reply);
                }
                if self.settings.connection.home != home {
                    self.settings.connection.home = home;
                    self.save();
                }
            }
            NetMsg::Offline(why) => {
                self.online = Online::No(why);
                self.forget_plans();
                self.buttons_offline();
                if !std::mem::take(&mut self.sent).is_empty() {
                    self.not_answered("The connection broke off before Home Assistant confirmed your answer.");
                }
            }
            NetMsg::Unpaired => {
                log::info!("Home Assistant does not know this PC any more");
                self.thrown_out = true;
                self.settings.connection.key.clear();
                self.link = None;
                self.home = Home::default();
                self.save();
            }
            NetMsg::Message(FromHome::Rooms { rooms, devices }) => {
                let mut devices = devices;
                let now = sys::mono_ms();
                devices.values_mut().for_each(|d| d.heard = now);
                self.home.set_rooms(rooms, devices);
                let all: Vec<(String, Device)> = self.home.known().filter(|(_, d)| d.kind == "sensor").map(|(id, d)| (id.clone(), d.clone())).collect();
                all.iter().for_each(|(id, d)| self.number_came(id, d));
                let mut changed = false;
                for p in &mut self.settings.pins {
                    let new = match self.home.device(&p.device) {
                        Some(d) => (d.name.clone(), Some(cards::device_icon(&d).to_string())),
                        None => match self.home.room(&p.room) {
                            Some(r) => (r.name.clone(), r.icon.clone()),
                            None => continue,
                        },
                    };
                    changed |= (&p.name, &p.icon) != (&new.0, &new.1);
                    (p.name, p.icon) = new;
                }
                self.seen = self.home.known().filter_map(|(id, d)| Some((id.clone(), watch::settled(d)?))).collect();
                for t in self.settings.popup.tiles_mut() {
                    if let Some(d) = self.home.device(&t.device) {
                        let icon = Some(cards::device_icon(&d).to_string());
                        changed |= t.name != d.name || t.icon != icon;
                        (t.name, t.icon) = (d.name, icon);
                    }
                }
                if changed {
                    self.save();
                }
            }
            NetMsg::Message(FromHome::State { id, mut device }) => {
                device.heard = sys::mono_ms();
                self.watch(&id, &device);
                self.door_rang(&id, &device);
                self.number_came(&id, &device);
                self.home.set_device(id, device);
            }
            NetMsg::Message(FromHome::Result { seq, ok, message }) if self.sent.remove(&seq) => {
                if !ok {
                    self.not_answered(if message.is_empty() { "Home Assistant did not take your answer." } else { &message });
                }
            }
            NetMsg::Message(FromHome::Result { seq, ok, message }) => {
                self.home.answered(seq, ok, sys::mono_ms());
                if self.button_answered(seq, ok, &message) || self.auto_answered(seq, ok, &message) {
                    return self.refresh();
                }
                if !ok {
                    let text = if message.is_empty() { "Home Assistant could not do that".into() } else { message };
                    log::info!("refused: {text}");
                    self.note = Some((text, sys::mono_ms() + NOTE_MS));
                }
            }
            NetMsg::Film { seq, kind: protocol::SOUND, data } => return self.voice.sound(seq, data),
            NetMsg::Film { seq, kind: protocol::SAID, data } => return self.voice.over(seq, data == [1]),
            NetMsg::Film { seq, kind, data } => return self.film_came(seq, kind, data),
            NetMsg::Message(FromHome::WatchOver { seq }) => self.watch_over(seq),
            NetMsg::Picture { id, picture, art } if picture == protocol::CAMERA => self.still_came(&id, art),
            NetMsg::Picture { id, picture, art } => {
                if let Some(a) = self.art.get_mut(&id).filter(|a| a.0 == picture) {
                    a.1 = art;
                }
            }
            NetMsg::Message(FromHome::Assist { on, voice, speaks }) => {
                self.speaks = speaks;
                self.offered(on, voice);
            }
            NetMsg::Message(FromHome::AssistEvent(n)) => self.assistant_news(n),
            NetMsg::Message(FromHome::Timers { run, timers, done }) => self.timers_came(&run, timers, &done),
            NetMsg::Message(FromHome::History { id, points }) => self.day_came(id, points),
            NetMsg::Message(FromHome::Forecast { id, hours, days }) => self.forecast_came(id, hours, days),
            NetMsg::Message(FromHome::PcCommand { seq, action, data }) => self.asked(seq, &action, &data),
            NetMsg::Message(_) => {}
        }
        self.refresh();
    }

    /// The state of the connection, in words.
    pub fn status(&self) -> (Light, String) {
        if !self.settings.paired() {
            return match self.thrown_out {
                true => (Light::Bad, "This PC was removed in Home Assistant".into()),
                false => (Light::Busy, "Not connected yet".into()),
            };
        }
        match &self.online {
            Online::Yes => (Light::Ok, format!("Connected to {}", if self.settings.connection.home.is_empty() { "Home Assistant" } else { &self.settings.connection.home })),
            Online::Connecting => (Light::Busy, "Connecting to Home Assistant".into()),
            Online::No(why) => (Light::Bad, why.clone()),
        }
    }

    pub(super) fn is_online(&self) -> bool {
        self.settings.paired() && matches!(self.online, Online::Yes)
    }

    /// Says so when a device the user watches has changed.
    fn watch(&mut self, id: &str, device: &Device) {
        // (what comes and goes with the connection is no change)
        let Some(to) = watch::settled(device) else {
            return;
        };
        let Some(from) = self.seen.insert(id.to_string(), to.clone()) else {
            return;
        };
        let Some(when) = self.settings.watched.get(id) else {
            return;
        };
        let Some(text) = watch::news(device, *when, &from, &to) else {
            return;
        };
        if self.did.get(id).is_some_and(|at| sys::mono_ms() < at + OWN_MS) {
            return;
        }
        log::info!("a watched device has changed");
        self.report(&self.name_with_room(id, device), &text, &format!("device:{id}"));
    }

    /// For a notification.
    pub(super) fn name_with_room(&self, id: &str, d: &Device) -> String {
        let room = self.room_of(id).filter(|r| !d.name.starts_with(r)).map_or(String::new(), |r| format!(" ({r})"));
        format!("{}{room}", self.name_of(id, d))
    }

    pub(super) fn say(&self, text: String) {
        if let Some(l) = &self.link {
            l.say(text);
        }
    }

    // ---------------------------------------------------------------- what is shown

    /// The device whose page is open, or whose own panel.
    pub(super) fn page_device(&self) -> Option<String> {
        match &self.screen {
            Screen::Page(id) | Screen::Pinned(id) => Some(id.clone()),
            _ => None,
        }
    }

    /// A device of Home Assistant, or something of this PC.
    pub(super) fn device(&self, id: &str) -> Option<Device> {
        if pc_core::is_own(id) {
            pc_core::own_device(id, self.facts.as_deref())
        } else if is_button(id) {
            self.button_device(id)
        } else {
            self.home.device(id)
        }
    }

    pub(super) fn room_of(&self, id: &str) -> Option<&str> {
        self.home.rooms.iter().find(|r| r.devices.iter().any(|d| d == id)).map(|r| r.name.as_str())
    }

    /// What the user calls it, or its own name.
    pub(super) fn name_of(&self, id: &str, d: &Device) -> String {
        self.settings.popup.tile(id).map(|t| t.own_name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| d.name.clone())
    }

    fn row(&self, r: &Room) -> RoomRow {
        let lit = !self.home.on_ids(r).is_empty();
        let icon = glyph::known(r.icon.as_deref(), tray::DEFAULT_ROOM).to_string();
        RoomRow { id: r.id.clone(), name: r.name.clone(), icon, sub: self.home.summary(r), lit, pinned: self.settings.is_pinned(&r.id) }
    }

    /// The room of a pinned icon, before Home Assistant has told about it.
    fn waiting_room(&self) -> Option<RoomRow> {
        let Screen::Room(id) = &self.screen else {
            return None;
        };
        if !self.home.rooms.is_empty() {
            return None;
        }
        let p = self.settings.pins.iter().find(|p| p.room == *id)?;
        let icon = glyph::known(p.icon.as_deref(), tray::DEFAULT_ROOM).to_string();
        Some(RoomRow { id: id.clone(), name: p.name.clone(), icon, sub: String::new(), lit: false, pinned: true })
    }

    /// The panel of a device that has an icon of its own.
    fn alone(&self, id: &str) -> Option<View> {
        let pin = self.settings.pins.iter().find(|p| p.device == id);
        let device = match self.device(id) {
            Some(d) => d,
            // (before Home Assistant has told about it)
            None if self.home.rooms.is_empty() => Device { name: pin?.name.clone(), icon: pin?.icon.clone(), available: true, ..Default::default() },
            None => return None,
        };
        Some(View::Page { id: id.into(), name: self.name_of(id, &device), alone: Some(self.icon_of(id, &device)), device, pinned: pin.is_some() })
    }

    pub(super) fn panel_state(&self) -> State {
        let (light, status) = self.status();
        let view = match &self.screen {
            _ if !self.settings.paired() => View::Welcome,
            Screen::Room(id) => match self.home.room(id) {
                Some(r) => View::Room { row: self.row(r), devices: r.devices.iter().filter_map(|id| Some((id.clone(), self.home.device(id)?))).collect() },
                None => match self.waiting_room() {
                    Some(row) => View::Room { row, devices: vec![] },
                    None => self.grid(),
                },
            },
            Screen::Page(id) => match self.device(id) {
                Some(device) => View::Page { id: id.clone(), name: self.name_of(id, &device), device, pinned: self.settings.is_device_pinned(id), alone: None },
                None => self.grid(),
            },
            Screen::Pinned(id) => self.alone(id).unwrap_or_else(|| self.grid()),
            Screen::Notices => View::Notices(self.notice_rows()),
            Screen::Assistant => View::Assistant(self.talk_view()),
            Screen::Grid => self.grid(),
        };
        let shown = |id: &String| self.art.get(id).filter(|a| self.home.device(id).is_some_and(|d| d.picture.as_ref() == Some(&a.0))).and_then(|a| a.1.clone());
        let mut art: Vec<(String, Arc<Art>)> = self.shown_devices().iter().filter_map(|id| Some((id.clone(), shown(id)?))).collect();
        let mut ages = vec![];
        for (id, a, age) in self.camera_views() {
            art.push((id.clone(), a));
            ages.push((id, age));
        }
        let ask = self.ask.as_ref().and_then(|(id, action)| {
            let d = self.device(id)?;
            let icon = self.icon_of(id, &d);
            if is_button(id) {
                let more = self.button_risk(id)?.1;
                return Some(Question { icon, text: format!("Run {}?", d.name), more, yes: "Run".into() });
            }
            let (text, yes) = risk::question(&d, &self.name_of(id, &d), action)?;
            Some(Question { icon, text, more: String::new(), yes: yes.into() })
        });
        State {
            grid: (self.settings.popup.columns, self.settings.popup.rows),
            // (what a menu on Windowsill's own icon would offer)
            update: self.update.available.clone().filter(|_| !matches!(view, View::Page { .. } | View::Room { .. } | View::Notices(_) | View::Assistant(_))),
            assistant: self.assistant().0,
            bar: self.bar(),
            pages: self.settings.popup.pages.len(),
            voice: self.assistant().1,
            mute: self.mute(),
            bell: (!self.history.all().is_empty()).then(|| self.history.unseen()),
            view,
            online: self.is_online(),
            light,
            status,
            note: self.note.as_ref().map(|n| n.0.clone()),
            ask,
            ran: self.ran.as_ref().map(|r| r.0.clone()),
            art,
            ages,
            lamp: self.page_device().and_then(|id| self.lamp(&id)),
            graph: self.graph(),
            forecast: self.forecast(),
            timers: self.timer_rows(),
            lines: self.live_lines(),
            mates: self.shown_devices().into_iter().filter_map(|id| Some((self.mates(&id)?, id))).map(|(m, id)| (id, m)).collect(),
            song: self.song(),
        }
    }

    /// The speakers that can play with this one, by name. None: there are none.
    fn mates(&self, id: &str) -> Option<Vec<Mate>> {
        let of = self.home.device(id).filter(|d| d.available && !d.mates.is_empty())?;
        let mate = |id: &String| {
            let d = self.home.device(id)?;
            Some(Mate { name: self.name_of(id, &d), on: of.group.contains(id), level: d.level.filter(|_| d.can.iter().any(|c| c == "level")), id: id.clone() })
        };
        let mut all: Vec<Mate> = of.mates.iter().filter_map(mate).collect();
        all.sort_by_key(|m| m.name.to_lowercase());
        Some(all)
    }

    /// Where the song on the open page is.
    pub(super) fn song(&self) -> Option<(u32, u32)> {
        match &self.screen {
            Screen::Page(id) | Screen::Pinned(id) => song_at(&self.home.device(id)?, sys::mono_ms()),
            _ => None,
        }
    }

    /// The volumes of all that play together with this one.
    fn volumes(&self, id: &str) -> Vec<(String, u8)> {
        let group = self.home.device(id).map(|d| d.group).unwrap_or_default();
        [id.to_string()].into_iter().chain(group).filter_map(|id| Some((self.home.device(&id)?.level?, id))).map(|(l, id)| (id, l)).collect()
    }

    fn notice_rows(&self) -> Vec<NoticeRow> {
        let today = chrono::Local::now().date_naive();
        let noon = sys::twelve_hours();
        let when = |at: i64| {
            let t = chrono::DateTime::from_timestamp(at, 0).unwrap_or_default().with_timezone(&chrono::Local);
            let clock = if noon { t.format("%-I:%M %p") } else { t.format("%H:%M") }.to_string();
            match (today - t.date_naive()).num_days() {
                0 => clock,
                1 => format!("Yesterday, {clock}"),
                _ => format!("{}, {clock}", t.format("%b %-d")),
            }
        };
        let row = |p: &notice::Past| NoticeRow {
            id: p.id.clone(),
            title: p.title.clone(),
            text: p.text.clone(),
            when: when(p.at),
            opens: p.url.is_some() || p.room.as_ref().is_some_and(|r| self.home.room(r).is_some()) || !p.launch.is_empty(),
        };
        self.history.all().iter().map(row).collect()
    }

    pub(super) fn own_icon(&self, id: &str) -> Option<&str> {
        self.settings.popup.tile(id).map(|t| t.own_icon.as_str()).filter(|i| !i.is_empty())
    }

    pub(super) fn icon_of(&self, id: &str, d: &Device) -> String {
        glyph::known(self.own_icon(id), cards::device_icon(d)).to_string()
    }

    /// The icon of a pinned device. None: it is no longer shared; the pin waits in case it comes back.
    fn device_spec(&self, p: &Pin, status: &str) -> Option<Spec> {
        let here = pc_core::is_own(&p.device);
        let Some(d) = self.device(&p.device) else {
            let known = !self.home.rooms.is_empty() || self.is_online();
            let icon = p.icon.clone().unwrap_or_default();
            return (!known).then(|| Spec { id: p.id, look: Look::Device { icon, badge: None, color: None, reachable: false }, tip: format!("{}\n{status}", p.name) });
        };
        let online = here || self.is_online();
        let (icon, color) = tiles::tray_look(&theme::palette(), &p.device, &d, self.own_icon(&p.device));
        let sub = if online { cards::sub(&d) } else { status.to_string() };
        let look = Look::Device { icon, badge: badge(&d), color, reachable: online && d.available };
        Some(Spec { id: p.id, look, tip: format!("{}\n{sub}", self.name_of(&p.device, &d)) })
    }

    pub(super) fn tile_view(&self, t: &Tile) -> TileView {
        let device = self.device(&t.device);
        let (name, short) = match t.own_name.as_str() {
            "" => (t.name.clone(), short_name(&t.name, self.room_of(&t.device).unwrap_or("")).to_string()),
            own => (own.to_string(), own.to_string()),
        };
        let icon = match &device {
            Some(d) => self.icon_of(&t.device, d),
            None => Some(t.own_icon.clone()).filter(|i| !i.is_empty()).or(t.icon.clone()).unwrap_or_default(),
        };
        TileView { id: t.device.clone(), size: t.size, at: (t.col, t.row), name, short, icon, picked: !t.own_icon.is_empty(), device }
    }

    /// What stands at the top of a page of the popup.
    pub(super) fn page_title(&self, page: usize) -> String {
        let name = self.settings.popup.pages.get(page).map_or("", |p| p.name.as_str());
        match (name, page, self.settings.connection.home.as_str()) {
            ("", 0, "") => "Home Assistant".into(),
            ("", 0, home) => home.into(),
            ("", n, _) => format!("Page {}", n + 1),
            (name, ..) => name.into(),
        }
    }

    fn grid(&self) -> View {
        let popup = &self.settings.popup;
        if popup.is_empty() {
            return View::Empty { home: self.page_title(0) };
        }
        let known = !self.home.rooms.is_empty() || self.is_online();
        let page = self.page.min(popup.pages.len() - 1);
        // (what is no longer shared waits in case it comes back; Settings still shows it)
        let tiles = popup.pages[page].tiles.iter().map(|t| self.tile_view(t)).filter(|t| t.device.is_some() || !known).collect();
        View::Grid { tiles, title: self.page_title(page), page, pages: popup.pages.len() }
    }

    /// The devices on the screen now.
    pub(super) fn shown_devices(&self) -> Vec<String> {
        match &self.screen {
            Screen::Room(id) => self.home.room(id).map(|r| r.devices.clone()).unwrap_or_default(),
            Screen::Page(id) | Screen::Pinned(id) => vec![id.clone()],
            Screen::Notices | Screen::Assistant => vec![],
            Screen::Grid => self.settings.popup.tiles().map(|t| t.device.clone()).collect(),
        }
    }

    /// Asks for the covers of what is shown, if they are not here yet.
    fn want_covers(&mut self) {
        let Some(l) = self.link.as_ref().filter(|_| matches!(self.online, Online::Yes)) else {
            return;
        };
        for id in &self.shown_devices() {
            let Some(mark) = self.home.device(id).and_then(|d| d.picture) else {
                continue;
            };
            if self.art.get(id).map_or(true, |a| a.0 != mark) {
                l.say(protocol::picture(id));
                self.art.insert(id.clone(), (mark, None));
            }
        }
    }

    /// Brings icons, panel and Settings up to date.
    pub fn refresh(&mut self) {
        // (this PC is looked at for Home Assistant, and for its volume on the popup)
        let volume = "pc:volume";
        let own = self.settings.is_device_pinned(volume) || self.settings.popup.tile(volume).is_some() && (panel::is_open() || self.settings_open());
        pc::shares(&self.settings.pc, self.needs_programs());
        pc::watch(self.is_online() || own || self.holds_back() || self.has_autos() || self.settings_open());
        self.set_ears();
        let (light, status) = self.status();
        let dot = match light {
            Light::Ok => Some(tray::DOT_OK),
            Light::Busy => Some(0xe0a030),
            Light::Bad => Some(0xe05040),
        };
        let mut icons = vec![Spec { id: tray::MAIN, look: Look::Main { icon: theme::icon().id, dot }, tip: format!("Windowsill\n{status}") }];
        if self.settings.paired() {
            let known = !self.home.rooms.is_empty() || self.is_online();
            for p in &self.settings.pins {
                if !p.device.is_empty() {
                    icons.extend(self.device_spec(p, &status));
                    continue;
                }
                let room = self.home.room(&p.room);
                // (no longer shared; its pin waits in case the room comes back)
                if room.is_none() && known {
                    continue;
                }
                let row = room.map(|r| self.row(r));
                let sub = if self.is_online() { row.as_ref().map(|r| r.sub.clone()).unwrap_or_default() } else { status.clone() };
                let icon = glyph::known(p.icon.as_deref(), tray::DEFAULT_ROOM).to_string();
                icons.push(Spec { id: p.id, look: Look::Room { icon, lit: row.is_some_and(|r| r.lit), reachable: self.is_online() }, tip: format!("{}\n{sub}", p.name) });
            }
        }
        tray::show(icons);
        self.look_at_cameras();
        self.camera_cards();
        if panel::is_open() {
            self.want_covers();
            self.want_stills();
            self.want_day();
            self.want_forecast();
            panel::update(self.panel_state());
        }
        if self.settings_open() {
            self.refresh_settings();
        }
    }

    /// After the theme or the colours changed.
    pub fn restyle(&mut self) {
        self.restyle_windows();
        self.refresh();
    }

    fn screen_of_icon(&self, icon: u32) -> Screen {
        match self.settings.pin(icon) {
            Some(p) if !p.device.is_empty() => Screen::Pinned(p.device.clone()),
            Some(p) => Screen::Room(p.room.clone()),
            None => Screen::Grid,
        }
    }

    /// Brings back the popup that was left open somewhere.
    fn reopen(&mut self) {
        if let Some(at) = self.settings.popup_at {
            self.screen = Screen::Grid;
            panel::show(self.panel_state(), tray::MAIN, Some(at), false);
        }
    }

    /// Closes the popup for good, wherever it is.
    pub(super) fn close_panel(&mut self) {
        panel::hide();
        if self.settings.popup_at.take().is_some() {
            self.save();
        }
    }

    pub(super) fn open_panel(&mut self, icon: u32) {
        self.close_panel();
        self.page = self.page.min(self.settings.popup.pages.len() - 1);
        self.screen = self.screen_of_icon(icon);
        (self.note, self.ask) = (None, None);
        self.want_covers();
        self.want_day();
        self.want_forecast();
        panel::show(self.panel_state(), icon, None, false);
        self.refresh();
    }

    pub fn pin(&mut self, room: &str, on: bool) {
        if let Some(r) = self.home.room(room).cloned() {
            self.free_shortcuts();
            self.settings.set_pinned(&r.id, &r.name, r.icon.as_deref(), on);
            self.pins_changed();
        }
    }

    pub fn pin_device(&mut self, id: &str, on: bool) {
        if let Some(d) = self.device(id) {
            self.free_shortcuts();
            self.settings.set_device_pinned(id, &d.name, cards::device_icon(&d), on);
            self.pins_changed();
        }
    }

    /// Takes an icon away, also one whose room or device is no longer shared.
    pub(super) fn unpin(&mut self, icon: u32) {
        self.free_shortcuts();
        self.settings.pins.retain(|p| p.id != icon);
        self.pins_changed();
    }

    fn pins_changed(&mut self) {
        self.set_shortcuts();
        self.save();
        self.refresh();
    }

    /// Whether a click on the icon of a pinned device can do something at once.
    pub(super) fn click_does(&self, device: &str) -> Option<Act> {
        tiles::tap(device, &self.device(device).filter(|d| d.available)?)
    }

    /// A click on an icon beside the clock, or its shortcut.
    fn clicked(&mut self, icon: u32, right: bool) {
        let at_once = self.settings.pin(icon).filter(|p| p.click_acts && !right).map(|p| p.device.clone());
        if let Some(device) = at_once.filter(|d| self.is_online() || pc_core::is_own(d)) {
            if let Some(Act::Do { device, action }) = self.click_does(&device) {
                if self.asks(&device, &action) {
                    self.open_panel(icon);
                    self.ask = Some((device, action));
                } else {
                    self.act(&device, action);
                }
                return self.refresh();
            }
        }
        // a second click on the icon closes its panel
        if panel::open_for() == Some(icon) {
            self.close_panel();
        } else {
            self.open_panel(icon);
        }
    }

    /// Whether the user wants to be asked before this.
    fn asks(&self, device: &str, action: &Action) -> bool {
        if self.settings.popup.tile(device).is_some_and(|t| t.at_once) {
            return false;
        }
        if is_button(device) {
            return *action == Action::Press("run") && self.button_risk(device).is_some();
        }
        self.device(device).is_some_and(|d| risk::question(&d, "", action).is_some())
    }

    // ---------------------------------------------------------------- commands

    pub(super) fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// Something for this PC itself.
    fn act_here(&mut self, a: PcAction) {
        if let Some(f) = &mut self.facts {
            match a {
                PcAction::Volume(v) => f.volume = Some(v),
                PcAction::Muted(on) => f.muted = Some(on),
                _ => {}
            }
        }
        let wait = if a == PcAction::Monitors(false) { DARK_MS } else { 0 };
        if !matches!(a, PcAction::Volume(_) | PcAction::Muted(_)) {
            panel::dismiss();
        }
        slint::Timer::single_shot(std::time::Duration::from_millis(wait), move || pc::act(a, false, tray::window(), None));
    }

    /// The shortcut of an icon, as text.
    pub(super) fn shortcut_mut(&mut self, icon: u32) -> Option<&mut String> {
        if icon == tray::MAIN {
            Some(&mut self.settings.shortcut)
        } else if icon == assistant::SHORTCUT {
            Some(&mut self.settings.assistant.shortcut)
        } else {
            self.settings.pin_mut(icon).map(|p| &mut p.shortcut)
        }
    }

    fn shortcuts(&self) -> Vec<(u32, &str)> {
        let assistant = (assistant::SHORTCUT, if self.assistant().0 { self.settings.assistant.shortcut.as_str() } else { "" });
        [(tray::MAIN, self.settings.shortcut.as_str()), assistant].into_iter().chain(self.settings.pins.iter().map(|p| (p.id, p.shortcut.as_str()))).collect()
    }

    /// Gives the shortcuts back to Windows: while a new one is being pressed, and before a pin goes away.
    pub(super) fn free_shortcuts(&self) {
        for (icon, _) in self.shortcuts() {
            tray::set_hotkey(icon, None);
        }
    }

    /// Registers the shortcuts with Windows. Returns the icons whose shortcut something else has.
    pub(super) fn set_shortcuts(&self) -> Vec<u32> {
        self.shortcuts().into_iter().filter(|(icon, text)| !tray::set_hotkey(*icon, Shortcut::parse(text))).map(|s| s.0).collect()
    }

    pub(super) fn act(&mut self, device: &str, action: Action) {
        if pc_core::is_own(device) {
            if let Some(a) = pc_core::own_action(device, &action) {
                self.act_here(a);
            }
        } else if is_button(device) {
            self.press_button(device, action == Action::Press("stop"));
        } else {
            self.ask_home(device, action);
        }
    }

    /// Returns the number of the request. None: there is no connection.
    pub(super) fn ask_home(&mut self, device: &str, action: Action) -> Option<u64> {
        let seq = self.next_seq();
        let l = self.link.as_ref().filter(|_| matches!(self.online, Online::Yes))?;
        l.say(protocol::command(seq, device, &action));
        self.home.wish(device, &action, seq, sys::mono_ms());
        self.did.insert(device.to_string(), sys::mono_ms());
        Some(seq)
    }

    fn all_off(&mut self, room: &str) {
        let seq = self.next_seq();
        let Some(l) = self.link.as_ref().filter(|_| matches!(self.online, Online::Yes)) else {
            return;
        };
        let Some(on) = self.home.room(room).map(|r| self.home.on_ids(r)) else {
            return;
        };
        l.say(protocol::all_off(seq, room));
        let now = sys::mono_ms();
        on.iter().for_each(|id| self.home.wish(id, &Action::Off, seq, now));
        self.did.extend(on.into_iter().map(|id| (id, now)));
    }

    /// What a slider at `level` means for a device, and whether it may follow the slider all the way.
    fn level(&self, device: &str, level: u8) -> Option<(Action, bool)> {
        let d = self.device(device)?;
        Some(match d.kind.as_str() {
            "light" => (Action::Brightness(level), true),
            "media_player" | "volume" => (Action::Level(level), true),
            "number" | "input_number" => (Action::Target(from_level(&d, level)?), false),
            // (a motor should not start and stop on the way)
            _ => (Action::Level(level), false),
        })
    }

    /// While a slider moves, only some of its steps are sent, and always the last one.
    fn slide(&mut self, device: String, level: u8, done: bool) {
        let now = sys::mono_ms();
        if let Some(id) = device.strip_prefix(TOGETHER) {
            if self.together.as_ref().is_none_or(|t| t.0 != id) {
                self.together = Some((id.to_string(), self.volumes(id)));
            }
            let all = self.together.as_ref().map(|t| group_volumes(&t.1, level)).unwrap_or_default();
            if done || now >= self.slid_at + SLIDE_MS {
                self.slid_at = now;
                all.into_iter().for_each(|(id, l)| self.act(&id, Action::Level(l)));
            } else {
                let seq = self.next_seq();
                all.into_iter().for_each(|(id, l)| self.home.wish(&id, &Action::Level(l), seq, now));
            }
            if done {
                self.together = None;
            }
            return;
        }
        let Some((action, follow)) = self.level(&device, level) else {
            return;
        };
        if done || (follow && now >= self.slid_at + SLIDE_MS) {
            self.slide = None;
            self.slid_at = now;
            self.act(&device, action);
            return;
        }
        // (the number of a request that is not sent: only shown for now)
        let seq = self.next_seq();
        match (&action, &mut self.facts) {
            (Action::Level(l), Some(f)) if pc_core::is_own(&device) => f.volume = Some(*l),
            _ => self.home.wish(&device, &action, seq, now),
        }
        if follow {
            if self.slide.is_none() {
                let wait = self.slid_at + SLIDE_MS - now;
                slint::Timer::single_shot(std::time::Duration::from_millis(wait), || push(Cmd::Tick));
            }
            self.slide = Some((device, level));
        }
    }

    /// Plus or minus. Several presses in a row become one request.
    fn step(&mut self, device: String, up: bool) {
        let Some(d) = self.home.device(&device).filter(|_| self.is_online()) else {
            return;
        };
        let Some(t) = d.target else {
            return;
        };
        let action = Action::Target(stepped(&d, t, up));
        let (seq, now) = (self.next_seq(), sys::mono_ms());
        self.home.wish(&device, &action, seq, now);
        self.steps.insert(device, (action, now + STEP_MS));
    }

    /// The list of a device's modes, under its button.
    fn choose(&mut self, device: String) {
        let Some(d) = self.home.device(&device) else {
            return;
        };
        let items = d.modes.iter().enumerate().map(|(i, m)| MenuItem { id: i as u32 + 1, text: m.name.clone(), checked: d.mode.as_ref() == Some(&m.id) }).collect();
        let modes: Vec<String> = d.modes.into_iter().map(|m| m.id).collect();
        let at = panel::below(&Act::Choose { device: device.clone() });
        tray::show_menu(items, at, move |id| Cmd::Mode { device, mode: modes.get(id as usize - 1).cloned().unwrap_or_default() });
    }

    fn on_panel(&mut self, a: Act) {
        self.note = None;
        if !matches!(a, Act::Assistant | Act::Ask(_) | Act::Listen | Act::StartOver | Act::Mute | Act::Moved(..)) && self.screen == Screen::Assistant {
            self.leave_assistant();
        }
        // (a question is answered by its own two buttons; anything else takes it back)
        let asked = self.ask.take();
        match a {
            Act::Open { device } => self.screen = Screen::Page(device),
            Act::Back => self.screen = Screen::Grid,
            Act::Notices => {
                self.see_notices();
                self.screen = Screen::Notices;
            }
            Act::Notice(id) => {
                if !panel::floats() {
                    panel::dismiss();
                }
                return self.open_notice(&id);
            }
            Act::ClearNotices => {
                self.history.clear();
                self.save_history();
                self.never_mind(None);
                notes::close_where(|c| !c.past.is_empty());
                self.screen = Screen::Grid;
            }
            Act::Camera(id) => return self.toggle_camera(&id),
            Act::Assistant => return self.open_assistant(false),
            Act::Ask(text) => self.ask_assistant(text),
            Act::Listen => self.mic_button(),
            Act::StartOver => {
                self.stop_talking();
                self.chat.clear();
            }
            Act::Mute => self.set_assistant(assistant::Set::Muted(!self.settings.assistant.muted)),
            Act::Flip(page) => self.page = page.min(self.settings.popup.pages.len() - 1),
            Act::Edit { button } => {
                panel::dismiss();
                self.open_settings(Some(PAGE_POPUP));
                self.edit_button(&button);
            }
            Act::Design => {
                panel::dismiss();
                self.open_settings(Some(PAGE_POPUP));
            }
            Act::Moved(x, y) => {
                // (a panel of another icon stays too, but only the popup itself comes back after a restart)
                if !matches!(self.screen, Screen::Room(_) | Screen::Pinned(_)) {
                    self.settings.popup_at = Some((x, y));
                    self.save();
                }
            }
            Act::Timer(id, what) => self.timer_pressed(&id, what),
            Act::PinRoom(id) => self.pin(&id, !self.settings.is_pinned(&id)),
            Act::PinDevice(id) => self.pin_device(&id, !self.settings.is_device_pinned(&id)),
            Act::AllOff(id) => self.all_off(&id),
            Act::Yes => {
                if let Some((device, action)) = asked {
                    self.act(&device, action);
                }
            }
            Act::Do { device, action } => {
                if self.asks(&device, &action) {
                    self.ask = Some((device, action));
                    return self.refresh();
                }
                if action == Action::Press("run") && !is_button(&device) {
                    self.ran = Some((device.clone(), sys::mono_ms() + RAN_MS));
                }
                self.act(&device, action);
            }
            Act::Step { device, up } => self.step(device, up),
            Act::Choose { device } => self.choose(device),
            Act::NotNow => {}
            Act::Update => {
                panel::dismiss();
                self.open_settings(Some(PAGE_UPDATES));
            }
            Act::Slide { device, level, done } => self.slide(device, level, done),
            Act::TryAgain => self.try_now(),
            Act::Close => self.close_panel(),
            // (not on the panel)
            Act::Note(_) => {}
            Act::Settings => {
                panel::dismiss();
                self.open_settings(self.settings.paired().then_some(PAGE_POPUP));
            }
            Act::Connect => {
                panel::dismiss();
                self.open_settings(Some(PAGE_CONNECTION));
            }
            Act::Quit => return self.quit(),
        }
        self.refresh();
    }

    pub fn handle(&mut self, c: Cmd) {
        match c {
            Cmd::TrayClick { icon, right } => self.clicked(icon, right),
            Cmd::Mode { device, mode } => {
                self.act(&device, Action::Mode(mode));
                self.refresh();
            }
            Cmd::Connect => {
                sys::forget_windows_notifications();
                notes::set(&self.settings.notes);
                self.connect();
                self.reopen();
                self.refresh();
            }
            Cmd::Note(id, what) => self.on_note(id, what),
            Cmd::Notice(n, art) => self.notice_ready(*n, art),
            Cmd::Frame(art) => self.frame(art),
            Cmd::NoVideo(seq) => self.no_video(seq),
            Cmd::Camera(h, camwin::Btn::Mute) => self.camera_sound(windows::Win32::Foundation::HWND(h as *mut _)),
            Cmd::CameraVolume(h, up) => self.camera_volume(windows::Win32::Foundation::HWND(h as *mut _), up),
            Cmd::Camera(h, b) => camwin::press(windows::Win32::Foundation::HWND(h as *mut _), b),
            Cmd::Snapped(h, r) => camwin::snapped(h, r),
            Cmd::Tell(title, text) => self.report(&title, &text, ""),
            Cmd::MenuClosed => panel::after_menu(),
            Cmd::Shortcut(assistant::SHORTCUT) => self.open_assistant(true),
            Cmd::Mic(why) => {
                self.mic_trouble(why);
                self.refresh();
            }
            Cmd::Level(l) => panel::level(l),
            Cmd::Woken => self.woken(),
            Cmd::Spoken => {
                self.spoken();
                self.refresh();
            }
            Cmd::Shortcut(icon) => self.clicked(icon, false),
            Cmd::ShowSettings => self.open_settings(None),
            Cmd::ThemeChanged => {
                theme::refresh();
                self.restyle();
            }
            Cmd::Resumed => {
                // (the time went on while the PC slept: nobody saw it)
                self.end_countdown(false);
                self.try_now();
            }
            Cmd::PcFacts(f) => {
                let screens = self.facts.as_ref().map(|f| f.screens.clone());
                let sound = |f: &Facts| (f.volume, f.muted);
                let new = self.facts.as_deref().map(sound) != Some(sound(&f));
                // (not while the slider is moved here: it would jump back)
                if sys::mono_ms() < self.slid_at + 2000 {
                    let (volume, muted) = self.facts.as_deref().map(sound).unwrap_or_default();
                    self.facts = Some(Box::new(Facts { volume, muted, ..*f }));
                } else {
                    self.facts = Some(f);
                }
                // (the same)
                if sys::mono_ms() < self.pictured_at + 1000 {
                    if let (Some(f), Some(s)) = (&mut self.facts, screens) {
                        f.screens = s;
                    }
                    pc::look_now();
                }
                self.tell_pc();
                self.fill_picture();
                self.set_ears();
                if new && (self.settings.popup.tile("pc:volume").is_some() || self.settings.is_device_pinned("pc:volume")) {
                    self.refresh();
                }
            }
            Cmd::PcAsked { seq, action, data } => {
                self.asked(seq, &action, &data);
                self.refresh();
            }
            Cmd::PcDone { seq: Some(seq), error } if seq < 0 => self.auto_done(seq, error),
            Cmd::PcDone { seq: Some(seq), error } => self.answer(seq, error.as_deref()),
            Cmd::PcDone { seq: None, error } => {
                if let Some(e) = error {
                    self.report("Windowsill", &e, "");
                }
            }
            Cmd::Service(m) => self.on_service(m),
            Cmd::Countdown(c) => self.countdown_chosen(c),
            Cmd::Pretend(what) => self.pretend(&what),
            Cmd::Panel(a) => self.on_panel(a),
            Cmd::Net { run, msg } if run == self.runs => self.on_net(msg),
            // (from a connection that was given up)
            Cmd::Net { .. } => {}
            Cmd::Paired { address, result } => self.on_paired(address, result),
            Cmd::SetupFile { save, file } => self.setup_file(save, &file),
            Cmd::Update(m) => self.on_update(m),
            Cmd::Ui(a) => self.on_ui(a),
            Cmd::Tick => self.tick(),
            Cmd::Quit => self.quit(),
        }
    }

    // ---------------------------------------------------------------- updates

    pub fn start_update_check(&mut self, download: bool) {
        if self.update.checking {
            return;
        }
        self.update.checking = true;
        updater::check(&self.rt, self.settings.updates.pre_releases, self.settings.updates.bad.clone(), download);
        self.refresh_update_ui();
    }

    fn on_update(&mut self, m: UpdateMsg) {
        self.update.checking = false;
        match m {
            UpdateMsg::UpToDate => {
                self.update.status = format!("Up to date (checked {}).", chrono::Local::now().format("%H:%M"));
                (self.update.available, self.update.ready) = (None, None);
                self.update.install_when_ready = false;
            }
            UpdateMsg::Available { version, notes } => {
                self.update.status = format!("Version {version} is available. You have {}.", windowsill::VERSION);
                self.update.notes = notes;
                if self.update.ready.as_ref() != Some(&version) {
                    self.update.ready = None; // an older one was downloaded earlier
                }
                if !self.update.asked && self.update.available.as_ref() != Some(&version) {
                    self.report("Windowsill update", &format!("Version {version} is available. Open Settings > Updates to install it."), "updates");
                }
                self.update.available = Some(version);
                if self.update.install_when_ready {
                    // "Update now" was clicked while this check ran
                    self.start_update_check(true);
                }
            }
            UpdateMsg::Ready { version, notes } => {
                self.update.notes = notes;
                self.update.status = format!("Version {version} is downloaded and checked. You have {}.", windowsill::VERSION);
                self.update.available = Some(version.clone());
                self.update.ready = Some(version);
            }
            UpdateMsg::Failed(e) => {
                log::warn!("update check: {e}");
                self.update.status = format!("Update check failed: {e}");
                self.update.install_when_ready = false;
            }
        }
        self.refresh_update_ui();
    }

    pub fn update_now(&mut self) {
        if let Some(v) = self.update.ready.clone() {
            self.install_update(&v);
        } else {
            self.update.install_when_ready = true;
            self.start_update_check(true);
            self.refresh_update_ui();
        }
    }

    fn install_update(&mut self, version: &str) {
        log::info!("installing update {version}");
        self.save();
        // hand the tray over to the new process
        panel::hide();
        tray::remove();
        self.update.status = match updater::install(version, &[]) {
            Ok(true) => {
                log::info!("new version started; exiting");
                sys::end_soon();
                self.shutdown();
                sys::end_process();
            }
            Ok(false) => {
                self.settings.updates.bad.push(version.to_string());
                self.save();
                (self.update.available, self.update.ready) = (None, None);
                format!("Version {version} did not start, so Windowsill kept {}.", windowsill::VERSION)
            }
            Err(e) => format!("Update failed: {e:#}"),
        };
        tray::create();
        self.set_shortcuts();
        // (the new version may have taken over the connection)
        self.connect();
        self.reopen();
        self.refresh();
        let why = self.update.status.clone();
        self.report("Windowsill was not updated", &why, "updates");
        self.refresh_update_ui();
    }

    // ---------------------------------------------------------------- tick

    fn tick(&mut self) {
        let now = sys::mono_ms();
        self.keep_accent();
        if let Some(plan) = self.countdown {
            match plan.at.saturating_sub(now) {
                0 => self.end_countdown(true),
                left if plan.shows(now) => {
                    if !std::mem::replace(&mut self.countdown_shown, true) {
                        self.show_countdown(&plan);
                    }
                    self.fill_countdown(&plan, left);
                }
                _ => {}
            }
        }
        self.auto_tick(now);
        self.service_tick(now);
        if now >= self.slid_at + SLIDE_MS {
            if let Some((device, level)) = self.slide.take() {
                self.slide(device, level, true);
            }
        }
        if self.unsent.iter().any(|u| now >= u.3) {
            self.unsent.retain(|u| now < u.3);
            self.not_answered("There is no connection, so your answer did not arrive.");
        }
        let due: Vec<String> = self.steps.iter().filter(|(_, (_, at))| now >= *at).map(|(d, _)| d.clone()).collect();
        for device in due {
            if let Some((action, _)) = self.steps.remove(&device) {
                self.act(&device, action);
            }
        }
        self.buttons_tick(now);
        self.assistant_tick(now);
        self.timing_tick(now);
        let ran = self.ran.as_ref().is_some_and(|r| now >= r.1);
        if ran {
            self.ran = None;
        }
        let late = self.home.tidy(now) || ran;
        let read = self.note.as_ref().is_some_and(|n| now >= n.1);
        if read {
            self.note = None;
        }
        if late || read {
            self.refresh();
        }
        // after an update: tell the old process we are up
        if let Some(pid) = self.args.after_update {
            if !self.signalled && now >= self.started + 3000 {
                self.signalled = true;
                updater::signal_started(pid);
                self.report("Windowsill updated", &format!("Now running version {}.", windowsill::VERSION), "updates");
            }
        }
        let u = &self.settings.updates;
        if u.mode != 2 && !sys::is_demo() && now >= self.update.next_check {
            self.update.next_check = now + 6 * 3600 * 1000;
            self.start_update_check(self.settings.updates.mode == 0);
        }
        if self.update.asked && !self.settings_open() {
            self.update.asked = false;
        }
        if let Some(v) = self.update.ready.clone() {
            let idle = !self.settings_open() && (!panel::is_open() || panel::floats()) && !tray::menu_open();
            let by_itself = self.settings.updates.mode == 0 && !self.update.asked && idle && now >= self.started + 30_000;
            // (a few seconds after the start: an update that just ran must finish first)
            if by_itself || (self.update.install_when_ready && now >= self.started + 5_000) {
                self.update.install_when_ready = false;
                self.install_update(&v);
            }
        }
    }

    pub fn shutdown(&mut self) {
        use slint::ComponentHandle;
        let _ = self.settings_win.as_ref().map(|w| w.hide());
        self.link = None;
        panel::hide();
        notes::close_all();
        sys::closing("tray icons");
        tray::remove();
    }

    pub fn quit(&mut self) {
        log::info!("quitting");
        self.save();
        crate::app::picture::leave();
        sys::end_soon();
        self.shutdown();
        sys::closing("event loop");
        let _ = slint::quit_event_loop();
    }
}
