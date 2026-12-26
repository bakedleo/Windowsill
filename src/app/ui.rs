//! The Settings window: filling it, and what its controls do.

use crate::app::assistant::Set;
use crate::app::autoedit::AutoAct;
use crate::app::state::App;
use crate::app::theme;
use crate::app::ui_queue::{push, Cmd};
use crate::app::{net, notes, pc, picture, shortcuts, sys, tray, wol};
use crate::{IconTile, Look, PictureLevels, PresetRow, ScreenRow, SettingsWindow, SwitchRow};
use serde_json::json;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use windows::Win32::Foundation::HWND;
use windowsill::core::appearance::{ThemeMode, DEFAULT_SCHEME};
use windowsill::core::icon::{render_icon, ICONS};
use windowsill::core::pc::{Shared, Wish, DELAYS};
use windowsill::core::picture::{named, names, preset, usable, Levels, Preset, Way};
use windowsill::core::settings::Notes;
use windowsill::core::stack::Corner;
use windowsill::core::{address, protocol};

#[derive(Debug, Clone)]
pub enum UiAct {
    /// The background service: on or off. On is also a newer version of it.
    Service(bool),
    /// Live cards: a device more, its target, its minutes, and one less.
    LiveAdd(i32),
    Door(usize, i32),
    DoorOn(bool),
    TryDoor,
    LiveTarget(String, String),
    LiveAfter(String, i32),
    LiveDrop(String),
    Pair,
    Forget,
    TryAgain,
    /// A room or a device gets an icon beside the clock, or loses it.
    Pin {
        id: String,
        room: bool,
        on: bool,
    },
    Unpin(u32),
    /// What a click on this icon does: 1 acts, 0 opens the controls.
    PinClick(u32, i32),
    /// The free space at the top was pressed: the window follows the mouse.
    DragWindow,
    SetAutostart(bool),
    SaveAppearance,
    PickIcon(i32),
    /// Whether of "can do" (else "can see"), which row, on.
    SharePc(bool, i32, bool),
    /// Whether Home Assistant may wake this PC.
    Wake(bool),
    /// Which monitor, which slider, where to.
    Picture(String, i32, i32),
    PictureBack(String),
    /// Which monitor, whether through NVIDIA, and which of the names.
    Preset(String, bool, usize),
    /// The same, to save what is set under a name.
    PresetSave(String, bool, String),
    PresetName(u32, String),
    PresetGone(u32),
    SaveUpdates,
    CheckUpdates,
    InstallUpdate,
    OpenLogFolder,
    /// Another page of Settings, or a search: what is on it has to be made.
    Refill,
    Design(crate::app::designer::Do),
    /// Whether Home Assistant may send notifications.
    SetNotify(bool),
    SetSpeak(bool),
    SetQuiet(bool),
    /// Where notifications are, as chosen in the lists.
    Notes(NotePlace),
    PcDelay(i32),
    TryNote,
    Auto(AutoAct),
    /// The setup, to a file, from one, or as it was before.
    SaveSetup,
    LoadSetup,
    UndoSetup,
    /// Which device, and the place in its list of choices.
    Watch(String, i32),
    /// A number for a sensor to stay below (true) or above, as typed.
    Limit(String, bool, String),
    Button(crate::app::buttons::Edit),
    Assistant(crate::app::assistant::Set),
}

pub const PAGE_CONNECTION: i32 = 0;
pub const PAGE_POPUP: i32 = 1;
pub const PAGE_PINS: i32 = 2;
pub const PAGE_NOTIFICATIONS: i32 = 3;
pub const PAGE_THIS_PC: i32 = 5;
pub const PAGE_UPDATES: i32 = 6;
pub const PAGE_ASSISTANT: i32 = 8;
pub const PAGE_AUTO: i32 = 9;

