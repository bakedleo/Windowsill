//! The shared rooms and devices as the panel shows them. What the user changes shows at once, and stays
//! until Home Assistant reports it or says no.

use crate::core::protocol::{Action, Device, Room};
use std::collections::HashMap;

/// How long a change is shown without a word from Home Assistant.
const HOLD_MS: u64 = 6000;
/// And after Home Assistant said it is done: lights report steps of a fade first.
const SETTLE_MS: u64 = 1500;

#[derive(Debug, Clone, Default)]
struct Wish {
    /// At most one of each sort, in the order they were made.
    asked: Vec<Action>,
    until: u64,
    seq: u64,
}

/// Actions that take each other's place.
fn sort(a: &Action) -> u8 {
    match a {
        Action::On | Action::Off => 0,
        Action::Brightness(_) => 1,
        Action::Color(_) | Action::Kelvin(_) => 2,
        Action::Level(_) => 3,
        Action::Mode(_) => 4,
        Action::Target(_) => 5,
        Action::Mute(_) => 6,
        Action::Group(..) => 8,
        Action::Fan(_) => 9,
        Action::Preset(_) => 10,
        Action::Press(_) => 7,
        Action::Tilt(_) => 11,
    }
}

/// How the device looks once this is done.
pub(crate) fn apply(a: &Action, d: &mut Device) {
    // (the word that came with the old state no longer fits)
    let mut state = |to: &str| (d.state, d.text) = (Some(to.into()), None);
    match a {
        Action::On => {
            if d.kind == "media_player" {
                state("on");
            }
            d.on = Some(true);
        }
        Action::Off => {
            if d.kind == "media_player" {
                state("off");
            }
            d.on = Some(false);
        }
        Action::Brightness(p) => (d.on, d.brightness) = (Some(true), Some(*p)),
        Action::Color(c) => (d.on, d.color, d.kelvin) = (Some(true), Some(format!("#{c:06x}")), None),
        Action::Kelvin(k) => (d.on, d.color, d.kelvin) = (Some(true), None, Some(*k)),
        Action::Level(p) => {
            if let Some(tilt) = d.only_tilt() {
                let to = if tilt.is_closed(*p) { "closed" } else { "open" };
                (d.state, d.text) = (Some(to.into()), None);
            }
            d.level = Some(*p);
            if d.kind == "fan" {
                d.on = Some(*p > 0);
            }
        }
        Action::Tilt(p) => {
            if let Some(tilt) = &mut d.tilt {
                tilt.now = Some(*p);
            }
        }
        Action::Mode(m) => {
            if d.kind == "climate" {
                let name = d.modes.iter().find(|x| x.id == *m).map(|x| x.name.clone());
                (d.state, d.text, d.action) = (Some(m.clone()), name, d.action.as_ref().map(|_| "idle".into()));
            }
            d.mode = Some(m.clone());
        }
        Action::Fan(m) => d.fan = Some(m.clone()),
        Action::Preset(m) => d.preset = Some(m.clone()),
        Action::Target(t) => d.target = Some(*t),
        Action::Mute(on) => d.muted = Some(*on),
        Action::Group(with, on) => {
            d.group.retain(|m| m != with);
            if *on {
                d.group.push(with.clone());
            }
        }
        Action::Press("play") => {
            state("playing");
            d.on = Some(true);
        }
        Action::Press("pause") => {
            state("paused");
            d.on = Some(false);
        }
        // (what follows from it is Home Assistant's to say)
        Action::Press(_) => {}
    }
}

