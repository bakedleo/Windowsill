//! What the app and the integration say to each other (custom_components/windowsill/connection.py).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Raised only when an old app and a new integration can no longer talk.
pub const PROTOCOL: u32 = 1;
pub const PAIR_PATH: &str = "/api/windowsill/pair";
pub const WS_PATH: &str = "/api/windowsill/ws";

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromHome {
    AuthOk {
        integration_version: String,
        home: String,
        pc_name: String,
    },
    AuthInvalid {
        reason: String,
        #[serde(default)]
        integration_version: Option<String>,
        #[serde(default)]
        protocol: Option<u32>,
    },
    Rooms {
        rooms: Vec<Room>,
        devices: HashMap<String, Device>,
    },
    State {
        id: String,
        device: Device,
    },
    Result {
        seq: u64,
        ok: bool,
        #[serde(default)]
        message: String,
    },
    Bye {
        reason: String,
    },
    /// From a newer integration.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct Room {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub devices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Device {
    pub kind: String,
    pub name: String,
    pub icon: Option<String>,
    pub available: bool,
    /// None: Home Assistant does not know.
    pub on: Option<bool>,
    pub can_dim: bool,
    pub can_color: bool,
    pub can_temp: bool,
    pub min_kelvin: Option<u32>,
    pub max_kelvin: Option<u32>,
    /// Percent.
    pub brightness: Option<u8>,
    /// "#rrggbb"
    pub color: Option<String>,
    /// Only while the light shows a colour temperature.
    pub kelvin: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Paired {
    pub key: String,
    pub home: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PairRefused {
    pub error: String,
    pub integration_version: Option<String>,
}

#[derive(Serialize)]
pub struct PairRequest<'a> {
    pub protocol: u32,
    pub app_version: &'a str,
    pub code: &'a str,
    pub pc_id: &'a str,
    pub name: &'a str,
}

pub fn auth(pc_id: &str, key: &str) -> String {
    json!({"type": "auth", "protocol": PROTOCOL, "app_version": crate::VERSION, "pc_id": pc_id, "key": key}).to_string()
}

/// What to do with a device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    On,
    Off,
    /// Percent, 1 to 100.
    Brightness(u8),
    /// 0xRRGGBB
    Color(u32),
    Kelvin(u32),
}

pub fn command(seq: u64, id: &str, action: Action) -> String {
    let (name, data) = match action {
        Action::On => ("turn_on", json!({})),
        Action::Off => ("turn_off", json!({})),
        Action::Brightness(p) => ("turn_on", json!({"brightness": p.clamp(1, 100)})),
        Action::Color(c) => ("turn_on", json!({"color": format!("#{c:06x}")})),
        Action::Kelvin(k) => ("turn_on", json!({"kelvin": k})),
    };
    json!({"type": "command", "seq": seq, "id": id, "action": name, "data": data}).to_string()
}

pub fn all_off(seq: u64, room: &str) -> String {
    json!({"type": "command", "seq": seq, "action": "all_off", "room": room}).to_string()
}

pub fn read(text: &str) -> Option<FromHome> {
    // a message of a known type with odd contents is no better than an unknown one
    match serde_json::from_str::<FromHome>(text) {
        Ok(m) => Some(m),
        Err(_) => serde_json::from_str::<Value>(text).ok().map(|_| FromHome::Unknown),
    }
}

/// The digits of a code as typed ("482 913"); None when it is not six digits.
pub fn clean_code(typed: &str) -> Option<String> {
    let c: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    (c.len() == 6 && c.bytes().all(|b| b.is_ascii_digit())).then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read() {
        let m = read(r##"{"type":"rooms","rooms":[{"id":"r","name":"Office","icon":null,"devices":["a"]}],
            "devices":{"a":{"kind":"light","name":"Desk","available":true,"on":true,"can_dim":true,"brightness":40,"color":"#ffb454","new_thing":[1]}}}"##);
        let Some(FromHome::Rooms { rooms, devices }) = m else { panic!("{m:?}") };
        assert_eq!((rooms[0].name.as_str(), devices["a"].brightness, devices["a"].on), ("Office", Some(40), Some(true)));
        assert_eq!(read(r#"{"type":"bye","reason":"removed"}"#), Some(FromHome::Bye { reason: "removed".into() }));
        assert_eq!(read(r#"{"type":"weather","x":1}"#), Some(FromHome::Unknown));
        assert_eq!(read(r#"{"type":"state","id":5}"#), Some(FromHome::Unknown));
        assert_eq!(read("nonsense"), None);
    }

    #[test]
    fn codes() {
        assert_eq!(clean_code(" 482 913 ").as_deref(), Some("482913"));
        assert_eq!(clean_code("482-913").as_deref(), Some("482913"));
        assert_eq!(clean_code("48291"), None);
        assert_eq!(clean_code("48291a"), None);
    }
}