type Row = (&'static str, &'static str, &'static str, fn(&mut Shared) -> &mut bool);

const SEE: [Row; 9] = [
    ("\u{E72E}", "Locked", "Whether this PC is locked", |s| &mut s.see_locked),
    ("\u{E916}", "Idle Time", "Minutes since the last key press or mouse movement", |s| &mut s.see_idle),
    ("\u{E77B}", "Signed-In User", "The name of the Windows account", |s| &mut s.see_user),
    ("\u{E7F4}", "Monitors", "Whether they are on", |s| &mut s.see_monitors),
    ("\u{E740}", "Full Screen", "Whether something fills the screen, never what it is", |s| &mut s.see_full_screen),
    ("\u{E9D9}", "Load and Space", "CPU, GPU, memory, free disk space, battery and last boot", |s| &mut s.see_load),
    ("\u{E767}", "Volume and Mute", "Of the sound device in use", |s| &mut s.see_volume),
    ("\u{E7FC}", "Active Program", "Which program is in front, and the list of those with a window. Only their names, never what a window is called", |s| &mut s.see_program),
    ("\u{E8D6}", "Playing Media", "Title and artist of what this PC plays", |s| &mut s.see_media),
];

const DO: [Row; 11] = [
    ("\u{E72E}", "Lock", "", |s| &mut s.do_lock),
    ("\u{E7E8}", "Shut Down and Sleep", "After the wait set below, in which you can cancel it here", |s| &mut s.do_power),
    ("\u{E777}", "Hibernate and Restart", "After the wait set below, in which you can cancel it here", |s| &mut s.do_restart),
    ("\u{F3B1}", "Sign Out", "After the wait set below, in which you can cancel it here", |s| &mut s.do_sign_out),
    ("\u{E7F4}", "Turn the Monitors On and Off", "", |s| &mut s.do_monitors),
    ("\u{E767}", "Set the Volume", "And mute", |s| &mut s.do_volume),
    ("\u{E7F5}", "Choose the Sound Devices", "For sound and microphone, and for calls", |s| &mut s.do_sound),
    ("\u{E768}", "Play, Pause and Skip", "What this PC plays", |s| &mut s.do_media),
    ("\u{E706}", "Set the Picture of the Monitors", "Everything on the page Picture", |s| &mut s.do_picture),
    ("\u{E714}", "Show a Camera", "Opens the window of a camera that is shared with this PC", |s| &mut s.do_camera),
    ("\u{E7BA}", "Shut Down Despite Unsaved Work", "Off: a program with unsaved work can hold up a shutdown. On: it is closed, and that work is lost. An action in Home Assistant can choose", |s| &mut s.force),
];

pub(super) fn q(a: UiAct) {
    push(Cmd::Ui(a));
}

pub(super) fn s(x: &str) -> SharedString {
    SharedString::from(x)
}

fn way(nvidia: bool) -> Way {
    if nvidia { Way::Nvidia } else { Way::Windows }
}

impl App {
    /// `page` None: the one it is on, or the first. What is being typed in an open window stays.
    pub fn open_settings(&mut self, page: Option<i32>) {
        if let Some(w) = self.settings_win.as_ref().filter(|w| w.window().is_visible()) {
            if let Some(p) = page {
                w.set_page(p);
            }
            bring_to_front(w.window());
            return;
        }
        if self.settings_win.is_none() {
            let w = match SettingsWindow::new() {
                Ok(w) => w,
                Err(e) => {
                    log::error!("settings window: {e}");
                    return;
                }
            };
            w.global::<Look>().set_icon_font(s(icon_face()));
            w.set_icons(ModelRc::new(VecModel::from(ICONS.iter().map(|i| IconTile { name: s(i.name), image: image(&render_icon(i, 96, None), 96) }).collect::<Vec<_>>())));
            w.set_scheme_names(ModelRc::new(VecModel::from(std::iter::once("Windows Accent").chain(ICONS.iter().map(|i| i.name)).map(s).collect::<Vec<_>>())));
            // (no larger than the screen)
            let m = sys::monitor_for("").work;
            let k = sys::scale_at(m);
            w.window().set_size(slint::LogicalSize::new(1040f32.min(m.w as f32 / k - 40.0), 800f32.min(m.h as f32 / k - 60.0)));
            wire(&w);
            crate::app::designer::wire(&w);
            crate::app::buttons::wire(&w);
            crate::app::autoedit::wire(&w);
            self.settings_win = Some(w);
        }
        self.fill_settings();
        self.restyle_windows();
        let w = self.settings_win.as_ref().unwrap();
        w.set_page(page.unwrap_or(PAGE_CONNECTION));
        if let Err(e) = w.show() {
            log::error!("cannot show window: {e}");
        }
        self.restyle_windows();
        bring_to_front(self.settings_win.as_ref().unwrap().window());
        // (for the page Picture; refresh() says how long)
        pc::watch(true);
    }

    fn fill_settings(&mut self) {
        let Some(w) = &self.settings_win else { return };
        let w = &w.clone_strong();
        let c = &self.settings.connection;
        w.set_address(s(&c.address));
        if w.get_pc_name().is_empty() {
            w.set_pc_name(s(&std::env::var("COMPUTERNAME").unwrap_or_else(|_| "My PC".into())));
        }
        w.set_code(s(""));
        w.set_pair_error(s(""));
        w.set_autostart(sys::autostart_enabled());
        self.fill_appearance();
        self.fill_pc();
        self.fill_picture();
        w.set_setup_note(s(""));
        w.set_setup_undo(false);
        w.set_update_mode(self.settings.updates.mode);
        w.set_update_channel(self.settings.updates.pre_releases as i32);
        w.set_version(s(windowsill::VERSION));
        self.refresh_settings();
        self.refresh_update_ui();
    }

    /// What Windows knows comes a moment later: until then the slider stays where it was put.
    fn picture_moved(&mut self, id: String, which: i32, to: i32) {
        // (first those of NVIDIA, as in the list)
        let way = if which < 4 { Way::Nvidia } else { Way::Windows };
        let data = match which % 4 {
            0 => json!({ "brightness": to }),
            1 => json!({ "contrast": to }),
            2 => json!({ "gamma": to as f32 / 100.0 }),
            _ => json!({ "vibrance": to }),
        };
        if let Some(s) = self.facts.as_mut().and_then(|f| f.screens.iter_mut().find(|s| s.id == id)) {
            let l = if way == Way::Nvidia { &mut s.nvidia } else { &mut s.windows };
            *l = l.and_then(|l| l.changed(&data)).or(*l);
        }
        self.pictured_at = sys::mono_ms();
        self.fill_picture();
        picture::later(id, way, data);
    }

    fn presets_changed(&mut self) {
        self.save();
        self.tell_pc();
        self.fill_picture();
    }

    fn fill_presets(&self, w: &SettingsWindow) {
        let all = &self.settings.presets;
        let rows: Vec<PresetRow> = all
            .iter()
            .map(|p| {
                let l = p.levels;
                let more = if p.way == Way::Nvidia { format!(", vibrance {}%", l.vibrance) } else { String::new() };
                let text = format!("{}: brightness {}%, contrast {}%, gamma {:.2}{more}", p.way.name(), l.brightness, l.contrast, l.gamma);
                PresetRow { id: p.id as i32, name: s(&p.name), nvidia: p.way == Way::Nvidia, text: s(&text) }
            })
            .collect();
        // (a list made anew would close what is open in it)
        if w.get_nvidia_presets().row_count() > 0 && w.get_presets().iter().eq(rows.iter().cloned()) {
            return;
        }
        let list = |way| -> ModelRc<SharedString> {
            let names = std::iter::once("Custom".to_string()).chain(names(all, way));
            ModelRc::new(VecModel::from(names.map(|n| s(&n)).collect::<Vec<_>>()))
        };
        w.set_nvidia_presets(list(Way::Nvidia));
        w.set_windows_presets(list(Way::Windows));
        w.set_presets(ModelRc::new(VecModel::from(rows)));
    }

    pub(super) fn fill_picture(&self) {
        let Some(w) = self.settings_win.as_ref().filter(|w| w.window().is_visible()) else { return };
        self.fill_presets(w);
        let screens = self.facts.as_ref().map(|f| f.screens.as_slice()).unwrap_or_default();
        let rows: Vec<ScreenRow> = screens
            .iter()
            .map(|m| {
                let all = &self.settings.presets;
                let levels = |l: Option<Levels>, way: Way| {
                    let l = l.unwrap_or_default();
                    let now = m.preset(all, way).and_then(|n| names(all, way).iter().position(|o| *o == n));
                    PictureLevels { brightness: l.brightness as i32, contrast: l.contrast as i32, gamma: (l.gamma * 100.0).round() as i32, vibrance: l.vibrance as i32, preset: now.map_or(0, |i| i as i32 + 1), chosen: s(m.chosen[(way == Way::Windows) as usize].as_deref().filter(|n| preset(all, way, n).is_some()).unwrap_or_default()) }
                };
                ScreenRow {
                    id: s(&m.id),
                    name: s(&m.name),
                    problem: s(&m.problem),
                    changed: m.changed,
                    has_nvidia: m.nvidia.is_some(),
                    has_windows: m.windows.is_some(),
                    nvidia: levels(m.nvidia, Way::Nvidia),
                    windows: levels(m.windows, Way::Windows),
                }
            })
            .collect();
        // (a list made anew would take the slider out of the hand that moves it)
        let now = w.get_screens();
        let ids = |r: &ScreenRow| r.id.clone();
        if now.iter().map(|r| ids(&r)).eq(rows.iter().map(ids)) {
            for (i, r) in rows.into_iter().enumerate() {
                if now.row_data(i).as_ref() != Some(&r) {
                    now.set_row_data(i, r);
                }
            }
        } else {
            w.set_screens(ModelRc::new(VecModel::from(rows)));
        }
    }

    fn fill_pc(&self) {
        let Some(w) = &self.settings_win else { return };
        let mut now = self.settings.pc.clone();
        let mut rows = |rows: &[Row]| {
            let rows: Vec<SwitchRow> = rows.iter().map(|r| SwitchRow { icon: s(r.0), title: s(r.1), text: s(r.2), on: *(r.3)(&mut now) }).collect();
            ModelRc::new(VecModel::from(rows))
        };
        self.fill_service();
        w.set_pc_see(rows(&SEE));
        w.set_pc_do(rows(&DO));
        w.set_wake(self.settings.pc.wake);
        w.set_wake_text(s(&wol::state()));
        let delay = self.settings.pc.delay;
        w.set_pc_delay(DELAYS.iter().position(|d| *d >= delay).unwrap_or(DELAYS.len() - 1) as i32);
    }

    pub(super) fn fill_appearance(&self) {
        let Some(w) = &self.settings_win else { return };
        let a = &self.settings.appearance;
        w.set_theme_index(match a.theme {
            ThemeMode::Windows => 0,
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        });
        w.set_match_icon(a.match_icon);
        w.set_scheme_index(ICONS.iter().position(|i| i.id == a.scheme).map(|i| i as i32 + 1).unwrap_or(0));
        let icon = theme::icon();
        w.set_icon_index(ICONS.iter().position(|i| i.id == icon.id).unwrap_or(0) as i32);
    }

    fn appearance_changed(&mut self) {
        self.save();
        theme::set_appearance(&self.settings.appearance);
        self.fill_appearance();
        self.restyle();
        shortcuts::sync(theme::icon());
    }

    /// The parts that change by themselves: the connection and the devices.
    pub fn refresh_settings(&mut self) {
        let Some(w) = &self.settings_win.as_ref().map(|w| w.clone_strong()) else {
            return;
        };
        let paired = self.settings.paired();
        w.set_paired(paired);
        w.set_pairing(self.pairing);
        let (light, status) = self.status();
        w.set_conn_state(light as i32);
        w.set_conn_status(s(&status));
        w.set_conn_detail(s(match paired {
            true if sys::is_demo() => "Made-up rooms and devices, for trying things out. Nothing here is real, and nothing is kept.",
            true => &self.settings.connection.address,
            false => "",
        }));
        match w.get_page() {
            PAGE_POPUP => self.fill_designer(w),
            PAGE_PINS => self.fill_pins(w),
            PAGE_ASSISTANT => self.fill_assistant(w),
            PAGE_AUTO => self.fill_autos(w),
            PAGE_NOTIFICATIONS => {
                w.set_notify(self.settings.pc.notify);
                w.set_speak(self.settings.pc.speak);
                w.set_quiet(self.settings.quiet.full_screen);
                let n = &self.settings.notes;
                show_monitors(w, n);
                w.set_note_corner(Corner::ALL.iter().position(|c| *c == n.corner).unwrap_or(3) as i32);
                w.set_note_width(n.columns.clamp(3, 5) as i32 - 3);
                self.fill_watched(w);
                self.fill_limits(w);
                self.fill_live(w);
                self.fill_door(w)
            }
            _ => {}
        }
    }

    pub fn restyle_windows(&self) {
        let Some(w) = &self.settings_win else { return };
        let p = theme::palette();
        let l = w.global::<Look>();
        l.set_app_icon(image(&render_icon(theme::icon(), 128, None), 128));
        // (as it is while connected, at the pixels this screen has)
        let small = (16.0 * w.window().scale_factor()).round() as u32;
        w.set_tray_preview(image(&render_icon(theme::icon(), small, Some(tray::DOT_OK)), small));
        dress(&l, &p);
        w.invoke_set_scheme(p.dark);
        self.style_frame();
    }

    /// Title bar and icon. Slint makes a window a moment after `show`: tries again until then.
    fn style_frame(&self) {
        let Some(w) = self.settings_win.as_ref().filter(|w| w.window().is_visible()) else {
            return;
        };
        let done = style_window(w.window(), &theme::palette());
        self.styled.set(done);
        if !done {
            slint::Timer::single_shot(std::time::Duration::from_millis(60), || push(Cmd::Tick));
        }
    }

    /// Slint takes the Windows accent colour whenever a window opens or the Windows theme
    /// changes; this puts the scheme's one back. Cheap when nothing changed.
    pub fn keep_accent(&self) {
        if !self.styled.get() {
            self.style_frame();
        }
        if let Some(w) = &self.settings_win {
            set_widget_accent(w.window(), rgb(theme::palette().accent));
        }
    }

    pub fn settings_open(&self) -> bool {
        self.settings_win.as_ref().is_some_and(|w| w.window().is_visible())
    }

    pub fn refresh_update_ui(&self) {
        let Some(w) = &self.settings_win else { return };
        let u = &self.update;
        let st = match (u.checking, u.install_when_ready) {
            (true, true) => "Downloading the update. Windowsill restarts when it is done.",
            (true, false) => "Checking...",
            _ if u.status.is_empty() => "Not checked yet.",
            _ => &u.status,
        };
        w.set_update_busy(u.checking);
        w.set_update_status(s(st));
        w.set_update_ready(u.available.is_some());
        let notes: String = match u.available {
            Some(_) => plain_notes(&u.notes),
            None => String::new(),
        };
        w.set_update_notes(s(&notes));
    }

    pub fn on_ui(&mut self, a: UiAct) {
        let Some(w) = self.settings_win.as_ref().map(|w| w.clone_strong()) else {
            return;
        };
        match a {
            UiAct::Pair => self.start_pairing(&w.get_address(), &w.get_code(), &w.get_pc_name()),
            UiAct::Forget => self.forget_home(),
            UiAct::Service(on) => self.turn_service(on),
            UiAct::TryAgain => self.try_now(),
            UiAct::Pin { id, room: true, on } => self.pin(&id, on),
            UiAct::Pin { id, room: false, on } => self.pin_device(&id, on),
            UiAct::Unpin(icon) => self.unpin(icon),
            UiAct::PinClick(icon, acts) => {
                if let Some(p) = self.settings.pin_mut(icon) {
                    p.click_acts = acts == 1;
                    self.save();
                }
            }
            UiAct::DragWindow => drag_window(w.window()),
            UiAct::SetAutostart(on) => {
                let r = if sys::is_demo() { Ok(()) } else { sys::set_autostart(on) };
                w.set_general_status(s(&r.err().map(|e| format!("Windows did not take that: {e:#}")).unwrap_or_default()));
                w.set_autostart(sys::autostart_enabled());
            }
            UiAct::SaveAppearance => {
                let a = &mut self.settings.appearance;
                a.theme = [ThemeMode::Windows, ThemeMode::Light, ThemeMode::Dark][w.get_theme_index().clamp(0, 2) as usize];
                let matched = w.get_match_icon();
                if a.match_icon && !matched {
                    // start from the colours on screen
                    a.scheme = a.icon.clone();
                } else {
                    a.scheme = usize::try_from(w.get_scheme_index() - 1).ok().and_then(|i| ICONS.get(i)).map(|i| i.id).unwrap_or(DEFAULT_SCHEME).into();
                }
                a.match_icon = matched;
                self.appearance_changed();
            }
            UiAct::PickIcon(i) => {
                if let Some(i) = ICONS.get(i.max(0) as usize) {
                    self.settings.appearance.icon = i.id.into();
                    self.appearance_changed();
                }
            }
            UiAct::SharePc(act, i, on) => {
                let rows: &[Row] = if act { &DO } else { &SEE };
                if let Some(r) = rows.get(i.max(0) as usize) {
                    *(r.3)(&mut self.settings.pc) = on;
                    self.save();
                    self.tell_pc();
                }
            }
            UiAct::Wake(on) => {
                self.settings.pc.wake = on;
                self.save();
                self.tell_pc();
            }
            UiAct::Picture(id, which, to) => self.picture_moved(id, which, to),
            UiAct::Preset(id, nvidia, i) => {
                let (way, all) = (way(nvidia), &self.settings.presets);
                // (the first line is "Custom")
                let Some(name) = i.checked_sub(1).and_then(|i| names(all, way).into_iter().nth(i)) else { return };
                let Ok(levels) = named(all, way, &name) else { return };
                if let Some(s) = self.facts.as_mut().and_then(|f| f.screens.iter_mut().find(|s| s.id == id)) {
                    *(if nvidia { &mut s.nvidia } else { &mut s.windows }) = Some(levels);
                    s.chosen[!nvidia as usize] = Some(name.clone());
                }
                self.pictured_at = sys::mono_ms();
                self.fill_picture();
                pc::wish(Wish::Preset(Some(id), way, name, Some(levels)), None);
            }
            UiAct::PresetSave(id, nvidia, name) => {
                let way = way(nvidia);
                let screen = self.facts.as_mut().and_then(|f| f.screens.iter_mut().find(|s| s.id == id));
                let (Some(s), Some(name)) = (screen, usable(&name)) else { return };
                let Some(levels) = (if nvidia { s.nvidia } else { s.windows }) else { return };
                s.chosen[!nvidia as usize] = Some(name.clone());
                let set = &mut self.settings;
                match set.presets.iter_mut().find(|p| p.way == way && p.name.to_lowercase() == name.to_lowercase()) {
                    Some(p) => (p.name, p.levels) = (name.clone(), levels),
                    None => {
                        set.last_preset += 1;
                        set.presets.push(Preset { id: set.last_preset, name: name.clone(), way, levels });
                        set.presets.sort_by_key(|p| p.name.to_lowercase());
                    }
                }
                self.presets_changed();
                pc::wish(Wish::Preset(Some(id), way, name, Some(levels)), None);
            }
            UiAct::PresetName(id, name) => {
                let all = &mut self.settings.presets;
                let Some((at, name)) = all.iter().position(|p| p.id == id).zip(usable(&name)) else { return };
                if preset(all, all[at].way, &name).is_some_and(|p| p.id != id) {
                    return;
                }
                all[at].name = name;
                all.sort_by_key(|p| p.name.to_lowercase());
                self.presets_changed();
            }
            UiAct::PresetGone(id) => {
                self.settings.presets.retain(|p| p.id != id);
                self.presets_changed();
            }
            UiAct::PictureBack(id) => pc::wish(Wish::PictureNormal(Some(id), None), None),
            UiAct::SaveUpdates => {
                self.settings.updates.mode = w.get_update_mode().clamp(0, 2);
                self.settings.updates.pre_releases = w.get_update_channel() == 1;
                self.save();
            }
            UiAct::CheckUpdates => {
                self.update.asked = true;
                self.start_update_check(false);
            }
            UiAct::InstallUpdate => self.update_now(),
            UiAct::OpenLogFolder => sys::open_url(&sys::data_dir().to_string_lossy()),
            UiAct::Refill => self.refresh_settings(),
            UiAct::Design(d) => self.on_design(&w, d),
            UiAct::SetNotify(on) => {
                self.settings.pc.notify = on;
                self.save();
                self.tell_pc();
            }
            UiAct::SetSpeak(on) => {
                self.settings.pc.speak = on;
                self.save();
                self.tell_pc();
            }
            UiAct::SetQuiet(on) => {
                self.settings.quiet.full_screen = on;
                self.save();
            }
            UiAct::Notes(i) => {
                let n = &mut self.settings.notes;
                match monitor_rows(n).1.get(i.monitor as usize) {
                    Some((device, id)) => (n.monitor, n.monitor_id) = (device.clone(), id.clone()),
                    None => log::warn!("no such monitor"),
                }
                n.corner = Corner::ALL[i.corner.clamp(0, 3) as usize];
                n.columns = i.width.clamp(0, 2) as usize + 3;
                self.save();
                notes::set(&self.settings.notes);
            }
            UiAct::PcDelay(i) => {
                self.settings.pc.delay = DELAYS[(i.max(0) as usize).min(DELAYS.len() - 1)];
                self.save();
            }
            UiAct::TryNote => self.try_note(),
            UiAct::Auto(a) => self.set_auto(a),
            UiAct::SaveSetup => self.save_setup(&w),
            UiAct::LoadSetup => self.load_setup(&w),
            UiAct::UndoSetup => self.undo_setup(&w),
            UiAct::Watch(id, i) => self.set_watched(&id, i),
            UiAct::Limit(id, above, text) => self.set_limit(&id, above, &text),
            UiAct::LiveAdd(i) => self.add_live(i),
            UiAct::Door(which, i) => self.set_door(which, i),
            UiAct::DoorOn(on) => self.set_door_on(on),
            UiAct::TryDoor => self.try_door(),
            UiAct::LiveTarget(id, text) => self.set_live_target(&id, &text),
            UiAct::LiveAfter(id, i) => self.set_live_after(&id, i),
            UiAct::LiveDrop(id) => self.put_live(&id, None),
            UiAct::Button(e) => self.on_edit(&w, e),
            UiAct::Assistant(set) => {
                self.set_assistant(set);
                self.refresh();
            }
        }
    }

    fn start_pairing(&mut self, typed: &str, code: &str, name: &str) {
        if self.pairing {
            return;
        }
        if sys::is_demo() {
            // (back to the made-up home)
            self.settings = windowsill::core::demo::Demo::default().settings();
            self.connect();
            return self.refresh();
        }
        let error = |app: &App, text: &str| {
            if let Some(w) = &app.settings_win {
                w.set_pair_error(s(text));
            }
        };
        let Some(a) = address::parse(typed) else {
            return error(self, "Enter the address of Home Assistant, such as homeassistant.local");
        };
        let Some(code) = protocol::clean_code(code) else {
            return error(self, "The code has six digits");
        };
        let name = if name.trim().is_empty() { "My PC" } else { name.trim() };
        error(self, "");
        if let Some(w) = &self.settings_win {
            w.set_plain(!a.tls);
        }
        if self.settings.connection.pc_id.len() != 32 {
            self.settings.connection.pc_id = sys::new_id();
        }
        self.pairing = true;
        net::pair(&self.rt, a, code, self.settings.connection.pc_id.clone(), name.to_string());
        self.refresh_settings();
    }

    pub fn on_paired(&mut self, address: String, result: Result<net::PairDone, String>) {
        self.pairing = false;
        match result.and_then(|p| sys::protect(&p.key).map(|k| (p, k)).map_err(|e| format!("The key cannot be stored: {e:#}"))) {
            Ok((p, key)) => {
                let c = &mut self.settings.connection;
                (c.address, c.home, c.key, c.certificates) = (address, p.home, key, p.certificates);
                self.save();
                self.connect();
                if let Some(w) = &self.settings_win {
                    w.set_code(s(""));
                    w.set_address(s(&self.settings.connection.address));
                }
            }
            Err(e) => {
                if let Some(w) = &self.settings_win {
                    w.set_pair_error(s(&e));
                }
            }
        }
        self.refresh();
    }
}

/// Release notes without their Markdown.
fn plain_notes(md: &str) -> String {
    let line = |l: &str| {
        let l = l.trim_start_matches('#').trim_start();
        l.strip_prefix("- ").map(|t| format!("\u{2022} {t}")).unwrap_or(l.to_string())
    };
    // (the line with the checksum is for HACS)
    let text = md.replace(['*', '`'], "").lines().filter(|l| !l.starts_with("SHA-256:")).map(|l| line(l.trim())).collect::<Vec<_>>().join("\n");
    text.trim().chars().take(2500).collect()
}

fn icon_face() -> &'static str {
    let fluent =
        sys::reg_string(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts", "Segoe Fluent Icons (TrueType)").is_some();
    if fluent {
        "Segoe Fluent Icons"
    } else {
        "Segoe MDL2 Assets"
    }
}

/// The colours of a window.
fn dress(l: &Look, p: &theme::Palette) {
    l.set_dark(p.dark);
    l.set_page(rgb(p.bg));
    l.set_card(rgb(p.card));
    l.set_card_hover(rgb(p.card_hover));
    l.set_card_border(rgb(p.border));
    l.set_nav_hover(rgb(p.hover));
    l.set_line(rgb(p.line));
    l.set_text(rgb(p.text));
    l.set_text_dim(rgb(p.text_dim));
    l.set_text_faint(rgb(p.text_faint));
    l.set_accent(rgb(p.accent));
    l.set_ok(rgb(p.ok));
    l.set_warn(rgb(p.warn));
    l.set_bad(rgb(p.err));
}

fn rgb(c: u32) -> slint::Color {
    slint::Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub(super) fn image(argb: &[u32], size: u32) -> slint::Image {
    let px: Vec<u8> = argb.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]).collect();
    slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(&px, size, size))
}

