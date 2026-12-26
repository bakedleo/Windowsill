//! The background service: what it is called, what the app tells it, and what it answers. It keeps the PC in Home
//! Assistant while the app is not running, above all while nobody is signed in (src/service).

use crate::core::pc::{PcAction, Plan, Shared};
use crate::core::protocol::PROTOCOL;
use crate::core::settings::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt;

/// Raised when the service itself changes, and only then: replacing it needs an administrator, so the app offers
/// that only when the number of the one that is installed is lower. (A security fix in what it is made of counts too.)
pub const VERSION: u32 = 2;
pub const NAME: &str = "WindowsillService";
pub const EXE: &str = "windowsill-service.exe";
/// In Program Files.
pub const FOLDER: &str = "Windowsill Service";
pub const PIPE: &str = r"\\.\pipe\WindowsillService";
/// Its entry among the installed apps (below HKEY_LOCAL_MACHINE), which also says whose it is and which version.
pub const ENTRY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\WindowsillService";
/// What may be done through its pipe: read and write, but not make another pipe of that name.
pub const PIPE_RIGHTS: u32 = 0x12019b;
/// What it says of itself until it is connected.
pub const CONNECTING: &str = "Connecting";
/// No message is longer.
pub const LONGEST: usize = 32 * 1024;

/// How turning it on or off ended: exit codes of the program.
pub const DONE: i32 = 0;
pub const REFUSED: i32 = 1223;
pub const NOT_GENUINE: i32 = -10;
pub const OTHER_OWNER: i32 = -11;
pub const DID_NOT_START: i32 = -12;

/// The exit code in words.
pub fn explain(code: i32) -> String {
    match code {
        REFUSED => "Windows was not given the approval, so nothing has changed".into(),
        NOT_GENUINE => "The file of the service is not the one that came with Windowsill. Install Windowsill again".into(),
        OTHER_OWNER => "Another Windows account on this PC has set it up".into(),
        DID_NOT_START => "It was installed, but Windows could not start it".into(),
        c => format!("Windows did not take that (error {c})"),
    }
}

/// All that the app tells it. No names of programs, no paths, no commands.
#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub address: String,
    pub pc_id: String,
    pub key: String,
    pub certificates: BTreeMap<String, String>,
    /// What is allowed under Settings > This PC.
    pub see_load: bool,
    pub do_power: bool,
    pub do_restart: bool,
    pub force: bool,
    pub delay: u32,
}

/// (the key stays out of the log)
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Config({}, load {}, power {}, restart {}, force {}, {} s)", self.address, self.see_load, self.do_power, self.do_restart, self.force, self.delay)
    }
}

impl Config {
    pub fn new(c: &Connection, key: String, pc: &Shared) -> Config {
        Config {
            address: c.address.clone(),
            pc_id: c.pc_id.clone(),
            key,
            certificates: c.certificates.clone(),
            see_load: pc.see_load,
            do_power: pc.do_power,
            do_restart: pc.do_restart,
            force: pc.force,
            delay: pc.delay,
        }
    }

    pub fn is_good(&self) -> bool {
        let hex = |s: &str, len| s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit());
        crate::core::address::parse(&self.address).is_some()
            && hex(&self.pc_id, 32)
            && (1..=200).contains(&self.key.len())
            && self.certificates.len() <= 20
            && self.certificates.values().all(|c| hex(c, 64))
            && self.delay <= 3600
    }

    /// The same as settings of the app, with everything off that the service does not do.
    pub fn shared(&self) -> Shared {
        Shared {
            see_locked: false,
            see_idle: false,
            see_user: false,
            see_monitors: false,
            see_full_screen: false,
            see_load: self.see_load,
            see_volume: false,
            see_program: false,
            see_media: false,
            do_lock: false,
            do_power: self.do_power,
            do_restart: self.do_restart,
            do_sign_out: false,
            do_monitors: false,
            do_volume: false,
            do_sound: false,
            do_media: false,
            do_picture: false,
            do_camera: false,
            wake: false,
            notify: false,
            speak: false,
            force: self.force,
            delay: self.delay,
        }
    }
}

/// From the app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Order {
    Status,
    Set {
        config: Config,
    },
    /// This PC is no longer paired.
    Forget,
}

/// To the app.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    pub ok: bool,
    pub version: u32,
    /// Whether it has been told where Home Assistant is.
    pub set: bool,
    /// Whether it is connected to Home Assistant, and how that stands in words.
    pub connected: bool,
    pub state: String,
}

/// How it says hello to Home Assistant. (An integration that does not know the service does not answer to that. As
/// the app it would throw the real one out.)
pub fn auth(pc_id: &str, key: &str) -> String {
    json!({"type": "auth_service", "protocol": PROTOCOL, "app_version": crate::VERSION, "service_version": VERSION, "pc_id": pc_id, "key": key}).to_string()
}

