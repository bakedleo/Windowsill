//! What happens by itself (core/auto.rs): carries it out, and the page for it in Settings.

use crate::app::designer::renew;
use crate::app::pc;
use crate::app::state::App;
use crate::app::ui::{q, s, UiAct};
use crate::{AutoDevice, AutoRow, SettingsWindow};
use windowsill::core::auto::{turn, Follow, Seen, When, ALL, LATE_MS, MINUTES};
use windowsill::core::pc::is_own;

struct Job {
    when: When,
    begins: bool,
    until: u64,
}

#[derive(Default)]
pub struct Autos {
    follow: Follow,
    jobs: Vec<Job>,
    /// What each has turned off.
    off: [Vec<String>; 4],
    /// Which one shows its devices in Settings.
    open: Option<When>,
    started: bool,
    /// Test hook: instead of what this PC says.
    pub pretend: Option<Seen>,
}

#[derive(Debug, Clone, Copy)]
pub enum AutoAct {
    On(usize, bool),
    Back(usize, bool),
    Minutes(usize, usize),
    Open(usize),
    /// A device, by its place in the list.
    Device(usize, bool),
}

pub fn wire(w: &SettingsWindow) {
    let e = |a: AutoAct| q(UiAct::Auto(a));
    let at = |i: i32| (i.max(0) as usize).min(ALL.len() - 1);
    w.on_auto_set_on(move |i, on| e(AutoAct::On(at(i), on)));
    w.on_auto_set_back(move |i, on| e(AutoAct::Back(at(i), on)));
    w.on_auto_set_minutes(move |i, n| e(AutoAct::Minutes(at(i), n.max(0) as usize)));
    w.on_auto_choose(move |i| e(AutoAct::Open(at(i))));
    w.on_auto_set_device(move |i, on| e(AutoAct::Device(i.max(0) as usize, on)));
}

impl App {
    pub(super) fn auto_tick(&mut self, now: u64) {
        if !self.settings.autos.any() {
            if self.auto.started {
                self.auto = Autos { open: self.auto.open, pretend: self.auto.pretend, ..Default::default() };
            }
            return;
        }
        if !std::mem::replace(&mut self.auto.started, true) && self.settings.autos.start.on && pc::just_signed_in() && now < self.started + 60_000 {
            self.auto.jobs.push(Job { when: When::Start, begins: true, until: now + LATE_MS });
        }
        let facts = self.facts.as_ref().map(|f| Seen { locked: f.locked, idle: f.idle, full: f.full_screen });
        let Some(seen) = self.auto.pretend.or(facts) else { return };
        for (when, begins) in self.auto.follow.look(seen, self.settings.autos.away.minutes, now) {
            // (what was not done in time and is over by now is not done any more)
            let undone = self.auto.jobs.iter().any(|j| j.when == when && j.begins);
            self.auto.jobs.retain(|j| j.when != when);
            if self.settings.autos.get(when).on && !(undone && !begins) {
                self.auto.jobs.push(Job { when, begins, until: now + LATE_MS });
            }
        }
        self.auto.jobs.retain(|j| now < j.until);
        if self.is_online() && !self.home.rooms.is_empty() {
            for j in std::mem::take(&mut self.auto.jobs) {
                self.do_auto(j.when, j.begins);
            }
        }
    }

    /// Test hook, and for a PC that was just signed in to.
    pub(super) fn do_auto(&mut self, when: When, begins: bool) {
        let auto = self.settings.autos.get(when).clone();
        let on = when == When::Start || !begins;
        let which = when as usize;
        let devices = if on && when != When::Start { std::mem::take(&mut self.auto.off[which]) } else { auto.devices };
        if on && when != When::Start && !auto.back {
            return;
        }
        let mut n = 0;
        for id in devices {
            let Some(d) = self.device(&id).filter(|d| d.available && d.on == Some(!on)) else { continue };
            let Some(a) = turn(&d, on) else { continue };
            if self.ask_home(&id, a).is_some() {
                n += 1;
                if !on {
                    self.auto.off[which].push(id);
                }
            }
        }
        log::info!("{when:?} {}: {n} devices turned {}", if begins { "begins" } else { "is over" }, if on { "on" } else { "off" });
        self.refresh();
    }