/// True when a report shows what was asked for.
fn met(a: &Action, d: &Device) -> bool {
    let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 0.06);
    match a {
        Action::On if d.kind == "media_player" => !matches!(d.state.as_deref(), Some("off" | "standby") | None),
        Action::On => d.on == Some(true),
        Action::Off => d.on != Some(true),
        Action::Brightness(p) => d.on == Some(true) && d.brightness.is_some_and(|b| b.abs_diff(*p) <= 1),
        Action::Color(c) => d.color == Some(format!("#{c:06x}")),
        Action::Kelvin(k) => d.kelvin.is_some_and(|now| now.abs_diff(*k) <= 60),
        Action::Level(p) => d.level.is_some_and(|l| l.abs_diff(*p) <= 1),
        Action::Tilt(p) => d.tilt.as_ref().and_then(|t| t.now).is_some_and(|l| l.abs_diff(*p) <= 1),
        Action::Mode(m) => d.mode.as_ref() == Some(m),
        Action::Fan(m) => d.fan.as_ref() == Some(m),
        Action::Preset(m) => d.preset.as_ref() == Some(m),
        Action::Target(t) => near(d.target, *t),
        Action::Mute(on) => d.muted == Some(*on),
        Action::Group(with, on) => d.group.contains(with) == *on,
        Action::Press("play") => d.on == Some(true),
        Action::Press("pause") => d.on != Some(true),
        Action::Press(_) => true,
    }
}

/// The modes of a thermostat in the order of its buttons: Cool, Heat, others, Off. One that heats and cools
/// by two temperatures is not offered beside the plain ones: there is one temperature to set.
fn tidy(d: &mut Device) {
    if d.kind != "climate" {
        return;
    }
    if d.modes.iter().any(|m| matches!(m.id.as_str(), "heat" | "cool")) {
        d.modes.retain(|m| m.id != "heat_cool");
    }
    d.modes.sort_by_key(|m| match m.id.as_str() {
        "cool" => 0,
        "heat" => 1,
        "off" => 3,
        _ => 2,
    });
}

#[derive(Debug, Default)]
pub struct Home {
    pub rooms: Vec<Room>,
    devices: HashMap<String, Device>,
    wishes: HashMap<String, Wish>,
}

impl Home {
    pub fn set_rooms(&mut self, rooms: Vec<Room>, mut devices: HashMap<String, Device>) {
        devices.values_mut().for_each(tidy);
        self.wishes.retain(|id, _| devices.contains_key(id));
        self.rooms = rooms;
        self.devices = devices;
    }

    pub fn set_device(&mut self, id: String, mut device: Device) {
        tidy(&mut device);
        if let Some(w) = self.wishes.get(&id) {
            if !device.available || w.asked.iter().all(|a| met(a, &device)) {
                self.wishes.remove(&id);
            }
        }
        self.devices.insert(id, device);
    }

    /// All devices as Home Assistant reported them.
    pub fn known(&self) -> impl Iterator<Item = (&String, &Device)> {
        self.devices.iter()
    }

    pub fn room(&self, id: &str) -> Option<&Room> {
        self.rooms.iter().find(|r| r.id == id)
    }

    /// The device as it is, or is about to be.
    pub fn device(&self, id: &str) -> Option<Device> {
        let mut d = self.devices.get(id)?.clone();
        for a in self.wishes.get(id).iter().flat_map(|w| &w.asked) {
            apply(a, &mut d);
        }
        Some(d)
    }

    /// Shows a change that request `seq` asks for.
    pub fn wish(&mut self, id: &str, action: &Action, seq: u64, now: u64) {
        if matches!(action, Action::Press(p) if !matches!(*p, "play" | "pause")) {
            // (opened or closed now: where its slider was pulled to no longer counts)
            if let Some(w) = self.wishes.get_mut(id).filter(|_| matches!(action, Action::Press("open" | "close"))) {
                w.asked.retain(|a| !matches!(a, Action::Level(_)));
            }
            return;
        }
        // (from here on the song stands still, or goes on)
        if let (Action::Press(_), Some(d)) = (action, self.devices.get_mut(id)) {
            if let Some((at, _)) = song_at(d, now) {
                (d.position, d.position_age, d.heard) = (Some(at), 0.0, now);
            }
        }
        let w = self.wishes.entry(id.to_string()).or_default();
        match action {
            Action::Off => w.asked.clear(),
            // these turn it on, or it is on already
            Action::Brightness(_) | Action::Color(_) | Action::Kelvin(_) | Action::Level(_) => w.asked.retain(|a| sort(a) != 0),
            _ => {}
        }
        w.asked.retain(|a| match (a, action) {
            // (each speaker is a wish of its own)
            (Action::Group(a, _), Action::Group(b, _)) => a != b,
            _ => sort(a) != sort(action),
        });
        w.asked.push(action.clone());
        w.until = now + HOLD_MS;
        w.seq = seq;
    }

