//! The PC as a device in Home Assistant: what it tells, what it can be asked for, and what the user
//! lets it (Settings > This PC). Never told, whatever the settings: which program is in front, window
//! titles, what plays, and whether microphone or camera are in use.

use crate::core::protocol::{Action, Device};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// What the user allows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Shared {
    pub see_locked: bool,
    pub see_idle: bool,
    pub see_user: bool,
    pub see_monitors: bool,
    pub see_full_screen: bool,
    pub see_load: bool,
    pub see_volume: bool,
    pub do_lock: bool,
    /// Shut down and sleep.
    pub do_power: bool,
    /// Hibernate and restart.
    pub do_restart: bool,
    pub do_sign_out: bool,
    pub do_monitors: bool,
    pub do_volume: bool,
    /// Shows what Home Assistant sends.
    pub notify: bool,
    /// Says what Home Assistant has it say.
    pub speak: bool,
    /// Shutting down closes programs that object, and what was not saved in them is lost.
    pub force: bool,
    /// Seconds until it happens, for whoever sits there to cancel.
    pub delay: u32,
}

/// What can be chosen for it.
pub const DELAYS: [u32; 6] = [0, 15, 30, 60, 120, 300];

impl Default for Shared {
    fn default() -> Self {
        Shared {
            see_locked: true,
            see_idle: true,
            see_user: true,
            see_monitors: true,
            see_full_screen: true,
            see_load: true,
            see_volume: true,
            do_lock: true,
            do_power: true,
            do_restart: false,
            do_sign_out: false,
            do_monitors: true,
            do_volume: true,
            notify: true,
            speak: true,
            force: false,
            delay: 60,
        }
    }
}

/// What there is to know. None: not known (yet), or this PC has no such thing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Facts {
    pub locked: Option<bool>,
    /// Whole minutes.
    pub idle: Option<u64>,
    pub user: Option<String>,
    pub monitors: Option<bool>,
    pub full_screen: Option<bool>,
    pub cpu: Option<u8>,
    pub gpu: Option<u8>,
    pub memory: Option<u8>,
    /// When Windows started, as RFC 3339.
    pub boot: Option<String>,
    pub battery: Option<u8>,
    pub charging: Option<bool>,
    /// Free GB by drive letter.
    pub disks: BTreeMap<char, f64>,
    pub volume: Option<u8>,
    pub muted: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PcAction {
    Lock,
    Sleep,
    Hibernate,
    ShutDown,
    Restart,
    SignOut,
    Monitors(bool),
    Volume(u8),
    Muted(bool),
}

impl PcAction {
    pub fn read(name: &str, data: &Value) -> Option<PcAction> {
        let on = || data.get("on").and_then(Value::as_bool);
        Some(match name {
            "lock" => PcAction::Lock,
            "sleep" => PcAction::Sleep,
            "hibernate" => PcAction::Hibernate,
            "shut_down" => PcAction::ShutDown,
            "restart" => PcAction::Restart,
            "sign_out" => PcAction::SignOut,
            "monitors" => PcAction::Monitors(on()?),
            "muted" => PcAction::Muted(on()?),
            "volume" => PcAction::Volume(data.get("level")?.as_u64().filter(|v| *v <= 100)? as u8),
            _ => return None,
        })
    }

    /// Whoever sits at the PC gets some time to object.
    pub fn counts_down(&self) -> bool {
        matches!(self, PcAction::Sleep | PcAction::Hibernate | PcAction::ShutDown | PcAction::Restart | PcAction::SignOut)
    }

    /// "Shutting down", "shut down"
    pub fn words(&self) -> (&'static str, &'static str) {
        match self {
            PcAction::Sleep => ("Going to sleep", "go to sleep"),
            PcAction::Hibernate => ("Hibernating", "hibernate"),
            PcAction::Restart => ("Restarting", "restart"),
            PcAction::SignOut => ("Signing out", "sign you out"),
            _ => ("Shutting down", "shut down"),
        }
    }
}

/// A shutdown or the like that is about to come.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub action: PcAction,
    /// When it happens, and how long before that it is announced.
    pub at: u64,
    pub span: u64,
    /// Not the short wait after somebody asked for it, but some time ahead: it can also be put off.
    pub warning: bool,
    /// Whether it closes programs that object. None: as it is set here.
    pub force: Option<bool>,
}

const MINUTE: u64 = 60_000;
pub const LATER_MINUTES: u64 = 30;