    /// Everything that can be switched: id, name with its room.
    fn auto_devices(&self) -> Vec<(String, String)> {
        let mut out = vec![];
        for (_, devices) in self.by_room() {
            for (id, d) in devices.iter().filter(|(id, d)| !is_own(id) && turn(d, true).is_some()) {
                out.push((id.clone(), self.name_with_room(id, d)));
            }
        }
        out
    }

    pub(super) fn fill_autos(&self, w: &SettingsWindow) {
        let known = self.auto_devices();
        let rows: Vec<AutoRow> = ALL
            .iter()
            .map(|when| {
                let a = self.settings.autos.get(*when);
                let names: Vec<&str> = known.iter().filter(|k| a.devices.contains(&k.0)).map(|k| k.1.as_str()).collect();
                let (icon, title, about, back) = match when {
                    When::Lock => ("\u{E72E}", "When I lock this PC", "Turns off the devices you choose", "Turn them on again when I unlock it"),
                    When::Away => (
                        "\u{E916}",
                        "When I am away from this PC",
                        "No key and no mouse for a while. A movie or a game that is full-screen does not count",
                        "Turn them on again when I am back",
                    ),
                    When::Full => ("\u{E740}", "When something is full-screen", "Turns off the devices you choose during a game or a movie", "Turn them on again when it is over"),
                    When::Start => ("\u{E77B}", "When I sign in to this PC", "Turns on the devices you choose", ""),
                };
                AutoRow {
                    icon: s(icon),
                    title: s(title),
                    about: s(about),
                    on: a.on,
                    back: a.back,
                    back_label: s(back),
                    minutes: if *when == When::Away { MINUTES.iter().position(|m| *m == a.minutes).unwrap_or(1) as i32 } else { -1 },
                    devices: s(&if names.is_empty() { "No devices chosen yet".into() } else { names.join(", ") }),
                    none: names.is_empty(),
                    open: self.auto.open == Some(*when),
                }
            })
            .collect();
        renew(w.get_auto_rows(), rows, |r| w.set_auto_rows(r));
        let chosen = self.auto.open.map(|o| self.settings.autos.get(o).devices.clone()).unwrap_or_default();
        let list: Vec<AutoDevice> = known.iter().map(|k| AutoDevice { name: s(&k.1), on: chosen.contains(&k.0) }).collect();
        renew(w.get_auto_devices(), list, |r| w.set_auto_devices(r));
    }

    pub(super) fn set_auto(&mut self, a: AutoAct) {
        match a {
            AutoAct::On(i, on) => {
                let auto = self.settings.autos.get_mut(ALL[i]);
                auto.on = on;
                let empty = auto.devices.is_empty();
                self.auto.off[i].clear();
                self.auto.jobs.retain(|j| j.when != ALL[i]);
                // (the next question is which devices)
                if on && empty {
                    self.auto.open = Some(ALL[i]);
                } else if !on && self.auto.open == Some(ALL[i]) {
                    self.auto.open = None;
                }
            }
            AutoAct::Back(i, on) => self.settings.autos.get_mut(ALL[i]).back = on,
            AutoAct::Minutes(i, n) => self.settings.autos.get_mut(ALL[i]).minutes = MINUTES[n.min(MINUTES.len() - 1)],
            AutoAct::Open(i) => self.auto.open = if self.auto.open == Some(ALL[i]) { None } else { Some(ALL[i]) },
            AutoAct::Device(i, on) => {
                let id = self.auto_devices().get(i).map(|k| k.0.clone());
                if let (Some(when), Some(id)) = (self.auto.open, id) {
                    let auto = self.settings.autos.get_mut(when);
                    auto.devices.retain(|d| *d != id);
                    if on {
                        auto.devices.push(id);
                    }
                }
            }
        }
        self.save();
        self.set_ears();
        self.refresh();
    }

    /// Test hook: "locked", "unlocked", "idle:12", "full", "clear", "start", "off".
    pub(super) fn pretend(&mut self, what: &str) {
        let mut p = self.auto.pretend.unwrap_or(Seen { locked: Some(false), idle: Some(0), full: Some(false) });
        match what.split_once(':').unwrap_or((what, "")) {
            ("locked", _) => p.locked = Some(true),
            ("unlocked", _) => p.locked = Some(false),
            ("idle", n) => p.idle = n.parse().ok(),
            ("full", _) => p.full = Some(true),
            ("start", _) => return self.do_auto(When::Start, true),
            _ => p.full = Some(false),
        }
        self.auto.pretend = Some(p);
    }
}
