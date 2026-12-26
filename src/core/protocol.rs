//! What the app and the integration say to each other (custom_components/windowsill/connection.py).

use crate::core::chat::News;
use crate::core::timers::Told;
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
    /// The cover of what a media player plays, as asked for; `picture` is its mark (see Device).
    Picture {
        id: String,
        picture: String,
        /// Base64.
        data: String,
    },
    /// Nothing more comes of what a camera sees: it was stopped, or there is no picture.
    WatchOver {
        seq: u32,
    },
    /// The last day of a sensor, as asked for.
    History {
        id: String,
        /// Seconds ago, and the number; the oldest first. None: Home Assistant keeps no history.
        points: Option<Vec<(i64, Option<f64>)>>,
    },
    /// What a weather service expects, as asked for. Empty: it tells nothing.
    Forecast {
        id: String,
        hours: Vec<Hour>,
        days: Vec<Weekday>,
    },
    /// Something for this PC to do.
    PcCommand {
        seq: i64,
        action: String,
        #[serde(default)]
        data: Value,
    },
    /// Whether this PC may use the assistant, and whether that understands speech.
    Assist {
        on: bool,
        voice: bool,
        /// It has a voice of its own.
        #[serde(default)]
        speaks: bool,
    },
    AssistEvent(News),
    /// All timers of this PC. `run` changes when Home Assistant starts anew; `done`: those that just ended.
    Timers {
        run: String,
        timers: Vec<Told>,
        #[serde(default)]
        done: Vec<String>,
    },
    /// From a newer integration.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Hour {
    /// Seconds since 1970.
    pub at: i64,
    /// Home Assistant's own name: "sunny", "partlycloudy", ...
    pub sky: String,
    pub temp: Option<f64>,
    /// Percent: how likely it is.
    pub rain: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Weekday {
    /// "2026-12-25"
    pub day: String,
    pub sky: String,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub rain: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct Room {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub devices: Vec<String>,
}

/// One of a few to choose from: a heating mode, a source, a fan's preset.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct Mode {
    pub id: String,
    pub name: String,
}

/// What Home Assistant tells about a device (custom_components/windowsill/kinds.py). Which of it there is
/// depends on the kind.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Device {
    pub kind: String,
    pub name: String,
    pub icon: Option<String>,
    pub available: bool,
    /// What sort of its kind it is, such as "temperature".
    pub class: Option<String>,
    /// Only for what "All off" turns off. None: Home Assistant does not know.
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
    /// What else it can do: "open", "pause", "level", ...
    pub can: Vec<String>,
    /// Home Assistant's own name of the state ("closed"), and the word for it.
    pub state: Option<String>,
    pub text: Option<String>,
    pub unit: Option<String>,
    /// Percent: a fan's speed, a cover's position, a volume.
    pub level: Option<u8>,
    /// How many speeds a fan has.
    pub steps: Option<u32>,
    pub current: Option<f64>,
    /// Outside, from a weather service: percent, and how fast.
    pub humidity: Option<f64>,
    pub wind: Option<f64>,
    pub wind_unit: Option<String>,
    pub target: Option<f64>,
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub modes: Vec<Mode>,
    pub mode: Option<String>,
    /// How the fan of a thermostat runs, and its presets, from version 0.20 of the integration on.
    pub fans: Vec<Mode>,
    pub fan: Option<String>,
    pub presets: Vec<Mode>,
    pub preset: Option<String>,
    /// What a thermostat is doing at the moment, such as "heating" or "idle".
    pub action: Option<String>,
    pub muted: Option<bool>,
    /// What plays.
    pub title: Option<String>,
    /// The same in two parts, from version 0.13 of the integration on.
    pub song: Option<String>,
    pub by: Option<String>,
    /// Seconds: how long it is, where it was, and how long ago that was.
    pub length: Option<u32>,
    pub position: Option<u32>,
    pub position_age: f64,
    /// Seconds: how long it has been open, unlocked or on already. From version 0.13 of the integration on.
    pub age: Option<f64>,
    /// When this was heard, on this PC's own clock.
    #[serde(skip)]
    pub heard: u64,
    /// Speakers that can play with this one, and those that do.
    pub mates: Vec<String>,
    pub group: Vec<String>,
    /// Changes with the cover; there is none without it.
    pub picture: Option<String>,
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
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    On,
    Off,
    /// Percent, 1 to 100.
    Brightness(u8),
    /// 0xRRGGBB
    Color(u32),
    Kelvin(u32),
    /// Percent, 0 to 100.
    Level(u8),
    Mode(String),
    /// The same for the fan and the presets of a thermostat.
    Fan(String),
    Preset(String),
    /// A temperature, a humidity, a number.
    Target(f64),
    Mute(bool),
    /// Another speaker plays along, or no longer.
    Group(String, bool),
    /// What needs nothing else said: "open", "lock", "next", "run", ...
    Press(&'static str),
}