impl Plan {
    /// `data` may have "warn": minutes, and "force".
    pub fn new(action: PcAction, data: &Value, now: u64, delay: u32) -> Plan {
        let warn = data.get("warn").and_then(Value::as_u64).filter(|m| *m <= 60);
        let span = warn.map_or(delay.min(3600) as u64 * 1000, |m| m * MINUTE);
        Plan { action, at: now + span, span, warning: warn.is_some_and(|m| m > 0), force: data.get("force").and_then(Value::as_bool) }
    }

    pub fn put_off(&mut self) {
        self.at += LATER_MINUTES * MINUTE;
    }

    /// Whether it is time to say so.
    pub fn shows(&self, now: u64) -> bool {
        now + self.span >= self.at
    }
}

/// What of this PC can be on the popup. They work without Home Assistant.
pub const OWN: [&str; 4] = ["pc:volume", "pc:monitors", "pc:lock", "pc:sleep"];

pub fn is_own(device: &str) -> bool {
    device.starts_with("pc:")
}

/// One of them, as if it were a device of Home Assistant.
pub fn own_device(id: &str, facts: Option<&Facts>) -> Option<Device> {
    let button = |name: &str, icon: &str| Device { kind: "button".into(), name: name.into(), icon: Some(icon.into()), available: true, ..Default::default() };
    Some(match id {
        "pc:volume" => {
            let (volume, muted) = facts.map_or((None, None), |f| (f.volume, f.muted));
            Device {
                kind: "volume".into(),
                name: "Volume".into(),
                icon: Some(if muted == Some(true) || volume == Some(0) { "volume-off" } else { "volume-high" }.into()),
                available: volume.is_some(),
                can: vec!["level".into(), "mute".into()],
                level: volume,
                muted,
                ..Default::default()
            }
        }
        "pc:monitors" => button("Monitors off", "monitor-off"),
        "pc:lock" => button("Lock", "monitor-lock"),
        "pc:sleep" => Device { class: Some("sleep".into()), ..button("Sleep", "power-sleep") },
        _ => return None,
    })
}

pub fn own_action(id: &str, action: &Action) -> Option<PcAction> {
    Some(match (id, action) {
        ("pc:volume", Action::Level(l)) => PcAction::Volume((*l).min(100)),
        ("pc:volume", Action::Mute(on)) => PcAction::Muted(*on),
        ("pc:monitors", Action::Press("run")) => PcAction::Monitors(false),
        ("pc:lock", Action::Press("run")) => PcAction::Lock,
        ("pc:sleep", Action::Press("run")) => PcAction::Sleep,
        _ => return None,
    })
}

impl Shared {
    pub fn allows(&self, a: PcAction) -> bool {
        match a {
            PcAction::Lock => self.do_lock,
            PcAction::Sleep | PcAction::ShutDown => self.do_power,
            PcAction::Hibernate | PcAction::Restart => self.do_restart,
            PcAction::SignOut => self.do_sign_out,
            PcAction::Monitors(_) => self.do_monitors,
            PcAction::Volume(_) | PcAction::Muted(_) => self.do_volume,
        }
    }

    /// The message for Home Assistant: only what is allowed.
    pub fn message(&self, f: &Facts) -> String {
        let mut facts = Map::new();
        let mut tell = |yes: bool, items: &[(&str, Value)]| {
            if yes {
                facts.extend(items.iter().map(|(k, v)| (k.to_string(), v.clone())));
            }
        };
        tell(self.see_locked, &[("locked", json!(f.locked))]);
        tell(self.see_idle, &[("idle", json!(f.idle))]);
        tell(self.see_user, &[("user", json!(f.user))]);
        tell(self.see_monitors, &[("monitors", json!(f.monitors))]);
        tell(self.see_full_screen, &[("full_screen", json!(f.full_screen))]);
        tell(self.see_volume, &[("volume", json!(f.volume)), ("muted", json!(f.muted))]);
        let load = [
            ("cpu", json!(f.cpu)),
            ("gpu", json!(f.gpu)),
            ("memory", json!(f.memory)),
            ("boot", json!(f.boot)),
            ("battery", json!(f.battery)),
            ("charging", json!(f.charging)),
            ("disks", json!(f.disks.iter().map(|(k, v)| (k.to_string(), *v)).collect::<BTreeMap<_, _>>())),
        ];
        tell(self.see_load, &load);
        let can = [
            ("lock", PcAction::Lock),
            ("sleep", PcAction::Sleep),
            ("shut_down", PcAction::ShutDown),
            ("hibernate", PcAction::Hibernate),
            ("restart", PcAction::Restart),
            ("sign_out", PcAction::SignOut),
            ("monitors", PcAction::Monitors(true)),
            ("volume", PcAction::Muted(true)),
        ];
        let mut can: Vec<&str> = can.into_iter().filter(|(_, a)| self.allows(*a)).map(|(n, _)| n).collect();
        if self.notify && self.speak {
            can.push("speak");
        }
        if self.notify {
            can.push("notify");
        }
        if self.force {
            can.push("force");
        }
        json!({"type": "pc", "facts": facts, "can": can}).to_string()
    }
}

