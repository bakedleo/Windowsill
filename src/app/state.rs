//! The app itself: what is shared, what is pinned, and what every command does.

use crate::app::net::{self, Link, NetMsg, Target};
use crate::app::panel::{self, Act, Light, RoomRow, State, View};
use crate::app::tray::{self, item, Look, MenuItem, Spec};
use crate::app::ui::{PAGE_CONNECTION, PAGE_UPDATES};
use crate::app::ui_queue::{push, Cmd};
use crate::app::updater::{self, UpdateMsg};
use crate::app::{sys, theme};
use crate::SettingsWindow;
use std::cell::Cell;
use std::sync::Arc;
use windowsill::core::glyph;
use windowsill::core::home::Home;
use windowsill::core::protocol::{self, Action, FromHome, Room};
use windowsill::core::settings::Settings;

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

enum Online {
    Yes,
    Connecting,
    No(String),
}

const M_OPEN: u32 = 1;
const M_SETTINGS: u32 = 2;
const M_UPDATE: u32 = 3;
const M_ALL_OFF: u32 = 4;
const M_UNPIN: u32 = 5;
const M_QUIT: u32 = 9;

/// Between two messages while a slider moves.
const SLIDE_MS: u64 = 150;
const NOTE_MS: u64 = 6000;

pub struct App {
    pub rt: Arc<tokio::runtime::Runtime>,
    pub settings: Settings,
    pub settings_win: Option<SettingsWindow>,
    pub styled: Cell<bool>,
    pub home: Home,
    pub pairing: bool,
    pub update: Update,
    args: Args,
    started: u64,
    signalled: bool,
    link: Option<Link>,
    runs: u64,
    online: Online,
    /// Home Assistant removed this PC.
    thrown_out: bool,
    seq: u64,
    /// The room the panel shows, and whether "back" leads to the list.
    open_room: Option<(String, bool)>,
    note: Option<(String, u64)>,
    slid_at: u64,
    slide: Option<(String, u8)>,
}

impl App {
    pub fn new(rt: Arc<tokio::runtime::Runtime>, args: Args) -> App {
        let settings = Settings::load(&sys::config_dir().join("settings.json"));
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
            open_room: None,
            note: None,
            slid_at: 0,
            slide: None,
        };
        a.connect();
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
        self.home.forget_wishes();
        self.online = Online::Connecting;
        if !self.settings.paired() {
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
        self.settings.pins.clear();
        self.home = Home::default();
        self.open_room = None;
        self.save();
        self.refresh();
    }