pub fn command(seq: u64, id: &str, action: &Action) -> String {
    let (name, data) = match action {
        Action::On => ("turn_on", json!({})),
        Action::Off => ("turn_off", json!({})),
        Action::Brightness(p) => ("turn_on", json!({"brightness": (*p).clamp(1, 100)})),
        Action::Color(c) => ("turn_on", json!({"color": format!("#{c:06x}")})),
        Action::Kelvin(k) => ("turn_on", json!({"kelvin": k})),
        Action::Level(p) => ("set_level", json!({"level": (*p).min(100)})),
        Action::Mode(m) => ("set_mode", json!({"mode": m})),
        Action::Fan(m) => ("set_fan", json!({"mode": m})),
        Action::Preset(m) => ("set_preset", json!({"mode": m})),
        Action::Target(t) => ("set_target", json!({"target": t})),
        Action::Mute(on) => ("mute", json!({"on": on})),
        Action::Group(with, on) => ("group", json!({"with": with, "on": on})),
        Action::Press(name) => (*name, json!({})),
    };
    json!({"type": "command", "seq": seq, "id": id, "action": name, "data": data}).to_string()
}

pub fn all_off(seq: u64, room: &str) -> String {
    json!({"type": "command", "seq": seq, "action": "all_off", "room": room}).to_string()
}

/// Asks for the cover of a media player.
pub fn picture(id: &str) -> String {
    json!({"type": "picture", "id": id}).to_string()
}

/// The mark of a picture of a camera.
pub const CAMERA: &str = "camera";

/// Asks for what a camera sees, for as long as it is looked at (custom_components/windowsill/video.py). Without
/// `video` it is one picture after the other.
pub fn watch(seq: u32, id: &str, video: bool) -> String {
    json!({"type": "watch", "seq": seq, "id": id, "video": video}).to_string()
}

pub fn watch_stop(seq: u32) -> String {
    json!({"type": "watch", "seq": seq, "stop": true}).to_string()
}

/// Puts the pieces of what a camera sees together again. Each begins with its kind and the number of the watch.
/// Those of one message come one after the other; one that breaks off is not finished later.
#[derive(Default)]
pub struct Pieces(u32, Vec<u8>);

const MORE: u8 = 0x80;
/// A single message is never that large.
const MOST: usize = 40_000_000;

impl Pieces {
    /// Returns a message once all of it is there: the number, the kind, and what it holds.
    pub fn add(&mut self, piece: &[u8]) -> Option<(u32, u8, Vec<u8>)> {
        let (head, data) = piece.split_at_checked(5)?;
        let seq = u32::from_le_bytes(head[1..5].try_into().ok()?);
        if self.0 != seq || self.1.len() > MOST {
            self.1.clear();
        }
        self.0 = seq;
        self.1.extend_from_slice(data);
        (head[0] & MORE == 0).then(|| (seq, head[0], std::mem::take(&mut self.1)))
    }
}

/// Asks for the forecast of a weather service.
pub fn forecast(id: &str) -> String {
    json!({"type": "forecast", "id": id}).to_string()
}

/// Asks for the last day of a sensor.
pub fn history(id: &str) -> String {
    json!({"type": "history", "id": id}).to_string()
}