/// Buttons, switches and lists take their accent from here (hue and strength; Slint keeps the
/// lightness Windows uses). Not public API in Slint, so its version is pinned in Cargo.toml.
fn set_widget_accent(w: &slint::Window, c: slint::Color) {
    slint::private_unstable_api::re_exports::WindowInner::from_pub(w).context().set_accent_color(c);
}

/// Icon, title bar theme and accent of a Slint window. False while its native window does not
/// exist yet (Slint makes it a moment after `show`).
fn style_window(w: &slint::Window, p: &theme::Palette) -> bool {
    set_widget_accent(w, rgb(p.accent));
    let Some(hwnd) = hwnd_of(w) else { return false };
    tray::set_window_icon(hwnd);
    sys::set_title_bar(hwnd, p.dark, p.bg, p.text);
    true
}

/// The native window, once there is one.
pub(super) fn hwnd_of(w: &slint::Window) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = w.window_handle();
    let h = handle.window_handle().ok()?;
    match h.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

fn wire(w: &SettingsWindow) {
    w.on_pair(|| q(UiAct::Pair));
    w.on_forget(|| q(UiAct::Forget));
    w.on_try_again(|| q(UiAct::TryAgain));
    w.on_drag_window(|| q(UiAct::DragWindow));
    w.on_set_service(|on| q(UiAct::Service(on)));
    w.on_set_autostart(|on| q(UiAct::SetAutostart(on)));
    w.on_save_appearance(|| q(UiAct::SaveAppearance));
    w.on_pick_icon(|i| q(UiAct::PickIcon(i)));
    w.on_choose_preset(|id, nvidia, i| q(UiAct::Preset(id.to_string(), nvidia, i.max(0) as usize)));
    w.on_save_preset(|id, nvidia, name| q(UiAct::PresetSave(id.to_string(), nvidia, name.to_string())));
    w.on_rename_preset(|id, name| q(UiAct::PresetName(id as u32, name.to_string())));
    w.on_delete_preset(|id| q(UiAct::PresetGone(id as u32)));
    let win = w.as_weak();
    w.on_preset_name(move |nvidia, id, name| {
        let Some(name) = usable(&name) else { return 2 };
        let taken = |p: PresetRow| p.nvidia == nvidia && p.id != id && p.name.to_lowercase() == name.to_lowercase();
        win.upgrade().is_some_and(|w| w.get_presets().iter().any(taken)) as i32
    });
    w.on_set_wake(|on| q(UiAct::Wake(on)));
    w.on_picture(|id, which, to| q(UiAct::Picture(id.to_string(), which, to)));
    w.on_picture_back(|id| q(UiAct::PictureBack(id.to_string())));
    w.on_share_pc(|act, i, on| q(UiAct::SharePc(act, i, on)));
    let weak = w.as_weak();
    w.on_save_pc_delay(move || {
        if let Some(w) = weak.upgrade() {
            q(UiAct::PcDelay(w.get_pc_delay()));
        }
    });
    w.on_save_updates(|| q(UiAct::SaveUpdates));
    w.on_check_updates(|| q(UiAct::CheckUpdates));
    w.on_install_update(|| q(UiAct::InstallUpdate));
    w.on_page_changed(|| q(UiAct::Refill));
    w.on_watch_filtered(|| q(UiAct::Refill));
    w.on_set_notify(|on| q(UiAct::SetNotify(on)));
    w.on_set_speak(|on| q(UiAct::SetSpeak(on)));
    let weak = w.as_weak();
    w.on_save_notes(move || {
        if let Some(w) = weak.upgrade() {
            q(UiAct::Notes(NotePlace { monitor: w.get_note_monitor(), corner: w.get_note_corner(), width: w.get_note_width() }));
        }
    });
    w.on_try_note(|| q(UiAct::TryNote));
    w.on_set_quiet(|on| q(UiAct::SetQuiet(on)));
    w.on_setup_save(|| q(UiAct::SaveSetup));
    w.on_setup_load(|| q(UiAct::LoadSetup));
    w.on_setup_back(|| q(UiAct::UndoSetup));
    w.on_set_watch(|id, i| q(UiAct::Watch(id.into(), i)));
    w.on_live_add(|i| q(UiAct::LiveAdd(i)));
    w.on_set_door(|which, i| q(UiAct::Door(which.clamp(0, 2) as usize, i)));
    w.on_set_door_on(|on| q(UiAct::DoorOn(on)));
    w.on_try_door(|| q(UiAct::TryDoor));
    w.on_live_target(|id, text| q(UiAct::LiveTarget(id.into(), text.into())));
    w.on_live_after(|id, i| q(UiAct::LiveAfter(id.into(), i)));
    w.on_live_drop(|id| q(UiAct::LiveDrop(id.into())));
    w.on_set_limit(|id, above, text| q(UiAct::Limit(id.into(), above, text.into())));
    w.on_a_set_home_voice(|on| q(UiAct::Assistant(Set::HomeVoice(on))));
    w.on_a_set_aloud(|on| q(UiAct::Assistant(Set::Aloud(on))));
    w.on_a_set_wake(|on| q(UiAct::Assistant(Set::Wake(on))));
    w.on_d_set_bar(|i| q(UiAct::Assistant(Set::Bar(i))));
    w.on_a_set_muted(|on| q(UiAct::Assistant(Set::Muted(on))));
    w.on_open_log_folder(|| q(UiAct::OpenLogFolder));
    w.window().on_close_requested(|| slint::CloseRequestResponse::HideWindow);
}