/// The answer to a request; `error`: why not.
pub fn result(seq: i64, error: Option<&str>) -> String {
    match error {
        None => json!({"type": "pc_result", "seq": seq, "ok": true}),
        Some(e) => json!({"type": "pc_result", "seq": seq, "ok": false, "message": e}),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pc_has_tiles_of_its_own() {
        for id in OWN {
            let d = own_device(id, None).unwrap();
            assert_eq!(crate::core::glyph::known(d.icon.as_deref(), "x"), d.icon.as_deref().unwrap());
            assert!(is_own(id));
        }
        let f = Facts { volume: Some(40), muted: Some(false), ..Default::default() };
        assert_eq!(crate::core::tiles::level(&own_device("pc:volume", Some(&f)).unwrap()), Some((40, 0)));
        assert_eq!(own_action("pc:sleep", &Action::Press("run")), Some(PcAction::Sleep));
        assert_eq!(own_action("light.x", &Action::Press("run")), None);
    }

    fn told(s: &Shared, f: &Facts) -> Value {
        serde_json::from_str(&s.message(f)).unwrap()
    }

    #[test]
    fn only_what_is_allowed_is_told() {
        let f = Facts { locked: Some(false), user: Some("alex".into()), cpu: Some(12), disks: [('C', 412.0)].into(), ..Default::default() };
        let all = told(&Shared::default(), &f);
        assert_eq!((&all["facts"]["user"], &all["facts"]["disks"]["C"], &all["facts"]["idle"]), (&json!("alex"), &json!(412.0), &Value::Null));
        assert_eq!(all["can"], json!(["lock", "sleep", "shut_down", "monitors", "volume", "speak", "notify"]));
        let none = Shared {
            see_locked: false,
            see_idle: false,
            see_user: false,
            see_monitors: false,
            see_full_screen: false,
            see_load: false,
            see_volume: false,
            do_lock: false,
            do_power: false,
            do_monitors: false,
            do_volume: false,
            notify: false,
            ..Default::default()
        };
        assert_eq!(told(&none, &f), json!({"type": "pc", "facts": {}, "can": []}));
    }

    #[test]
    fn requests() {
        let read = |n: &str, d: Value| PcAction::read(n, &d);
        assert_eq!(read("shut_down", json!({})), Some(PcAction::ShutDown));
        assert_eq!(read("volume", json!({"level": 55})), Some(PcAction::Volume(55)));
        assert_eq!((read("volume", json!({"level": 101})), read("monitors", json!({})), read("run", json!({}))), (None, None, None));
        let s = Shared::default();
        assert!(s.allows(PcAction::ShutDown) && !s.allows(PcAction::Restart) && !s.allows(PcAction::SignOut));
        assert!(PcAction::Sleep.counts_down() && !PcAction::Lock.counts_down());
    }

    #[test]
    fn a_shutdown_with_a_warning() {
        let mut p = Plan::new(PcAction::ShutDown, &json!({"warn": 10}), 1000, 15);
        assert_eq!((p.at, p.warning, p.shows(1000)), (601_000, true, true));
        p.put_off();
        assert!(!p.shows(1000) && !p.shows(1_800_999) && p.shows(1_801_000));
        for other in [json!({}), json!({"warn": 9999}), json!({"warn": "x"})] {
            assert_eq!(Plan::new(PcAction::ShutDown, &other, 0, 60), Plan { action: PcAction::ShutDown, at: 60_000, span: 60_000, warning: false, force: None });
        }
        let now = Plan::new(PcAction::Restart, &json!({"warn": 0, "force": true}), 7, 60);
        assert_eq!((now.at, now.warning, now.force), (7, false, Some(true)));
        assert_eq!(Plan::new(PcAction::Sleep, &json!({}), 5, 0).at, 5);
        assert!(DELAYS.contains(&Shared::default().delay));
    }
}