/// Asks whether there is an assistant.
/// Kinds of binary messages beside the video: the sound of a text, and its end (1: it is all there).
pub const SOUND: u8 = 4;
pub const SAID: u8 = 5;
/// As the integration takes it.
const LONGEST: usize = 2000;

/// Asks for the sound of a text. None: it is too long.
pub fn speak(seq: u32, text: &str) -> Option<String> {
    (text.chars().count() <= LONGEST).then(|| json!({"type": "speak", "seq": seq, "text": text}).to_string())
}

pub fn speak_stop(seq: u32) -> String {
    json!({"type": "speak", "seq": seq, "stop": true}).to_string()
}

pub fn assist() -> String {
    json!({"type": "assist"}).to_string()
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
        let m = read(
            r##"{"type":"rooms","rooms":[{"id":"r","name":"Office","icon":null,"devices":["a"]}],
            "devices":{"a":{"kind":"light","name":"Desk","available":true,"on":true,"can_dim":true,"brightness":40,"color":"#ffb454","new_thing":[1]}}}"##,
        );
        let Some(FromHome::Rooms { rooms, devices }) = m else { panic!("{m:?}") };
        assert_eq!((rooms[0].name.as_str(), devices["a"].brightness, devices["a"].on), ("Office", Some(40), Some(true)));
        assert_eq!(read(r#"{"type":"bye","reason":"removed"}"#), Some(FromHome::Bye { reason: "removed".into() }));
        let day = read(r#"{"type":"history","id":"a","points":[[86400,20.5],[60,null],[5,21]]}"#);
        assert_eq!(day, Some(FromHome::History { id: "a".into(), points: Some(vec![(86400, Some(20.5)), (60, None), (5, Some(21.0))]) }));
        assert_eq!(read(r#"{"type":"history","id":"a","points":null}"#), Some(FromHome::History { id: "a".into(), points: None }));
        let m = read(
            r#"{"type":"forecast","id":"w","hours":[{"at":5,"sky":"sunny","temp":33,"rain":null}],"days":[{"day":"2026-12-25","sky":"rainy","high":null,"low":20.5,"rain":40}]}"#,
        );
        let Some(FromHome::Forecast { hours, days, .. }) = m else { panic!("{m:?}") };
        assert_eq!((hours[0].temp, days[0].high, days[0].rain), (Some(33.0), None, Some(40.0)));
        assert_eq!(read(r#"{"type":"weather","x":1}"#), Some(FromHome::Unknown));
        assert_eq!(read(r#"{"type":"state","id":5}"#), Some(FromHome::Unknown));
        assert_eq!(read("nonsense"), None);
    }

    #[test]
    fn commands_are_what_the_integration_knows() {
        let say = |a: Action| serde_json::from_str::<Value>(&command(7, "x", &a)).unwrap();
        assert_eq!(say(Action::Press("unlock")), json!({"type": "command", "seq": 7, "id": "x", "action": "unlock", "data": {}}));
        assert_eq!(say(Action::Color(0x00b7d6))["data"], json!({"color": "#00b7d6"}));
    }

    #[test]
    fn pieces_become_messages() {
        let mut p = Pieces::default();
        assert_eq!(p.add(&[0x82, 7, 0, 0, 0, 1, 2]), None);
        assert_eq!(p.add(&[2, 7, 0, 0, 0, 3]), Some((7, 2, vec![1, 2, 3])));
        assert_eq!(p.add(&[2, 7]), None);
        assert_eq!(p.add(&[]), None);
        // (the camera was looked at no longer in the middle of it)
        p.add(&[0x82, 7, 0, 0, 0, 1]);
        assert_eq!(p.add(&[3, 8, 0, 0, 0, 9]), Some((8, 3, vec![9])));
    }

    #[test]
    fn codes() {
        assert_eq!(clean_code(" 482 913 ").as_deref(), Some("482913"));
        assert_eq!(clean_code("482-913").as_deref(), Some("482913"));
        assert_eq!(clean_code("48291"), None);
        assert_eq!(clean_code("48291a"), None);
    }
}