/// (A window shown for the first time has no native window yet, and comes to the front by itself.)
/// Lets Windows move the window with the mouse, as it does with the title bar.
fn drag_window(w: &slint::Window) {
    use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, VK_LBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, PostMessageW, HTCAPTION, WM_LBUTTONUP, WM_NCLBUTTONDOWN};
    let Some(h) = hwnd_of(w) else { return };
    unsafe {
        // (let go already: it was only a click)
        if GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 {
            return;
        }
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let at = |p: POINT| LPARAM(((p.y as u32) << 16 | (p.x as u32 & 0xffff)) as i32 as isize);
        let mut inside = pt;
        let _ = ScreenToClient(h, &mut inside);
        let _ = ReleaseCapture();
        // (Windows keeps the real release to itself: without this one the window would wait for it)
        let _ = PostMessageW(h, WM_LBUTTONUP, WPARAM(0), at(inside));
        let _ = PostMessageW(h, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), at(pt));
    }
}

fn bring_to_front(w: &slint::Window) {
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};
    w.set_minimized(false);
    if let Some(h) = hwnd_of(w) {
        unsafe {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct NotePlace {
    pub monitor: i32,
    pub corner: i32,
    pub width: i32,
}

/// The monitors for the list, each with its name and lasting id, and which one is chosen. One that is off or
/// unplugged is in it too: it stays chosen until the user picks another.
fn monitor_rows(n: &Notes) -> (Vec<String>, Vec<(String, String)>, usize) {
    let mons = sys::monitors();
    let ids = sys::monitor_ids(&mons);
    let mut names = vec!["Primary Monitor".to_string()];
    let mut rows = vec![(String::new(), String::new())];
    for (i, (m, id)) in mons.iter().zip(&ids).enumerate() {
        names.push(format!("Monitor {} ({} x {}{})", i + 1, m.full.w, m.full.h, if m.primary { ", primary" } else { "" }));
        rows.push((id.device.clone(), id.id.clone()));
    }
    let mut at = 0;
    if !n.monitor.is_empty() || !n.monitor_id.is_empty() {
        at = windowsill::core::monitor::find(&ids, &n.monitor, &n.monitor_id).map_or(rows.len(), |i| i + 1);
        if at == rows.len() {
            names.push("Your Monitor (not connected)".into());
            rows.push((n.monitor.clone(), n.monitor_id.clone()));
        }
    }
    (names, rows, at)
}

fn show_monitors(w: &SettingsWindow, n: &Notes) {
    let (names, _, at) = monitor_rows(n);
    let same = w.get_note_monitors().iter().map(|t| t.to_string()).eq(names.iter().cloned());
    if !same {
        w.set_note_monitors(ModelRc::new(VecModel::from(names.iter().map(|t| s(t)).collect::<Vec<_>>())));
    }
    w.set_note_monitor(at as i32);
}