    fn on_net(&mut self, m: NetMsg) {
        match m {
            NetMsg::Online { home } => {
                self.online = Online::Yes;
                if self.settings.connection.home != home {
                    self.settings.connection.home = home;
                    self.save();
                }
            }
            NetMsg::Offline(why) => {
                self.online = Online::No(why);
                self.home.forget_wishes();
                self.slide = None;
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
                self.home.set_rooms(rooms, devices);
                let mut changed = false;
                for p in &mut self.settings.pins {
                    if let Some(r) = self.home.room(&p.room) {
                        changed |= p.name != r.name || p.icon != r.icon;
                        (p.name, p.icon) = (r.name.clone(), r.icon.clone());
                    }
                }
                if changed {
                    self.save();
                }
            }
            NetMsg::Message(FromHome::State { id, device }) => self.home.set_device(id, device),
            NetMsg::Message(FromHome::Result { seq, ok, message }) => {
                self.home.answered(seq, ok, sys::mono_ms());
                if !ok {
                    let text = if message.is_empty() { "Home Assistant could not do that".into() } else { message };
                    log::info!("refused: {text}");
                    self.note = Some((text, sys::mono_ms() + NOTE_MS));
                }
            }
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

    fn is_online(&self) -> bool {
        self.settings.paired() && matches!(self.online, Online::Yes)
    }

    // ---------------------------------------------------------------- what is shown

    fn row(&self, r: &Room) -> RoomRow {
        let lit = !self.home.on_ids(r).is_empty();
        let icon = glyph::known(r.icon.as_deref(), tray::DEFAULT_ROOM).to_string();
        RoomRow { id: r.id.clone(), name: r.name.clone(), icon, sub: self.home.summary(r), lit, pinned: self.settings.is_pinned(&r.id) }
    }

    pub fn room_rows(&self) -> Vec<RoomRow> {
        self.home.rooms.iter().map(|r| self.row(r)).collect()
    }

    /// The room of a pinned icon, before Home Assistant has told about it.
    fn waiting_room(&self) -> Option<RoomRow> {
        let (id, _) = self.open_room.as_ref().filter(|_| self.home.rooms.is_empty())?;
        let p = self.settings.pins.iter().find(|p| p.room == *id)?;
        let icon = glyph::known(p.icon.as_deref(), tray::DEFAULT_ROOM).to_string();
        Some(RoomRow { id: id.clone(), name: p.name.clone(), icon, sub: String::new(), lit: false, pinned: true })
    }

    fn panel_state(&self) -> State {
        let (light, status) = self.status();
        let room = self.open_room.as_ref().and_then(|(id, back)| Some((self.home.room(id)?, *back)));
        let view = match room {
            _ if !self.settings.paired() => View::Welcome,
            Some((r, back)) => View::Room { row: self.row(r), devices: r.devices.iter().filter_map(|id| Some((id.clone(), self.home.device(id)?))).collect(), back },
            None => match self.waiting_room() {
                Some(row) => View::Room { row, devices: vec![], back: false },
                None => View::Rooms(self.room_rows()),
            },
        };
        State { view, online: self.is_online(), light, status, note: self.note.as_ref().map(|n| n.0.clone()) }
    }

    /// Brings icons, panel and Settings up to date.
    pub fn refresh(&mut self) {
        let (light, status) = self.status();
        let dot = match light {
            Light::Ok => None,
            Light::Busy => Some(0xe0a030),
            Light::Bad => Some(0xe05040),
        };
        let mut icons = vec![Spec { id: tray::MAIN, look: Look::Main { dot }, tip: format!("Windowsill\n{status}") }];
        if self.settings.paired() {
            let known = !self.home.rooms.is_empty() || self.is_online();
            for p in &self.settings.pins {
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
        if panel::is_open() {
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

    fn room_of_icon(&self, icon: u32) -> Option<String> {
        self.settings.pins.iter().find(|p| p.id == icon).map(|p| p.room.clone())
    }

    fn open_panel(&mut self, icon: u32) {
        self.open_room = self.room_of_icon(icon).map(|r| (r, false));
        self.note = None;
        panel::show(self.panel_state(), icon);
    }

    pub fn pin(&mut self, room: &str, on: bool) {
        if let Some(r) = self.home.room(room).cloned() {
            self.settings.set_pinned(&r.id, &r.name, r.icon.as_deref(), on);
            self.save();
            self.refresh();
        }
    }

    // ---------------------------------------------------------------- commands

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn act(&mut self, device: &str, action: Action) {
        let seq = self.next_seq();
        let Some(l) = self.link.as_ref().filter(|_| matches!(self.online, Online::Yes)) else { return };
        l.say(protocol::command(seq, device, action));
        self.home.wish(device, action, seq, sys::mono_ms());
    }

    fn all_off(&mut self, room: &str) {
        let seq = self.next_seq();
        let Some(l) = self.link.as_ref().filter(|_| matches!(self.online, Online::Yes)) else { return };
        let Some(on) = self.home.room(room).map(|r| self.home.on_ids(r)) else { return };
        l.say(protocol::all_off(seq, room));
        let now = sys::mono_ms();
        on.iter().for_each(|id| self.home.wish(id, Action::Off, seq, now));
    }

    /// While a slider moves, only some of its steps are sent, and always the last one.
    fn slide(&mut self, device: String, level: u8, done: bool) {
        let now = sys::mono_ms();
        if done || now >= self.slid_at + SLIDE_MS {
            self.slide = None;
            self.slid_at = now;
            self.act(&device, Action::Brightness(level));
        } else {
            if self.slide.is_none() {
                let wait = self.slid_at + SLIDE_MS - now;
                slint::Timer::single_shot(std::time::Duration::from_millis(wait), || push(Cmd::Tick));
            }
            // (the number of a request that is not sent: only shown for now)
            let seq = self.next_seq();
            self.home.wish(&device, Action::Brightness(level), seq, now);
            self.slide = Some((device, level));
        }
    }

    fn on_panel(&mut self, a: Act) {
        self.note = None;
        match a {
            Act::OpenRoom(id) => self.open_room = Some((id, true)),
            Act::Back => self.open_room = None,
            Act::PinRoom(id) => self.pin(&id, !self.settings.is_pinned(&id)),
            Act::AllOff(id) => self.all_off(&id),
            Act::Do { device, action } => self.act(&device, action),
            Act::Slide { device, level, done } => self.slide(device, level, done),
            Act::TryAgain => self.try_now(),
            Act::Close => panel::hide(),
            Act::Settings => {
                panel::hide();
                self.open_settings(None);
            }
            Act::Connect => {
                panel::hide();
                self.open_settings(Some(PAGE_CONNECTION));
            }
            Act::Quit => return self.quit(),
        }
        self.refresh();
    }

    fn show_menu(&mut self, icon: u32) {
        panel::hide();
        let mut items = vec![];
        let room = self.room_of_icon(icon);
        if let Some(r) = room.as_deref().and_then(|r| self.home.room(r)) {
            let on = self.is_online() && !self.home.on_ids(r).is_empty();
            items.push(item(M_OPEN, &format!("Open {}", r.name)));
            items.push(MenuItem::Item { id: M_ALL_OFF, text: "All off".into(), enabled: on });
        } else {
            items.push(item(M_OPEN, "Open"));
        }
        if room.is_some() {
            items.push(item(M_UNPIN, "Unpin"));
        }
        items.push(MenuItem::Sep);
        if let Some(v) = self.update.available.as_ref().filter(|_| icon == tray::MAIN) {
            items.push(item(M_UPDATE, &format!("Update to {v}")));
        }
        items.push(item(M_SETTINGS, "Settings"));
        if icon == tray::MAIN {
            items.push(item(M_QUIT, "Quit Windowsill"));
        }
        tray::show_menu(items, move |id| Cmd::Menu { icon, id });
    }

    fn on_menu(&mut self, icon: u32, id: u32) {
        let room = self.room_of_icon(icon);
        match (id, room) {
            (M_OPEN, _) => self.open_panel(icon),
            (M_ALL_OFF, Some(r)) => {
                self.all_off(&r);
                self.refresh();
            }
            (M_UNPIN, Some(r)) => {
                self.settings.pins.retain(|p| p.room != r);
                self.save();
                self.refresh();
            }
            (M_SETTINGS, _) => self.open_settings(None),
            (M_UPDATE, _) => {
                self.open_settings(Some(PAGE_UPDATES));
                self.update_now();
            }
            (M_QUIT, _) => self.quit(),
            _ => {}
        }
    }

    pub fn handle(&mut self, c: Cmd) {
        match c {
            Cmd::TrayClick(icon) => {
                // a second click on the icon closes its panel
                if panel::open_for() == Some(icon) {
                    panel::hide();
                } else {
                    self.open_panel(icon);
                }
            }
            Cmd::TrayMenu(icon) => self.show_menu(icon),
            Cmd::Menu { icon, id } => self.on_menu(icon, id),
            Cmd::MenuClosed => {}
            Cmd::BalloonClick => self.open_settings(self.update.available.is_some().then_some(PAGE_UPDATES)),
            Cmd::ShowSettings => self.open_settings(None),
            Cmd::ThemeChanged => {
                theme::refresh();
                self.restyle();
            }
            Cmd::Resumed => self.try_now(),
            Cmd::Panel(a) => self.on_panel(a),
            Cmd::Net { run, msg } if run == self.runs => self.on_net(msg),
            // (from a connection that was given up)
            Cmd::Net { .. } => {}
            Cmd::Paired { address, result } => self.on_paired(address, result),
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
                    tray::notify("Windowsill update", &format!("Version {version} is available. Open Settings > Updates to install it."));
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
        // (the new version may have taken over the connection)
        self.connect();
        self.refresh();
        tray::notify("Windowsill was not updated", &self.update.status);
        self.refresh_update_ui();
    }

    // ---------------------------------------------------------------- tick

    fn tick(&mut self) {
        let now = sys::mono_ms();
        self.keep_accent();
        if now >= self.slid_at + SLIDE_MS {
            if let Some((device, level)) = self.slide.take() {
                self.slide(device, level, true);
            }
        }
        let late = self.home.tidy(now);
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
                tray::notify("Windowsill updated", &format!("Now running version {}.", windowsill::VERSION));
            }
        }
        let u = &self.settings.updates;
        if u.mode != 2 && now >= self.update.next_check {
            self.update.next_check = now + 6 * 3600 * 1000;
            self.start_update_check(self.settings.updates.mode == 0);
        }
        if self.update.asked && !self.settings_open() {
            self.update.asked = false;
        }
        if let Some(v) = self.update.ready.clone() {
            let idle = !self.settings_open() && !panel::is_open() && !tray::menu_open();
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
        sys::closing("tray icons");
        tray::remove();
    }

    pub fn quit(&mut self) {
        log::info!("quitting");
        self.save();
        sys::end_soon();
        self.shutdown();
        sys::closing("event loop");
        let _ = slint::quit_event_loop();
    }
}