/// What Home Assistant asks for, if the PC allows it. While nobody is signed in it happens at once: there is nobody
/// to read a warning.
pub fn plan(shared: &Shared, action: &str, data: &Value, signed_in: bool, now: u64) -> Result<Plan, &'static str> {
    let Some(a) = PcAction::read(action, data).filter(|a| matches!(a, PcAction::ShutDown | PcAction::Restart | PcAction::Sleep | PcAction::Hibernate)) else {
        return Err("Nobody is signed in, or Windowsill is not running there");
    };
    if !shared.allows(a) {
        return Err("This PC does not allow that");
    }
    let force = data.get("force").and_then(Value::as_bool);
    if force == Some(true) && !shared.force {
        return Err("This PC does not allow a shutdown despite unsaved work");
    }
    let mut plan = Plan::new(a, data, now, shared.delay);
    if !signed_in {
        (plan.at, plan.span, plan.warning) = (now, 0, false);
    }
    plan.force = Some(force.unwrap_or(true) && shared.force);
    Ok(plan)
}

/// Whether this is the text form of a user's id, so that it can stand in a list of rights.
pub fn is_sid(s: &str) -> bool {
    s.len() < 190 && s.strip_prefix("S-1-").is_some_and(|r| r.split('-').count() >= 2 && r.split('-').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::pc::Facts;

    fn config() -> Config {
        let c = Connection { address: "http://ha:8123".into(), pc_id: "0123456789abcdef0123456789abcdef".into(), ..Default::default() };
        Config::new(&c, "secret".into(), &Shared::default())
    }

    #[test]
    fn orders() {
        let o = Order::Set { config: config() };
        let text = serde_json::to_string(&o).unwrap();
        assert_eq!(serde_json::from_str::<Order>(&text).unwrap(), o);
        assert!(!format!("{o:?}").contains("secret"));
        // from another version of the app
        let other = r#"{"do":"set","more":1,"config":{"address":"http://ha:8123","new":true}}"#;
        assert!(matches!(serde_json::from_str::<Order>(other), Ok(Order::Set { config }) if !config.do_power && !config.is_good()));
        assert!(serde_json::from_str::<Order>(r#"{"do":"run","program":"x"}"#).is_err());
        assert!(config().is_good());
        for bad in [
            Config { pc_id: "x".into(), ..config() },
            Config { key: String::new(), ..config() },
            Config { address: "ftp://x".into(), ..config() },
            Config { delay: 99999, ..config() },
        ] {
            assert!(!bad.is_good());
        }
    }

    #[test]
    fn it_tells_only_what_it_knows() {
        let facts = Facts { cpu: Some(4), user: Some("alex".into()), ..Default::default() };
        let told: Value = serde_json::from_str(&config().shared().message(&facts, None)).unwrap();
        let mut keys: Vec<_> = told["facts"].as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["battery", "boot", "charging", "countdown", "cpu", "disks", "gpu", "memory"]);
        assert_eq!(told["can"], json!(["sleep", "shut_down", "cancel"]));
        let nothing = Config { see_load: false, do_power: false, ..config() };
        assert_eq!(serde_json::from_str::<Value>(&nothing.shared().message(&facts, None)).unwrap(), json!({"type": "pc", "facts": {}, "can": []}));
    }

    #[test]
    fn when_it_happens() {
        let s = config().shared();
        let ask = |s: &Shared, a: &str, d: Value, signed_in| plan(s, a, &d, signed_in, 1000);
        let p = ask(&s, "shut_down", json!({"warn": 10, "force": false}), false).unwrap();
        assert_eq!((p.action, p.at, p.span, p.warning, p.force), (PcAction::ShutDown, 1000, 0, false, Some(false)));
        assert_eq!(ask(&s, "shut_down", json!({"warn": 10}), true).unwrap().at, 601_000);
        assert_eq!(ask(&s, "sleep", json!({}), true).unwrap().at, 61_000);
        // not allowed at this PC, or nothing for the service whatever is allowed
        assert!(ask(&s, "restart", json!({}), false).is_err());
        assert!(ask(&s, "shut_down", json!({"force": true}), false).is_err());
        let all = Shared { do_sign_out: true, do_restart: true, force: true, ..Shared::default() };
        for a in ["lock", "sign_out", "monitors", "volume", "run"] {
            assert!(ask(&all, a, json!({"on": true, "level": 5}), true).is_err());
        }
        assert_eq!(ask(&all, "restart", json!({}), false).unwrap().force, Some(true));
    }

    #[test]
    fn ids_of_users() {
        assert!(is_sid("S-1-5-21-1-2-3-1001"));
        for bad in ["", "S-1-5", "S-1-", "WD", "S-1-5-21)(A;;GA;;;WD", "S-1-5--1", "S-1-5-x"] {
            assert!(!is_sid(bad), "{bad}");
        }
    }
}