    /// The answer to request `seq`. Changed again since then: the newer request counts.
    pub fn answered(&mut self, seq: u64, ok: bool, now: u64) {
        self.wishes.retain(|_, w| w.seq != seq || ok);
        for w in self.wishes.values_mut().filter(|w| w.seq == seq) {
            w.until = w.until.min(now + SETTLE_MS);
        }
    }

    /// Drops changes that never came true. True when there were any.
    pub fn tidy(&mut self, now: u64) -> bool {
        let before = self.wishes.len();
        self.wishes.retain(|_, w| w.until > now);
        self.wishes.len() != before
    }

    /// The connection is gone: so is what was asked through it.
    pub fn forget_wishes(&mut self) {
        self.wishes.clear();
    }

    pub fn on_ids(&self, room: &Room) -> Vec<String> {
        room.devices.iter().filter(|id| self.device(id).is_some_and(|d| d.available && d.on == Some(true))).cloned().collect()
    }

    /// "2 on, 70.4°, 49% humidity", "Everything off".
    pub fn summary(&self, room: &Room) -> String {
        let devices: Vec<Device> = room.devices.iter().filter_map(|id| self.device(id)).collect();
        if devices.is_empty() {
            return "No devices".into();
        }
        if devices.iter().all(|d| !d.available) {
            return "Not available".into();
        }
        let mut parts = vec![];
        match self.on_ids(room).len() {
            0 if devices.iter().any(|d| d.on.is_some()) => parts.push("Everything off".to_string()),
            0 => {}
            n => parts.push(format!("{n} on")),
        }
        let first = |class: &str| devices.iter().find(|d| d.kind == "sensor" && d.class.as_deref() == Some(class)).and_then(reading);
        parts.extend(first("temperature"));
        parts.extend(first("humidity").map(|h| format!("{h} humidity")));
        match parts.is_empty() {
            true => format!("{} device{}", devices.len(), if devices.len() == 1 { "" } else { "s" }),
            false => parts.join(", "),
        }
    }
}

/// The common volume of a group, in place of the speaker it is asked of.
pub const TOGETHER: &str = "together:";

/// Where a song is now, and how long it is, in seconds. None: it is not known.
pub fn song_at(d: &Device, now: u64) -> Option<(u32, u32)> {
    let (at, length) = (d.position?, d.length?);
    let since = if d.state.as_deref() == Some("playing") { d.position_age.max(0.0) + now.saturating_sub(d.heard) as f64 / 1000.0 } else { 0.0 };
    Some(((at as f64 + since).min(length as f64) as u32, length))
}

/// The volumes of a group when its common one goes from what it was to `to`: all by the same amount.
pub fn group_volumes(start: &[(String, u8)], to: u8) -> Vec<(String, u8)> {
    let by = to as i32 - middle(start) as i32;
    start.iter().map(|(id, l)| (id.clone(), (*l as i32 + by).clamp(0, 100) as u8)).collect()
}

/// The common volume of a group.
pub fn middle(all: &[(String, u8)]) -> u8 {
    let sum: u32 = all.iter().map(|a| a.1 as u32).sum();
    (sum as f32 / all.len().max(1) as f32).round() as u8
}

/// A value with its unit, in few characters.
pub fn with_unit(value: &str, unit: Option<&str>) -> String {
    match unit {
        None | Some("") => value.into(),
        Some("°C" | "°F") => format!("{value}°"),
        Some("%") => format!("{value}%"),
        Some(u) => format!("{value} {u}"),
    }
}

/// 21 and 21.5, not 21.0 and 21.50.
pub fn number(v: f64) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// What something is set to: a gamma of 1.00, 70°.
pub fn amount(d: &Device, v: f64) -> String {
    let unit = if d.kind == "humidifier" { Some("%") } else { d.unit.as_deref() };
    let fine = d.step.is_some_and(|s| s < 0.1) && unit.is_none();
    with_unit(&if fine { format!("{v:.2}") } else { number(v) }, unit)
}

