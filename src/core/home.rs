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
    on: Option<bool>,
    brightness: Option<u8>,
    color: Option<String>,
    kelvin: Option<u32>,
    until: u64,
    seq: u64,
}

#[derive(Debug, Default)]
pub struct Home {
    pub rooms: Vec<Room>,
    devices: HashMap<String, Device>,
    wishes: HashMap<String, Wish>,
}

impl Home {
    pub fn set_rooms(&mut self, rooms: Vec<Room>, devices: HashMap<String, Device>) {
        self.wishes.retain(|id, _| devices.contains_key(id));
        self.rooms = rooms;
        self.devices = devices;
    }

    pub fn set_device(&mut self, id: String, device: Device) {
        if let Some(w) = self.wishes.get(&id) {
            let same = w.on.map_or(true, |v| device.on == Some(v))
                && w.brightness.map_or(true, |v| device.brightness.is_some_and(|b| b.abs_diff(v) <= 1))
                && w.color.as_ref().map_or(true, |v| device.color.as_ref() == Some(v))
                && w.kelvin.map_or(true, |v| device.kelvin.is_some_and(|k| k.abs_diff(v) <= 60));
            if same || !device.available {
                self.wishes.remove(&id);
            }
        }
        self.devices.insert(id, device);
    }

    pub fn room(&self, id: &str) -> Option<&Room> {
        self.rooms.iter().find(|r| r.id == id)
    }

    /// The device as it is, or is about to be.
    pub fn device(&self, id: &str) -> Option<Device> {
        let mut d = self.devices.get(id)?.clone();
        if let Some(w) = self.wishes.get(id) {
            d.on = w.on.or(d.on);
            d.brightness = w.brightness.or(d.brightness);
            if w.color.is_some() || w.kelvin.is_some() {
                d.color = w.color.clone();
                d.kelvin = w.kelvin;
            }
        }
        Some(d)
    }

    /// Shows a change that request `seq` asks for.
    pub fn wish(&mut self, id: &str, action: Action, seq: u64, now: u64) {
        let w = self.wishes.entry(id.to_string()).or_default();
        w.on = Some(action != Action::Off);
        match action {
            Action::On => {}
            Action::Off => *w = Wish { on: Some(false), ..Default::default() },
            Action::Brightness(p) => w.brightness = Some(p),
            Action::Color(c) => (w.color, w.kelvin) = (Some(format!("#{c:06x}")), None),
            Action::Kelvin(k) => (w.color, w.kelvin) = (None, Some(k)),
        }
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

    /// "2 on", "Everything off".
    pub fn summary(&self, room: &Room) -> String {
        let devices: Vec<Device> = room.devices.iter().filter_map(|id| self.device(id)).collect();
        match self.on_ids(room).len() {
            _ if devices.is_empty() => "No devices".into(),
            _ if devices.iter().all(|d| !d.available) => "Not available".into(),
            0 => "Everything off".into(),
            n => format!("{n} on"),
        }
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
    fn a_change_shows_until_it_is_reported() {
        let mut h = home();
        assert_eq!(h.summary(&h.rooms[0]), "Everything off");
        h.wish("a", Action::Brightness(60), 1, 0);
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
        h.wish("a", Action::On, 1, 0);
        h.wish("a", Action::Brightness(5), 2, 0);
        h.answered(1, false, 10);
        assert_eq!(h.device("a").unwrap().on, Some(true), "a newer request is on its way");
        h.answered(2, false, 10);
        assert_eq!(h.device("a").unwrap().on, Some(false));
    }

    #[test]
    fn a_change_that_never_comes_true_goes_away() {
        let mut h = home();
        h.wish("a", Action::On, 1, 0);
        h.answered(1, true, 100);
        assert!(!h.tidy(1000));
        assert!(h.tidy(1700));
        assert_eq!(h.device("a").unwrap().on, Some(false));
        h.wish("a", Action::On, 2, 0);
        assert!(h.tidy(HOLD_MS));
    }

    #[test]
    fn off_forgets_the_rest() {
        let mut h = home();
        h.wish("a", Action::Brightness(60), 1, 0);
        h.wish("a", Action::Off, 2, 0);
        report(&mut h, false, None);
        assert!(h.wishes.is_empty());
    }
}
