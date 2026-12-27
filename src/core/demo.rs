//! A made-up home for `windowsill.exe --demo`: some rooms, and devices that do what they are told.

use crate::core::button::Step;
use crate::core::chat::News;
use crate::core::home::apply;
use crate::core::protocol::{Action, Device, FromHome, Hour, Mode, Room, Tilt, Weekday};
use crate::core::settings::{Door, Settings};
use crate::core::tiles::{first_size, Layout, Page, Size, Tile};
use crate::core::timers::Told;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Instant;

pub const HOME: &str = "Demo home";

pub struct Demo {
    rooms: Vec<Room>,
    devices: HashMap<String, Device>,
    timers: u32,
    /// Since when the song plays from where it was.
    since: Instant,
}

const SONGS: [&str; 3] = ["The Quiet Lakes - Slow Morning", "Ada Finch - Paper Boats", "Northern Porch - Late Train"];

fn s(x: &str) -> Option<String> {
    Some(x.into())
}

fn all(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn modes(list: &[(&str, &str)]) -> Vec<Mode> {
    list.iter().map(|(id, name)| Mode { id: id.to_string(), name: name.to_string() }).collect()
}

fn house() -> Vec<(&'static str, &'static str, Vec<(&'static str, Device)>)> {
    let d = |kind: &str, name: &str| Device { kind: kind.into(), name: name.into(), available: true, ..Default::default() };
    let light = |name: &str, on: bool, level: u8| Device { on: Some(on), can_dim: true, brightness: on.then_some(level), ..d("light", name) };
    let sensor = |name: &str, class: &str, icon: &str, text: &str, unit: &str| Device { class: s(class), icon: s(icon), text: s(text), unit: s(unit), ..d("sensor", name) };
    let speaker = |name: &str, level: u8| Device {
        on: Some(false),
        state: s("idle"),
        text: s("Idle"),
        level: Some(level),
        can: all(&["play", "pause", "level"]),
        mates: vec!["media_player.speaker".into()],
        ..d("media_player", name)
    };
    let plays = |d: Device, song: usize, state: &str| {
        let (by, title) = SONGS[song].split_once(" - ").unwrap_or_default();
        Device {
            state: s(state),
            on: Some(state == "playing"),
            title: s(SONGS[song]),
            song: s(title),
            by: s(by),
            length: Some(188),
            position: Some(31),
            picture: s(SONGS[song]),
            ..d
        }
    };
    vec![
        (
            "Living room",
            "mdi:sofa",
            vec![
                ("light.ceiling", Device { can_temp: true, min_kelvin: Some(2200), max_kelvin: Some(6500), kelvin: Some(2700), ..light("Ceiling light", true, 70) }),
                ("light.floor_lamp", Device { icon: s("mdi:floor-lamp"), can_color: true, color: s("#a06bff"), ..light("Floor lamp", true, 45) }),
                (
                    "media_player.speaker",
                    Device {
                        on: Some(true),
                        state: s("playing"),
                        text: s("Playing"),
                        title: s(SONGS[0]),
                        song: s(SONGS[0].split(" - ").nth(1).unwrap_or("")),
                        by: s(SONGS[0].split(" - ").next().unwrap_or("")),
                        length: Some(214),
                        position: Some(62),
                        mates: vec!["media_player.kitchen".into(), "media_player.patio".into(), "media_player.bedroom".into()],
                        group: vec!["media_player.kitchen".into()],
                        level: Some(35),
                        muted: Some(false),
                        can: all(&["play", "pause", "next", "previous", "level", "mute", "turn_on", "turn_off"]),
                        picture: s(SONGS[0]),
                        ..d("media_player", "Living room speaker")
                    },
                ),
                ("media_player.kitchen", speaker("Kitchen speaker", 24)),
                ("media_player.patio", plays(speaker("Patio speaker", 20), 1, "paused")),
                ("media_player.bedroom", plays(speaker("Bedroom speaker", 15), 2, "playing")),
                (
                    "climate.thermostat",
                    Device {
                        state: s("heat"),
                        text: s("Heating"),
                        action: s("heating"),
                        unit: s("°F"),
                        current: Some(68.0),
                        target: Some(70.0),
                        min: Some(45.0),
                        max: Some(90.0),
                        step: Some(1.0),
                        modes: modes(&[("cool", "Cool"), ("heat", "Heat"), ("off", "Off")]),
                        mode: s("heat"),
                        fans: modes(&[("auto", "Auto"), ("on", "On")]),
                        fan: s("auto"),
                        presets: modes(&[("none", "None"), ("eco", "Eco"), ("away", "Away")]),
                        preset: s("none"),
                        ..d("climate", "Thermostat")
                    },
                ),
                ("cover.blinds", Device { state: s("open"), level: Some(100), can: all(&["open", "close", "stop", "level"]), ..d("cover", "Blinds") }),
                (
                    "cover.shutter",
                    Device {
                        state: s("open"),
                        level: Some(100),
                        tilt: Some(Tilt { open: 100, closed: vec![0], now: Some(50), set: true, only: false }),
                        can: all(&["open", "close", "stop", "level"]),
                        ..d("cover", "Patio shutter")
                    },
                ),
                (
                    "select.scenes",
                    Device {
                        icon: s("mdi:palette"),
                        modes: modes(&[("morning", "Morning"), ("bright", "Bright"), ("dinner", "Dinner"), ("relax", "Relax"), ("movie", "Movie"), ("night", "Night")]),
                        mode: s("relax"),
                        ..d("select", "Living Room Scene")
                    },
                ),
                ("scene.movie", Device { icon: s("mdi:movie-open"), ..d("scene", "Movie night") }),
            ],
        ),
        (
            "Kitchen",
            "mdi:silverware-fork-knife",
            vec![
                ("light.counter", light("Counter lights", false, 0)),
                ("switch.coffee", Device { on: Some(false), icon: s("mdi:coffee-maker"), ..d("switch", "Coffee maker") }),
                ("sensor.kitchen_temperature", sensor("Kitchen Temperature", "temperature", "mdi:thermometer", "71.4", "°F")),
                (
                    "input_number.timer",
                    Device {
                        icon: s("mdi:timer-outline"),
                        target: Some(25.0),
                        min: Some(0.0),
                        max: Some(60.0),
                        step: Some(5.0),
                        unit: s("min"),
                        ..d("input_number", "Oven Timer")
                    },
                ),
                ("sensor.kitchen_humidity", sensor("Kitchen Humidity", "humidity", "mdi:water-percent", "43", "%")),
            ],
        ),
        (
            "Bedroom",
            "mdi:bed",
            vec![
                (
                    "cover.office_blinds",
                    Device {
                        state: s("closed"),
                        level: Some(0),
                        tilt: Some(Tilt { open: 50, closed: vec![0, 100], now: Some(0), set: true, only: true }),
                        can: all(&["open", "close", "stop", "level"]),
                        ..d("cover", "Office Blinds")
                    },
                ),
                ("light.bedside", Device { icon: s("mdi:lamp"), ..light("Bedside lamp", false, 0) }),
                ("fan.ceiling", Device { on: Some(true), icon: s("mdi:ceiling-fan"), level: Some(66), steps: Some(3), can: all(&["level"]), ..d("fan", "Ceiling fan") }),
                (
                    "humidifier.bedroom",
                    Device {
                        on: Some(true),
                        current: Some(42.0),
                        target: Some(45.0),
                        min: Some(30.0),
                        max: Some(70.0),
                        step: Some(5.0),
                        modes: modes(&[("normal", "Normal"), ("sleep", "Sleep")]),
                        mode: s("normal"),
                        ..d("humidifier", "Humidifier")
                    },
                ),
                ("binary_sensor.window", Device { class: s("window"), state: s("off"), ..d("binary_sensor", "Bedroom window") }),
            ],
        ),
        (
            "Entrance",
            "mdi:door",
            vec![
                ("lock.front_door", Device { state: s("locked"), ..d("lock", "Front door") }),
                ("cover.garage", Device { class: s("garage"), state: s("closed"), can: all(&["open", "close", "stop"]), ..d("cover", "Garage door") }),
                ("light.porch", Device { icon: s("mdi:coach-lamp"), ..light("Porch light", false, 0) }),
                ("camera.front_door", Device { state: s("idle"), ..d("camera", "Front door camera") }),
                ("camera.driveway", Device { state: s("idle"), ..d("camera", "Driveway camera") }),
                ("camera.garden", Device { state: s("idle"), ..d("camera", "Garden camera") }),
                ("camera.garage", Device { state: s("idle"), ..d("camera", "Garage camera") }),
                ("binary_sensor.doorbell", Device { icon: s("mdi:doorbell"), state: s("off"), ..d("binary_sensor", "Doorbell") }),
                ("vacuum.robot", Device { state: s("docked"), can: all(&["start", "pause", "stop", "dock"]), ..d("vacuum", "Vacuum") }),
                (
                    "weather.home",
                    Device {
                        icon: s("mdi:weather-partly-cloudy"),
                        state: s("partlycloudy"),
                        text: s("Partly cloudy"),
                        current: Some(34.0),
                        unit: s("°F"),
                        humidity: Some(53.0),
                        wind: Some(16.1),
                        wind_unit: s("mph"),
                        ..d("weather", "Weather")
                    },
                ),
                ("script.good_night", Device { icon: s("mdi:weather-night"), ..d("script", "Good night") }),
            ],
        ),
    ]
}

/// What Home Assistant adds to a state: the word for it, and an icon.
fn dress(d: &mut Device) {
    let state = d.state.as_deref().unwrap_or("");
    let (text, icon) = match (d.kind.as_str(), state) {
        ("lock", "unlocked") => ("Unlocked", Some("mdi:lock-open-variant")),
        ("lock", _) => ("Locked", Some("mdi:lock")),
        ("cover", "open") => ("Open", Some(if d.class.is_some() { "mdi:garage-open" } else { "mdi:blinds-open" })),
        ("cover", _) => ("Closed", Some(if d.class.is_some() { "mdi:garage" } else { "mdi:blinds" })),
        ("binary_sensor", on) if d.class.is_none() => (if on == "on" { "On" } else { "Off" }, None),
        ("binary_sensor", "on") => ("Open", Some("mdi:window-open-variant")),
        ("binary_sensor", _) => ("Closed", Some("mdi:window-closed-variant")),
        ("vacuum", "cleaning") => ("Cleaning", None),
        ("vacuum", "paused") => ("Paused", None),
        ("vacuum", _) => ("Docked", None),
        ("media_player", "playing") => ("Playing", None),
        ("media_player", "paused") => ("Paused", None),
        ("media_player", "off") => ("Off", None),
        ("media_player", _) => ("Idle", None),
        ("climate", _) => {
            let (t, now) = (d.target.unwrap_or(0.0), d.current.unwrap_or(0.0));
            let (action, text) = match state {
                "heat" if t > now => ("heating", "Heating"),
                "cool" if t < now => ("cooling", "Cooling"),
                "off" => ("off", "Off"),
                _ => ("idle", "Idle"),
            };
            d.action = s(action);
            (text, None)
        }
        _ => return,
    };
    d.text = s(text);
    if icon.is_some() {
        d.icon = icon.map(Into::into);
    }
}

/// A day that ends with `now`: cooler at night, and a small wave on top.
fn made_up_day(now: f64) -> Vec<(i64, Option<f64>)> {
    let wave = |ago: i64| {
        let t = ago as f64 / 86_400.0 * std::f64::consts::TAU;
        3.0 * (t.cos() - 1.0) + 0.9 * (t * 7.0).sin() + 0.5 * (t * 17.0).sin()
    };
    (0..=144).rev().map(|i| i * 600).map(|ago| (ago, Some(((now + wave(ago)) * 10.0).round() / 10.0))).collect()
}

fn read(name: &str, data: &Value) -> Option<Action> {
    let whole = |k: &str| data[k].as_u64().map(|v| v.min(100) as u8);
    Some(match name {
        "turn_on" => match (whole("brightness"), data["color"].as_str(), data["kelvin"].as_u64()) {
            (Some(b), ..) => Action::Brightness(b),
            (_, Some(c), _) => Action::Color(u32::from_str_radix(c.trim_start_matches('#'), 16).ok()?),
            (.., Some(k)) => Action::Kelvin(k as u32),
            _ => Action::On,
        },
        "turn_off" => Action::Off,
        "set_level" => Action::Level(whole("level")?),
        "set_tilt" => Action::Tilt(whole("level")?),
        "set_mode" => Action::Mode(data["mode"].as_str()?.into()),
        "set_fan" => Action::Fan(data["mode"].as_str()?.into()),
        "set_preset" => Action::Preset(data["mode"].as_str()?.into()),
        "set_target" => Action::Target(data["target"].as_f64()?),
        "mute" => Action::Mute(data["on"].as_bool()?),
        "group" => Action::Group(data["with"].as_str()?.into(), data["on"].as_bool()?),
        _ => return None,
    })
}

impl Default for Demo {
    fn default() -> Self {
        let mut home = Demo { rooms: vec![], devices: HashMap::new(), timers: 0, since: Instant::now() };
        for (name, icon, devices) in house() {
            home.rooms.push(Room { id: name.into(), name: name.into(), icon: s(icon), devices: devices.iter().map(|d| d.0.to_string()).collect() });
            for (id, mut d) in devices {
                dress(&mut d);
                home.devices.insert(id.into(), d);
            }
        }
        // (one that is not shared with this PC, but the assistant reaches it)
        let cabinet = Device {
            kind: "light".into(),
            name: "Office Cabinet".into(),
            room: s("Office"),
            available: true,
            on: Some(true),
            can_dim: true,
            brightness: Some(60),
            ..Default::default()
        };
        home.devices.insert("light.cabinet".into(), cabinet);
        // (test hook: a large home, this many times the usual one)
        let times = std::env::var("WINDOWSILL_TIMES").ok().and_then(|n| n.parse().ok()).unwrap_or(1);
        for n in 2..=times {
            for (name, icon, devices) in house() {
                let ids: Vec<String> = devices.iter().map(|d| format!("{}_{n}", d.0)).collect();
                for (id, (_, mut d)) in ids.iter().zip(devices) {
                    dress(&mut d);
                    d.name = format!("{} {n}", d.name);
                    home.devices.insert(id.clone(), d);
                }
                let name = format!("{name} {n}");
                home.rooms.push(Room { id: name.clone(), name, icon: s(icon), devices: ids });
            }
        }
        home
    }
}

impl Demo {
    pub fn everything(&self) -> FromHome {
        FromHome::Rooms { rooms: self.rooms.clone(), devices: self.devices.iter().filter(|(_, d)| d.room.is_none()).map(|(id, d)| (id.clone(), d.clone())).collect() }
    }

    fn change(&mut self, id: &str, name: &str, data: &Value) -> Option<FromHome> {
        let d = self.devices.get_mut(id)?;
        if d.length.is_some() && matches!(name, "play" | "pause" | "next" | "previous") {
            let gone = if d.state.as_deref() == Some("playing") { self.since.elapsed().as_secs() as u32 } else { 0 };
            d.position = d.position.map(|p| (p + gone).min(214));
            self.since = Instant::now();
        }
        let state = |d: &mut Device, to: &str| d.state = s(to);
        match name {
            "open" | "close" if d.only_tilt().is_some() => {
                let tilt = d.tilt.clone().unwrap_or_default();
                let to = if name == "open" { tilt.open } else { tilt.nearest_closed(d.level.unwrap_or(0)) };
                apply(&Action::Level(to), d);
            }
            "open" => (state(d, "open"), d.level = d.level.map(|_| 100)).0,
            "close" => (state(d, "closed"), d.level = d.level.map(|_| 0)).0,
            "lock" => state(d, "locked"),
            "unlock" => state(d, "unlocked"),
            "start" => state(d, "cleaning"),
            "pause" if d.kind == "vacuum" => state(d, "paused"),
            "stop" | "dock" if d.kind == "vacuum" => state(d, "docked"),
            "play" => apply(&Action::Press("play"), d),
            "pause" => apply(&Action::Press("pause"), d),
            "next" | "previous" => {
                let now = SONGS.iter().position(|t| d.title.as_deref() == Some(*t)).unwrap_or(0);
                let step = if name == "next" { 1 } else { SONGS.len() - 1 };
                let title = SONGS[(now + step) % SONGS.len()];
                d.title = s(title);
                (d.by, d.song) = title.split_once(" - ").map_or((None, s(title)), |(by, song)| (s(by), s(song)));
                (d.position, d.picture) = (Some(0), s(title));
            }
            _ => {
                let action = read(name, data)?;
                if let Action::Group(with, on) = &action {
                    let (with, on) = (with.clone(), *on);
                    apply(&action, d);
                    d.position_age = self.since.elapsed().as_secs_f64();
                    let led = d.clone();
                    let other = self.devices.get_mut(&with)?;
                    apply(&Action::Group(id.into(), on), other);
                    if on {
                        *other =
                            Device { name: other.name.clone(), mates: other.mates.clone(), group: other.group.clone(), level: other.level, can: other.can.clone(), ..led.clone() };
                    }
                    return Some(FromHome::State { id: id.into(), device: led });
                }
                apply(&action, d);
                match (d.kind.as_str(), &action) {
                    ("cover", Action::Level(l)) if d.tilt.is_none() => state(d, if *l > 0 { "open" } else { "closed" }),
                    ("light", Action::On) => d.brightness = d.brightness.or(Some(80)),
                    ("fan", Action::On) => d.level = d.level.filter(|l| *l > 0).or(Some(33)),
                    _ => {}
                }
            }
        }
        dress(d);
        d.position_age = self.since.elapsed().as_secs_f64();
        Some(FromHome::State { id: id.into(), device: d.clone() })
    }

    fn timer(&mut self, name: &str, seconds: u64) -> FromHome {
        self.timers += 1;
        let one = Told { id: format!("demo{}", self.timers), name: name.into(), total: seconds, left: seconds, paused: false };
        // (as if it had started anew each time: the app then goes on with the earlier ones by itself)
        FromHome::Timers { run: format!("demo{}", self.timers), timers: vec![one], done: vec![] }
    }

    /// An assistant that understands a little.
    fn talk(&mut self, m: &Value) -> Vec<FromHome> {
        let Some(seq) = m["seq"].as_u64().filter(|_| m["stop"] != true) else {
            return vec![];
        };
        let news = |event: &str, text: &str| FromHome::AssistEvent(News { seq, event: event.into(), text: text.into(), ..Default::default() });
        let mut out = vec![];
        let asked = m["text"].as_str().unwrap_or_else(|| {
            out.extend([news("listened", ""), news("heard", "Turn on the porch light")]);
            "Turn on the porch light"
        });
        let asked = asked.to_lowercase();
        let meant = self.devices.iter().filter(|(_, d)| asked.contains(&d.name.to_lowercase())).max_by_key(|(_, d)| d.name.len()).map(|(id, d)| (id.clone(), d.clone()));
        let mut changed = vec![];
        let percent = asked.split_once('%').and_then(|a| a.0.rsplit(' ').next()?.parse::<u8>().ok());
        let text = match meant {
            _ if asked.contains("cozy") => {
                for (id, name, data) in [
                    ("light.ceiling", "turn_on", json!({"brightness": 30})),
                    ("climate.thermostat", "set_target", json!({"target": 71.0})),
                    ("light.floor_lamp", "turn_on", json!({"brightness": 45})),
                    ("fan.ceiling", "set_level", json!({"level": 33})),
                ] {
                    out.extend(self.change(id, name, &data));
                    changed.push(id.to_string());
                }
                "It is cozy now. The ceiling light is at 30%, and the thermostat is set to 71°.".into()
            }
            _ if asked.contains("timer") => {
                let number = asked.split(|c: char| !c.is_ascii_digit()).find_map(|w| w.parse::<u64>().ok()).unwrap_or(10).clamp(1, 999);
                let (seconds, unit) = if asked.contains("second") { (number, "second") } else { (number * 60, "minute") };
                let name = asked.split_once("named ").map_or("", |n| n.1);
                out.push(self.timer(name, seconds));
                format!("Timer set for {number} {unit}{}", if number == 1 { "" } else { "s" })
            }
            Some((id, d)) if percent.is_some_and(|p| p <= 100) => {
                let to = percent.unwrap_or(0);
                let (name, data) = if d.kind == "light" { ("turn_on", json!({"brightness": to})) } else { ("set_level", json!({"level": to})) };
                out.extend(self.change(&id, name, &data));
                changed.push(id);
                format!("I set the {} to {to}%.", d.name.to_lowercase())
            }
            Some((id, d)) if asked.contains("turn o") => {
                let on = !asked.contains("turn off");
                changed.push(id.clone());
                out.extend(self.change(&id, if on { "turn_on" } else { "turn_off" }, &Value::Null));
                format!("Turned {} the {}", if on { "on" } else { "off" }, d.name.to_lowercase())
            }
            Some((_, d)) if d.kind == "lock" => match d.state.as_deref() {
                Some("locked") => format!("Yes, the {} is locked.", d.name.to_lowercase()),
                _ => format!("No, the {} is unlocked.", d.name.to_lowercase()),
            },
            Some((_, d)) if d.text.is_some() => format!("The {} is {} {}", d.name.to_lowercase(), d.text.unwrap_or_default(), d.unit.unwrap_or_default()),
            _ => "This is a made-up home, and I only know a few things. Try turning a light on or off.".into(),
        };
        out.push(match news("answer", text.trim()) {
            FromHome::AssistEvent(n) => FromHome::AssistEvent(News { changed, ..n }),
            other => other,
        });
        out
    }

    /// The device whose picture is asked for, and the mark of that.
    pub fn picture(&self, text: &str) -> Option<(String, String)> {
        let m: Value = serde_json::from_str(text).ok()?;
        let id = m["id"].as_str().filter(|_| m["type"] == "picture")?;
        Some((id.into(), self.devices.get(id)?.picture.clone()?))
    }

    /// What Home Assistant would send back for a message of the app.
    pub fn answer(&mut self, text: &str) -> Vec<FromHome> {
        let m: Value = serde_json::from_str(text).unwrap_or_default();
        if let (Some("history"), Some(id)) = (m["type"].as_str(), m["id"].as_str()) {
            return self.devices.get(id).and_then(crate::core::home::value).map(|v| FromHome::History { id: id.into(), points: Some(made_up_day(v)) }).into_iter().collect();
        }
        if let (Some("forecast"), Some(id)) = (m["type"].as_str(), m["id"].as_str()) {
            return if id == "weather.home" { vec![made_up_weather(id)] } else { vec![] };
        }
        if m["type"] == "assist" {
            return self.talk(&m);
        }
        if m["type"] == "timer" && m["do"] == "start" {
            return vec![self.timer(m["name"].as_str().unwrap_or(""), m["seconds"].as_u64().unwrap_or(60))];
        }
        if m["type"] != "command" {
            return vec![];
        }
        let mut out: Vec<FromHome> = match (m["action"].as_str(), m["id"].as_str(), m["room"].as_str()) {
            (Some("all_off"), _, Some(room)) => {
                let on = |id: &&String| self.devices.get(*id).is_some_and(|d| d.on == Some(true));
                let ids: Vec<String> = self.rooms.iter().filter(|r| r.id == room).flat_map(|r| &r.devices).filter(on).cloned().collect();
                ids.iter().filter_map(|id| self.change(id, "turn_off", &Value::Null)).collect()
            }
            (Some(name), Some(id), _) => self.change(id, name, &m["data"]).into_iter().collect(),
            _ => vec![],
        };
        out.push(FromHome::Result { seq: m["seq"].as_u64().unwrap_or(0), ok: true, message: String::new() });
        out
    }

    /// A popup and some icons, as somebody might have set them up.
    #[cfg(test)]
    pub fn devices(&self) -> &HashMap<String, Device> {
        &self.devices
    }

    pub fn settings(&self) -> Settings {
        let mut s = Settings::default();
        // (neither is used: nothing is connected to)
        s.connection.address = "demo".into();
        s.connection.key = "demo".into();
        s.connection.home = HOME.into();
        s.updates.mode = 2;
        s.door = Door { bell: "binary_sensor.doorbell".into(), camera: "camera.front_door".into(), light: "light.porch".into(), on: Some(true) };
        let mut popup = Layout { pages: vec![Page { name: "Home".into(), ..Default::default() }, Page { name: "Upstairs".into(), ..Default::default() }], ..Default::default() };
        let mut put = |page: usize, id: &str, size: Option<Size>| {
            let (size, name, icon) = match self.devices.get(id) {
                Some(d) => (size.unwrap_or(first_size(d)), d.name.clone(), d.icon.clone()),
                None => (size.unwrap_or(Size::Wide), String::new(), None),
            };
            popup.settle(Tile { device: id.into(), size, name, icon, ..Default::default() }, page, None);
        };
        for (id, size) in [
            ("media_player.speaker", Some(Size::Banner)),
            ("climate.thermostat", Some(Size::Large)),
            ("light.ceiling", Some(Size::Wide)),
            ("light.floor_lamp", Some(Size::Wide)),
            ("lock.front_door", Some(Size::Wide)),
            ("cover.garage", Some(Size::Wide)),
            ("cover.blinds", Some(Size::Tall)),
            ("pc:volume", Some(Size::Tall)),
            ("switch.coffee", Some(Size::Small)),
            ("scene.movie", Some(Size::Small)),
            ("script.good_night", Some(Size::Small)),
            ("vacuum.robot", Some(Size::Small)),
            ("sensor.kitchen_temperature", Some(Size::Wide)),
            ("sensor.kitchen_humidity", Some(Size::Wide)),
        ] {
            put(0, id, size);
        }
        put(1, "media_player.patio", Some(Size::Large));
        put(1, "media_player.bedroom", Some(Size::Wide));
        put(1, "camera.front_door", None);
        for id in ["weather.home", "light.bedside", "fan.ceiling", "binary_sensor.window"] {
            put(1, id, None);
        }
        let id = s.new_button();
        let step = |device: &str, does: &str, value: Option<f64>| Step { device: device.into(), does: does.into(), value, ..Default::default() };
        let b = &mut s.buttons[0];
        (b.name, b.icon) = ("Film time".into(), "movie-open".into());
        b.steps = vec![
            step("cover.blinds", "close", None),
            step("light.ceiling", "off", None),
            step("light.floor_lamp", "brightness", Some(20.0)),
            Step::wait(2.0),
            step("media_player.speaker", "play", None),
        ];
        popup.settle(Tile { device: id, size: Size::Wide, name: b.name.clone(), icon: Some(b.icon.clone()), ..Default::default() }, 0, None);
        popup.tidy();
        s.popup = popup;
        s
    }
}

fn made_up_weather(id: &str) -> FromHome {
    const SKY: [&str; 7] = ["partlycloudy", "sunny", "cloudy", "rainy", "snowy", "windy", "sunny"];
    let now = chrono::Local::now();
    let start = now.timestamp() / 3600 * 3600;
    let hours =
        (0..24).map(|h| Hour { at: start + h * 3600, sky: SKY[h as usize / 3 % 7].into(), temp: Some(34.0 - (h as f64 - 3.0).abs() / 2.0), rain: Some((h * 3) as f64) }).collect();
    let day = |i: usize| Weekday {
        day: (now + chrono::TimeDelta::days(i as i64)).format("%Y-%m-%d").to_string(),
        sky: SKY[i].into(),
        high: Some([36.0, 41.0, 39.0, 44.0, 31.0, 28.0, 33.0][i]),
        low: Some([24.0, 27.0, 30.0, 33.0, 19.0, 14.0, 17.0][i]),
        rain: Some([0.0, 5.0, 20.0, 80.0, 65.0, 10.0, 0.0][i]),
    };
    FromHome::Forecast { id: id.into(), hours, days: (0..7).map(day).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::home::word;
    use crate::core::protocol::{all_off, command};

    #[test]
    fn the_made_up_home_does_what_it_is_told() {
        let mut home = Demo::default();
        let mut after = |id: &str, a: Action| match &home.answer(&command(5, id, &a))[..] {
            [FromHome::State { device, .. }, FromHome::Result { seq: 5, ok: true, .. }] => device.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(after("light.counter", Action::On).brightness, Some(80));
        assert_eq!(after("light.floor_lamp", Action::Color(0x2fc4b2)).color.as_deref(), Some("#2fc4b2"));
        let lock = after("lock.front_door", Action::Press("unlock"));
        assert_eq!((word(&lock).as_str(), lock.icon.as_deref()), ("Unlocked", Some("mdi:lock-open-variant")));
        assert_eq!(word(&after("cover.blinds", Action::Level(0))), "Closed");
        // blinds that only tilt: open in the middle, closed at both ends
        let mut blinds = |a| Some(after("cover.office_blinds", a)).map(|d| (crate::core::home::cover_word(&d), d.level.unwrap())).unwrap();
        assert_eq!(blinds(Action::Press("open")), ("Open".into(), 50));
        assert_eq!(blinds(Action::Level(70)), ("Tilted 70%".into(), 70));
        assert_eq!(blinds(Action::Press("close")), ("Closed".into(), 100));
        let shutter = after("cover.shutter", Action::Tilt(20));
        assert_eq!((word(&shutter).as_str(), shutter.level, shutter.tilt.unwrap().now), ("Open", Some(100), Some(20)));
        assert_eq!(word(&after("climate.thermostat", Action::Mode("cool".into()))), "Idle");
        assert_eq!(word(&after("climate.thermostat", Action::Target(60.0))), "Cooling");
        assert_eq!(after("media_player.speaker", Action::Press("previous")).title.as_deref(), Some(SONGS[2]));
        // the light, the lamp and two speakers of the living room; and the answer
        assert_eq!(home.answer(&all_off(6, "Living room")).len(), 5);
        // a scene has no state
        assert_eq!(home.answer(&command(7, "scene.movie", &Action::Press("run"))).len(), 1);
        assert!(home.answer("{}").is_empty());
        let day = home.answer(&crate::core::protocol::history("sensor.kitchen_temperature"));
        assert!(matches!(&day[..], [FromHome::History { points: Some(p), .. }] if p.len() == 145 && p[144] == (0, Some(71.4))));
        assert!(home.answer(&crate::core::protocol::history("light.floor_lamp")).is_empty());
    }

    #[test]
    fn its_popup_is_there() {
        let home = Demo::default();
        let s = home.settings();
        assert!(s.paired());
        assert_eq!(s.popup.pages.len(), 2);
        for id in s.popup.tiles().map(|t| &t.device).filter(|id| !id.starts_with("pc:") && !id.starts_with(crate::core::tiles::CARD) && !crate::core::button::is_button(id)) {
            assert!(home.devices.contains_key(id), "{id}");
        }
        for d in home.devices.values().filter_map(|d| d.icon.as_deref()).chain(home.rooms.iter().filter_map(|r| r.icon.as_deref())) {
            assert_eq!(crate::core::glyph::known(Some(d), "none"), d);
        }
    }
}