/// What a sensor shows.
pub fn reading(d: &Device) -> Option<String> {
    let text = d.text.as_deref()?;
    if d.class.as_deref() == Some("timestamp") {
        if let Ok(t) = chrono::DateTime::parse_from_rfc3339(text) {
            return Some(t.with_timezone(&chrono::Local).format("%b %-d, %-I:%M %p").to_string());
        }
    }
    Some(with_unit(text, d.unit.as_deref()))
}

/// The number a sensor shows. None: it shows something else, or nothing.
pub fn value(d: &Device) -> Option<f64> {
    let text = d.text.as_deref().filter(|_| d.kind == "sensor" && d.available)?;
    text.trim().parse().ok().filter(|v: &f64| v.is_finite())
}

/// The state in a word.
pub fn word(d: &Device) -> String {
    let text = d.text.clone().or_else(|| d.state.as_ref().map(|s| s.replace('_', " "))).unwrap_or_else(|| "Unknown".into());
    let mut c = text.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The state of a cover. One that only tilts says how far while it is neither open nor closed.
pub fn cover_word(d: &Device) -> String {
    match (d.only_tilt(), d.level) {
        (Some(t), Some(l)) if d.state.as_deref() == Some("open") && !t.is_open(l) => format!("Tilted {l}%"),
        _ => word(d),
    }
}

fn step_of(d: &Device) -> f64 {
    d.step.filter(|s| *s > 0.0).unwrap_or(if d.unit.as_deref() == Some("°C") { 0.5 } else { 1.0 })
}

/// One step up or down from `v`, on the device's scale and within its limits.
pub fn stepped(d: &Device, v: f64, up: bool) -> f64 {
    let step = step_of(d);
    let at = v / step;
    let to = if up { (at + 1e-6).floor() + 1.0 } else { (at - 1e-6).ceil() - 1.0 };
    let v = (to * step * 1000.0).round() / 1000.0;
    v.min(d.max.unwrap_or(f64::MAX)).max(d.min.unwrap_or(f64::MIN))
}

/// Where a number is between its limits, in percent; and back.
pub fn to_level(d: &Device) -> Option<u8> {
    let (v, min, max) = (d.target?, d.min?, d.max?);
    (max > min).then(|| ((v - min) / (max - min) * 100.0).round().clamp(0.0, 100.0) as u8)
}

/// The nearest of the few speeds a fan has: 33, 66 or 100 of three, as Home Assistant rounds them.
pub fn at_step(level: u8, steps: Option<u32>) -> u8 {
    match steps {
        Some(n @ 1..100) => (100 * ((level as u32 * n + 50) / 100) / n).min(100) as u8,
        _ => level,
    }
}

/// Speeds with a button each, for a fan that has only a few.
pub fn speeds(d: &Device) -> Vec<(String, u8)> {
    let n = d.steps.unwrap_or(100);
    let names: &[&str] = match n {
        2 => &["Low", "High"],
        3 => &["Low", "Medium", "High"],
        4 => &["1", "2", "3", "4"],
        _ => return vec![],
    };
    // (rounded down, as Home Assistant names them: 33, 66, 100)
    names.iter().enumerate().map(|(i, l)| (l.to_string(), (100 * (i as u32 + 1) / n) as u8)).collect()
}

/// The next level up or down: the next speed of a fan with a few.
pub fn nudged(level: u8, steps: Option<u32>, up: bool) -> u8 {
    let far = steps.filter(|n| *n > 0).map_or(5, |n| (100 / n).clamp(5, 100) as u8);
    at_step(if up { (level + far).min(100) } else { level.saturating_sub(far) }, steps)
}

pub fn from_level(d: &Device, level: u8) -> Option<f64> {
    let (min, max, step) = (d.min?, d.max?, step_of(d));
    let v = min + (max - min) * level.min(100) as f64 / 100.0;
    let v = min + ((v - min) / step).round() * step;
    Some(((v * 1000.0).round() / 1000.0).clamp(min, max))
}

/// The name of a device in its room: "Ceiling Fan" for "Office Ceiling Fan" in the Office.
pub fn short_name<'a>(name: &'a str, room: &str) -> &'a str {
    match name.get(..room.len()) {
        Some(start) if !room.is_empty() && start.eq_ignore_ascii_case(room) => {
            let rest = &name[room.len()..];
            let short = rest.trim_start();
            // (not "Officer" in the Office, and never nothing)
            if short.is_empty() || short.len() == rest.len() {
                name
            } else {
                short
            }
        }
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> Home {
        let light = Device { kind: "light".into(), name: "Desk".into(), available: true, on: Some(false), can_dim: true, brightness: None, ..Default::default() };
        let mut h = Home::default();
        h.set_rooms(vec![Room { id: "r".into(), name: "Office".into(), icon: None, devices: vec!["a".into(), "gone".into()] }], HashMap::from([("a".into(), light)]));
        h
    }

    fn report(h: &mut Home, on: bool, level: Option<u8>) {
        let mut d = h.devices["a"].clone();
        (d.on, d.brightness) = (Some(on), level);
        h.set_device("a".into(), d);
    }

    #[test]
    fn a_fan_has_only_its_speeds() {
        let three = [0, 16, 17, 40, 50, 83, 84, 100].map(|l| at_step(l, Some(3)));
        assert_eq!(three, [0, 0, 33, 33, 66, 66, 100, 100]);
        assert_eq!((at_step(41, None), at_step(41, Some(100))), (41, 41));
        assert_eq!([0, 33, 66, 100].map(|l| nudged(l, Some(3), true)), [33, 66, 100, 100]);
        assert_eq!([0, 33, 66, 100].map(|l| nudged(l, Some(3), false)), [0, 0, 33, 66]);
        assert_eq!((nudged(98, None, true), nudged(41, None, false)), (100, 36));
    }

    #[test]
    fn a_thermostat_offers_one_temperature_at_a_time() {
        let mode = |id: &str| crate::core::protocol::Mode { id: id.into(), name: id.into() };
        let offered = |ids: &[&str]| {
            let mut d = Device { kind: "climate".into(), modes: ids.iter().map(|i| mode(i)).collect(), ..Default::default() };
            tidy(&mut d);
            d.modes.into_iter().map(|m| m.id).collect::<Vec<_>>()
        };
        assert_eq!(offered(&["heat_cool", "heat", "cool", "off"]), ["cool", "heat", "off"]);
        assert_eq!(offered(&["off", "heat_cool"]), ["heat_cool", "off"]);
    }

    #[test]
    fn a_change_shows_until_it_is_reported() {
        let mut h = home();
        assert_eq!(h.summary(&h.rooms[0]), "Everything off");
        h.wish("a", &Action::Brightness(60), 1, 0);
        assert_eq!((h.device("a").unwrap().on, h.device("a").unwrap().brightness), (Some(true), Some(60)));
        assert_eq!(h.summary(&h.rooms[0]), "1 on");
        // a fade reports steps on the way
        report(&mut h, true, Some(20));
        assert_eq!(h.device("a").unwrap().brightness, Some(60));
        report(&mut h, true, Some(61));
        assert!(h.wishes.is_empty());
        // from here on the reports count
        report(&mut h, true, Some(10));
        assert_eq!(h.device("a").unwrap().brightness, Some(10));
    }

    #[test]
    fn a_refused_change_is_taken_back() {
        let mut h = home();
        h.wish("a", &Action::On, 1, 0);
        h.wish("a", &Action::Brightness(5), 2, 0);
        h.answered(1, false, 10);
        assert_eq!(h.device("a").unwrap().on, Some(true), "a newer request is on its way");
        h.answered(2, false, 10);
        assert_eq!(h.device("a").unwrap().on, Some(false));
    }

    #[test]
    fn a_change_that_never_comes_true_goes_away() {
        let mut h = home();
        h.wish("a", &Action::On, 1, 0);
        h.answered(1, true, 100);
        assert!(!h.tidy(1000));
        assert!(h.tidy(1700));
        assert_eq!(h.device("a").unwrap().on, Some(false));
        h.wish("a", &Action::On, 2, 0);
        assert!(h.tidy(HOLD_MS));
    }

    #[test]
    fn off_forgets_the_rest() {
        let mut h = home();
        h.wish("a", &Action::Brightness(60), 1, 0);
        h.wish("a", &Action::Off, 2, 0);
        report(&mut h, false, None);
        assert!(h.wishes.is_empty());
    }

    #[test]
    fn other_kinds_show_what_is_asked_for() {
        let fan = Device { kind: "fan".into(), available: true, on: Some(false), level: Some(0), ..Default::default() };
        let mut h = Home::default();
        h.set_rooms(
            vec![],
            HashMap::from([
                ("f".into(), fan.clone()),
                (
                    "m".into(),
                    Device { kind: "media_player".into(), available: true, state: Some("paused".into()), text: Some("Paused".into()), on: Some(false), ..Default::default() },
                ),
            ]),
        );
        h.wish("f", &Action::Off, 1, 0);
        h.wish("f", &Action::Level(67), 2, 0);
        assert_eq!((h.device("f").unwrap().on, h.device("f").unwrap().level), (Some(true), Some(67)));
        h.set_device("f".into(), Device { on: Some(true), level: Some(66), ..fan });
        assert!(h.wishes.is_empty());
        h.wish("m", &Action::Press("play"), 3, 0);
        assert_eq!((word(&h.device("m").unwrap()).as_str(), h.device("m").unwrap().on), ("Playing", Some(true)));
        // nothing is made up for a door that is only asked to open
        h.wish("f", &Action::Press("open"), 4, 0);
        assert_eq!(h.wishes.len(), 1);
    }

    #[test]
    fn numbers() {
        let mut d = Device { target: Some(20.46), min: Some(7.0), max: Some(30.0), step: Some(0.5), unit: Some("°C".into()), ..Default::default() };
        assert_eq!((stepped(&d, 20.46, true), stepped(&d, 20.46, false), stepped(&d, 21.0, true)), (20.5, 20.0, 21.5));
        assert_eq!((stepped(&d, 30.0, true), stepped(&d, 7.0, false)), (30.0, 7.0));
        d.step = Some(0.1);
        assert_eq!(stepped(&d, 20.3, true), 20.4);
        assert_eq!((number(21.0).as_str(), number(21.5).as_str(), number(100.0).as_str()), ("21", "21.5", "100"));
        let d = Device { target: Some(20.0), min: Some(5.0), max: Some(50.0), step: Some(5.0), ..Default::default() };
        assert_eq!((to_level(&d), from_level(&d, 35), from_level(&d, 100)), (Some(33), Some(20.0), Some(50.0)));
        assert_eq!((with_unit("49", Some("%")), with_unit("70.4", Some("°F")), with_unit("3", Some("W"))), ("49%".into(), "70.4°".into(), "3 W".into()));
    }

    #[test]
    fn names_without_the_room() {
        assert_eq!(short_name("Office Ceiling Fan", "Office"), "Ceiling Fan");
        assert_eq!(short_name("office lamp", "Office"), "lamp");
        assert_eq!(short_name("Officer", "Office"), "Officer");
        assert_eq!(short_name("Office", "Office"), "Office");
        assert_eq!(short_name("Büro", "Bür"), "Büro");
        assert_eq!(short_name("Fan", "Office"), "Fan");
    }

    #[test]
    fn a_room_in_a_line() {
        let mut h = home();
        let sensor = |class: &str, text: &str, unit: &str| Device {
            kind: "sensor".into(),
            available: true,
            class: Some(class.into()),
            text: Some(text.into()),
            unit: Some(unit.into()),
            ..Default::default()
        };
        let room = Room { devices: vec!["t".into(), "h".into()], ..Default::default() };
        h.devices.insert("t".into(), sensor("temperature", "70.4", "°F"));
        h.devices.insert("h".into(), sensor("humidity", "49", "%"));
        assert_eq!(h.summary(&room), "70.4°, 49% humidity");
        let both = Room { devices: vec!["a".into(), "t".into()], ..Default::default() };
        assert_eq!(h.summary(&both), "Everything off, 70.4°");
    }
}
