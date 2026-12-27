//! A page of cards: what is on lies on the table, the higher the more, and what is off is in the hand below.

use crate::core::appearance::{contrast, mix};
use crate::core::button::{choices, is_button, Step};
use crate::core::pc::is_own;
use crate::core::protocol::{Action, Device};
use crate::core::tiles;
use serde::{Deserialize, Serialize};

/// The size of a card.
pub const CARD: (f32, f32) = (70.0, 98.0);
/// The icon on the cards that the user made of a table.
pub const ICON: &str = "star";
/// The least that is still on the table.
const LEAST: u8 = 1;
/// Between the edges of the table and the middle of a card. (Left of the cards is how high they lie.)
const LEFT: f32 = 78.0;
const RIGHT: f32 = 40.0;
/// With the marks for speeds there.
const RIGHT_MARKED: f32 = 58.0;
const TOP: f32 = 66.0;
/// Between the lower edge and the middle of the card in the middle of the hand.
const HELD: f32 = 72.0;

/// A device on a page of cards.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Held {
    pub device: String,
    /// Where it lies on the table, from left to right, in percent. None: it was never moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub across: Option<u8>,
    /// As last seen, to show the card before Home Assistant has answered.
    pub name: String,
    pub icon: String,
}

/// The colors the user gave a page of cards, each 0xRRGGBB. None: as it comes.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Colors {
    #[serde(with = "hex", skip_serializing_if = "Option::is_none")]
    pub table: Option<u32>,
    /// Behind the hand. As it comes the table goes on there.
    #[serde(with = "hex", skip_serializing_if = "Option::is_none")]
    pub hand: Option<u32>,
    #[serde(with = "hex", skip_serializing_if = "Option::is_none")]
    pub cards: Option<u32>,
    /// The frames and icons. As they come each device has its own.
    #[serde(with = "hex", skip_serializing_if = "Option::is_none")]
    pub icons: Option<u32>,
}

/// A color as the user writes it, like #1f5b45. The # may be left out.
pub fn color(text: &str) -> Option<u32> {
    let t = text.trim();
    let t = t.strip_prefix('#').unwrap_or(t);
    (t.len() == 6 && t.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(t, 16).ok())?
}

mod hex {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(c: &Option<u32>, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(&format_args!("#{:06x}", c.unwrap_or(0)))
    }

    /// (one that is no color is none: the rest of the settings is still good)
    pub fn deserialize<'a, D: Deserializer<'a>>(d: D) -> Result<Option<u32>, D::Error> {
        Ok(Option::<String>::deserialize(d)?.and_then(|t| super::color(&t)))
    }
}

/// White or almost black: what is read best on all of these.
pub fn ink(on: &[u32]) -> u32 {
    let least = |c: u32| on.iter().map(|b| contrast(c, *b)).fold(f32::MAX, f32::min);
    if least(0xffffff) >= least(0x10181c) {
        0xffffff
    } else {
        0x10181c
    }
}

impl Colors {
    pub fn is_plain(&self) -> bool {
        *self == Colors::default()
    }

    /// The table, in its middle and at its edge.
    pub fn felt(&self, dark: bool) -> (u32, u32) {
        match self.table {
            None if dark => (0x1f5b45, 0x0b2a20),
            None => (0x4b9a78, 0x24644a),
            // (the edge is darker, but not so much that nothing could be read on both)
            Some(c) => (c, mix(c, 0x000000, if ink(&[c]) == 0xffffff { 0.5 } else { 0.18 })),
        }
    }

    /// What is written on the table.
    pub fn on_felt(&self, dark: bool) -> u32 {
        let (a, b) = self.felt(dark);
        ink(&[a, b])
    }

    /// A card, and what is written on it. `lit`: what it stands for is on, or it is a scene.
    pub fn paper(&self, lit: bool) -> (u32, u32) {
        let c = match (self.cards, lit) {
            (None, true) => 0xfffdf7,
            (None, false) => 0xcbd4d6,
            (Some(c), true) => c,
            (Some(c), false) => mix(c, if ink(&[c]) == 0xffffff { 0x000000 } else { 0x5f6c72 }, 0.3),
        };
        (c, ink(&[c]))
    }
}

/// Where a card is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Lies {
    Hand,
    /// How high, in percent. None: it is only on.
    Table(Option<u8>),
}

fn can(d: &Device, what: &str) -> bool {
    d.can.iter().any(|c| c == what)
}

/// Whether playing the card does several things at once, or nothing that stays.
pub fn is_scene(id: &str, d: &Device) -> bool {
    is_button(id) || matches!(d.kind.as_str(), "scene" | "script" | "button" | "input_button")
}

/// Whether a device can be a card.
pub fn plays(id: &str, d: &Device) -> bool {
    match d.kind.as_str() {
        _ if is_own(id) => id == "pc:volume",
        _ if is_scene(id, d) => true,
        "light" | "switch" | "input_boolean" | "fan" | "humidifier" | "lock" => true,
        "cover" | "valve" => can(d, "level") || can(d, "open") && can(d, "close"),
        _ => false,
    }
}

/// How many speeds a device has, if they are few enough to have a place each.
pub fn few(d: &Device) -> Option<u32> {
    d.steps.filter(|n| d.kind == "fan" && (1..=20).contains(n))
}

/// Which of its few speeds that is, from 1.
fn speed(level: u8, n: u32) -> u32 {
    ((level as u32 * n + 50) / 100).clamp(1, n)
}

/// Where the speeds of a device with so many lie: the lowest at the bottom, the highest at the top.
pub fn places(n: u32) -> impl Iterator<Item = u8> {
    (0..n).map(move |i| (100 * i + (n - 1) / 2).checked_div(n - 1).unwrap_or(0) as u8)
}

/// How far a cover is open. Slats that close both ways are the higher, the nearer they are to where they are open.
fn openness(d: &Device, level: u8) -> u8 {
    let Some(t) = d.only_tilt() else { return level };
    let (at, open) = (level as f32, t.open as f32);
    let closed = t.closed.iter().map(|c| *c as f32).find(|c| (*c < open) == (at < open)).unwrap_or(if at < open { 0.0 } else { 100.0 });
    if (closed - open).abs() < 1.0 {
        return 100;
    }
    (100.0 * (1.0 - (at - open) / (closed - open))).round().clamp(0.0, 100.0) as u8
}

pub fn lies(d: &Device) -> Lies {
    let on = |on: bool| if on { Lies::Table(None) } else { Lies::Hand };
    let high = |level: u8| if level == 0 { Lies::Hand } else { Lies::Table(Some(level)) };
    match (d.kind.as_str(), tiles::level(d)) {
        _ if !d.available => Lies::Hand,
        ("volume", Some((level, _))) if d.muted != Some(true) => high(level),
        ("volume", _) => Lies::Hand,
        ("cover" | "valve", Some((level, _))) => match openness(d, level) {
            // (slats never close quite)
            0..=1 if d.only_tilt().is_some() => Lies::Hand,
            level => high(level),
        },
        ("light", Some((level, _))) if d.on == Some(true) => high(level.max(1)),
        ("fan", Some((0, _))) => Lies::Hand,
        ("fan", Some((level, _))) => match few(d) {
            Some(1) => Lies::Table(None),
            Some(n) => Lies::Table(places(n).nth(speed(level, n) as usize - 1)),
            None => high(level),
        },
        ("cover" | "valve", None) => on(matches!(d.state.as_deref(), Some("open" | "opening"))),
        ("lock", _) => on(matches!(d.state.as_deref(), Some("unlocked" | "unlocking" | "open" | "opening" | "jammed"))),
        _ => on(d.on == Some(true)),
    }
}

/// Which of so many speeds lies nearest to there, from 1.
fn nearest(high: u8, n: u32) -> u32 {
    places(n).zip(1..).min_by_key(|p| p.0.abs_diff(high)).map_or(1, |p| p.1)
}

/// What stands on a card.
pub fn word(d: &Device, lies: Lies) -> String {
    let (off, on) = match d.kind.as_str() {
        "cover" | "valve" => ("Closed", "Open"),
        "lock" => ("Locked", "Unlocked"),
        "volume" => ("Muted", "On"),
        _ => ("Off", "On"),
    };
    match lies {
        _ if !d.available => "Offline".into(),
        Lies::Hand => off.into(),
        Lies::Table(None) => on.into(),
        Lies::Table(Some(100)) if on == "Open" => on.into(),
        Lies::Table(Some(high)) => match few(d).map(|n| (nearest(high, n), n)) {
            None => format!("{high}%"),
            Some((1, 2 | 3)) => "Low".into(),
            Some((2, 3)) => "Med".into(),
            Some((_, 2 | 3)) => "High".into(),
            Some((speed, n)) => format!("{speed} of {n}"),
        },
    }
}

/// The slider of the device for a card that lies this high. None: it has none.
pub fn slider(d: &Device, high: u8) -> Option<u8> {
    let (now, _) = tiles::level(d)?;
    let high = high.clamp(LEAST, 100);
    Some(match (few(d), d.only_tilt()) {
        (Some(1), _) => return None,
        // (rounded down, as Home Assistant names them: 33, 66, 100)
        (Some(n), _) => (100 * nearest(high, n) / n) as u8,
        (_, Some(t)) => {
            let closed = t.nearest_closed(now) as f32;
            // (one that lies on the table is not closed)
            t.snap((closed + (t.open as f32 - closed) * high.max(2) as f32 / 100.0).round() as u8)
        }
        _ => high,
    })
}

/// What brings a card into the hand, or onto the table without saying how high.
pub fn turned(id: &str, d: &Device, on: bool) -> Option<Action> {
    let level = tiles::level(d).is_some();
    Some(match d.kind.as_str() {
        _ if is_scene(id, d) => return on.then_some(Action::Press("run")),
        "light" | "switch" | "input_boolean" | "fan" | "humidifier" if on => Action::On,
        "light" | "switch" | "input_boolean" | "fan" | "humidifier" => Action::Off,
        "volume" if on && d.level == Some(0) => Action::Level(25),
        "volume" => Action::Mute(!on),
        "lock" => Action::Press(if on { "unlock" } else { "lock" }),
        "cover" | "valve" if level => Action::Level(match (on, d.only_tilt()) {
            (true, Some(t)) => t.open,
            (false, Some(t)) => t.nearest_closed(d.level.unwrap_or(0)),
            (on, None) => on as u8 * 100,
        }),
        "cover" | "valve" => Action::Press(if on { "open" } else { "close" }),
        _ => return None,
    })
}

/// The steps that bring a device to how it is now.
pub fn steps(id: &str, d: &Device) -> Vec<Step> {
    let all = choices(d);
    let one = |does: &str, value: Option<u8>| {
        let c = all.iter().find(|c| c.does == does)?;
        Some(Step { device: id.into(), does: does.into(), value: value.map(f64::from), name: d.name.clone(), label: c.label.clone() })
    };
    let lies = lies(d);
    if !d.available || is_scene(id, d) {
        return vec![];
    }
    let level = d.level.filter(|_| tiles::level(d).is_some());
    let want = match (d.kind.as_str(), lies) {
        ("light", Lies::Table(Some(b))) => vec![one("brightness", Some(b))],
        ("volume", Lies::Table(_)) => vec![one("unmute", None), one("level", level)],
        ("volume", Lies::Hand) if d.muted != Some(true) => vec![one("level", Some(0))],
        ("volume", Lies::Hand) => vec![one("mute", None)],
        ("fan", Lies::Table(Some(_))) => vec![one("level", level)],
        ("cover" | "valve", _) if level.is_some() => vec![one("level", level)],
        ("cover" | "valve", Lies::Hand) => vec![one("close", None)],
        ("cover" | "valve", _) => vec![one("open", None)],
        ("lock", Lies::Hand) => vec![one("lock", None)],
        ("lock", _) => vec![one("unlock", None)],
        (_, Lies::Hand) => vec![one("off", None)],
        _ => vec![one("on", None)],
    };
    want.into_iter().flatten().collect()
}

/// A name for the next card that is made of a table.
pub fn next_name<'a>(names: impl Iterator<Item = &'a str> + Clone) -> String {
    (1..).map(|n| format!("Scene {n}")).find(|n| !names.clone().any(|x| x == n)).unwrap_or_default()
}

/// The middle of a card, how it is turned, in degrees, and how far it is lifted: 0 it lies, 1 it is held.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub turn: f32,
    pub up: f32,
}

/// How far across the cards lie that were never moved, in the order of the page.
const FREE: [f32; 7] = [0.0, 40.0, 80.0, 20.0, 60.0, 100.0, 10.0];
/// How the cards on the table are turned, in the same order: nobody puts them down quite straight.
const ASKEW: [f32; 7] = [-2.2, 1.6, -0.9, 2.8, -1.7, 2.1, 0.8];

/// The table, with the hand along its lower edge. The middle of a card says how high it lies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Table {
    pub w: f32,
    pub h: f32,
    /// Speeds are marked at its right edge.
    pub marked: bool,
}

impl Table {
    /// How far the middles of the cards go from left to right.
    fn wide(&self) -> f32 {
        self.w - LEFT - if self.marked { RIGHT_MARKED } else { RIGHT }
    }

    /// Below this a card is in the hand.
    pub fn hand(&self) -> f32 {
        self.h - (self.h * 0.45).min(170.0)
    }

    /// Where the middle of the lowest card on the table is.
    fn low(&self) -> f32 {
        (self.hand() - CARD.1 / 2.0).max(TOP + 40.0).min(self.hand() - 1.0)
    }

    /// Where the middle of a card is that lies so high.
    pub fn y(&self, high: u8) -> f32 {
        TOP + (100 - high.min(100)) as f32 / 100.0 * (self.low() - TOP)
    }

    /// How high a card lies there. None: it is in the hand.
    pub fn high(&self, y: f32) -> Option<u8> {
        (y < self.hand()).then(|| (100.0 - (y - TOP) / (self.low() - TOP) * 100.0).round().clamp(LEAST as f32, 100.0) as u8)
    }

    pub fn across(&self, x: f32) -> u8 {
        ((x - LEFT) / self.wide() * 100.0).round().clamp(0.0, 100.0) as u8
    }

    /// Where a card can be dragged to.
    pub fn within(&self, x: f32, y: f32) -> (f32, f32) {
        let (w, h) = (CARD.0 / 2.0, CARD.1 / 2.0);
        (x.clamp(w, self.w - w), y.clamp(h, (self.h - h).max(h)))
    }

    /// The places of all cards of a page, in their order. `gone`: the one that is held with the mouse, the others
    /// in the hand move together.
    pub fn lay(&self, all: &[(Lies, Option<u8>)], gone: Option<usize>) -> Vec<Spot> {
        let n = all.iter().enumerate().filter(|(i, c)| c.0 == Lies::Hand && gone != Some(*i)).count();
        let half = (n.max(1) - 1) as f32 / 2.0;
        // (with many cards the fan gets no wider and no rounder)
        let step = ((self.w - 84.0) / (2.0 * half).max(1.0)).min(46.0);
        let turn = (18.0 / half.max(1.0)).min(5.2);
        let down = (14.0 / half.max(1.0).powi(2)).min(3.0);
        let mut held = 0;
        all.iter()
            .enumerate()
            .map(|(i, (lies, across))| match lies {
                Lies::Hand if gone == Some(i) => Spot { x: self.w / 2.0, y: self.h - HELD, turn: 0.0, up: 0.0 },
                Lies::Hand => {
                    let u = held as f32 - half;
                    held += 1;
                    Spot { x: self.w / 2.0 + u * step, y: self.h - HELD + u * u * down, turn: u * turn, up: 0.0 }
                }
                Lies::Table(high) => {
                    // (one that was never moved has its own place, whatever the others do)
                    let across = across.map_or(FREE[i % FREE.len()], f32::from);
                    Spot { x: LEFT + across.min(100.0) / 100.0 * self.wide(), y: self.y(high.unwrap_or(0)), turn: ASKEW[i % ASKEW.len()], up: 0.0 }
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::protocol::Tilt;

    fn d(kind: &str) -> Device {
        Device { kind: kind.into(), name: "X".into(), available: true, ..Default::default() }
    }

    fn with_level(kind: &str, level: u8) -> Device {
        Device { level: Some(level), can: ["level", "mute", "open", "close"].map(String::from).to_vec(), ..d(kind) }
    }

    #[test]
    fn what_is_on_lies_on_the_table() {
        let light = |on: bool| Device { on: Some(on), can_dim: true, brightness: Some(35), ..d("light") };
        assert_eq!((lies(&light(true)), lies(&light(false))), (Lies::Table(Some(35)), Lies::Hand));
        assert_eq!(word(&light(true), lies(&light(true))), "35%");
        let fan = Device { on: Some(true), steps: Some(3), ..with_level("fan", 66) };
        assert_eq!((word(&fan, lies(&fan)).as_str(), word(&fan, Lies::Table(Some(90))).as_str()), ("Med", "High"));
        // the lowest place on the table is its lowest speed, not off
        assert_eq!((slider(&fan, 1), slider(&fan, 60), slider(&fan, 100)), (Some(33), Some(66), Some(100)));
        let muted = Device { muted: Some(true), ..with_level("volume", 40) };
        assert_eq!((lies(&muted), lies(&with_level("volume", 40))), (Lies::Hand, Lies::Table(Some(40))));
        let lock = |s: &str| Device { state: Some(s.into()), ..d("lock") };
        assert_eq!((lies(&lock("locked")), lies(&lock("unlocked"))), (Lies::Hand, Lies::Table(None)));
        // 1% is still on
        assert_eq!((slider(&light(true), 0), lies(&with_level("cover", 1)), lies(&with_level("cover", 0))), (Some(1), Lies::Table(Some(1)), Lies::Hand));
        assert_eq!(lies(&Device { available: false, ..light(true) }), Lies::Hand);
        assert!(plays("light.x", &light(true)) && plays("btn:1", &d("macro")) && plays("pc:volume", &muted));
        assert!(!plays("camera.x", &d("camera")) && !plays("pc:sleep", &d("button")) && !plays("weather.x", &d("weather")));
    }

    #[test]
    fn speeds_are_spread_over_the_table() {
        let fan = |steps: u32, level: u8| Device { on: Some(level > 0), steps: Some(steps), ..with_level("fan", level) };
        let at = |steps: u32, level: u8| (lies(&fan(steps, level)), word(&fan(steps, level), lies(&fan(steps, level))));
        let table = |high: u8, word: &str| (Lies::Table(Some(high)), word.to_string());
        assert_eq!([33, 66, 100].map(|l| at(3, l)), [table(0, "Low"), table(50, "Med"), table(100, "High")]);
        assert_eq!([50, 100].map(|l| at(2, l)), [table(0, "Low"), table(100, "High")]);
        assert_eq!([16, 33, 100].map(|l| at(6, l)), [table(0, "1 of 6"), table(20, "2 of 6"), table(100, "6 of 6")]);
        assert_eq!((at(3, 0).0, at(1, 100), at(100, 40)), (Lies::Hand, (Lies::Table(None), "On".to_string()), table(40, "40%")));
        assert_eq!((slider(&fan(1, 100), 50), slider(&fan(100, 40), 7)), (None, Some(7)));
        // put down where it lies, it stays at its speed
        for n in 2..=20 {
            for i in 1..=n {
                let level = (100 * i / n) as u8;
                let Lies::Table(Some(high)) = lies(&fan(n, level)) else { panic!() };
                assert_eq!(slider(&fan(n, 100), high), Some(level), "{i} of {n}");
            }
        }
    }

    #[test]
    fn slats_are_highest_where_they_are_open() {
        let tilt = Some(Tilt { open: 50, closed: vec![0, 100], now: None, set: true, only: true });
        let at = |level: u8| Device { tilt: tilt.clone(), ..with_level("cover", level) };
        assert_eq!([0, 25, 50, 75, 100].map(|l| lies(&at(l))), [Lies::Hand, Lies::Table(Some(50)), Lies::Table(Some(100)), Lies::Table(Some(50)), Lies::Hand]);
        // it opens on the side where it is closed now
        assert_eq!((slider(&at(0), 50), slider(&at(100), 50), slider(&at(100), 100)), (Some(25), Some(75), Some(50)));
        assert_eq!((turned("cover.x", &at(80), false), turned("cover.x", &at(0), true)), (Some(Action::Level(100)), Some(Action::Level(50))));
        assert_eq!(turned("cover.x", &with_level("cover", 0), true), Some(Action::Level(100)));
    }

    #[test]
    fn a_table_becomes_steps() {
        let does = |d: &Device| steps("a", d).into_iter().map(|s| (s.does, s.value)).collect::<Vec<_>>();
        let light = |on: bool| Device { on: Some(on), can_dim: true, brightness: Some(35), ..d("light") };
        assert_eq!(does(&light(true)), [("brightness".to_string(), Some(35.0))]);
        assert_eq!(does(&light(false)), [("off".to_string(), None)]);
        assert_eq!(does(&with_level("cover", 0)), [("level".to_string(), Some(0.0))]);
        assert_eq!(does(&with_level("volume", 40)), [("unmute".to_string(), None), ("level".to_string(), Some(40.0))]);
        assert_eq!(does(&Device { state: Some("locked".into()), ..d("lock") }), [("lock".to_string(), None)]);
        assert!(does(&d("scene")).is_empty() && does(&Device { available: false, ..light(true) }).is_empty());
        assert!(steps("a", &light(true))[0].action().is_some());
        assert_eq!(next_name(["Scene 1", "Movie"].into_iter()), "Scene 2");
    }

    #[test]
    fn cards_have_their_places() {
        for (w, h) in [(362.0, 690.0), (276.0, 252.0), (706.0, 860.0)] {
            let t = Table { w, h, marked: false };
            assert!(t.y(100) < t.y(50) && t.y(50) < t.y(1) && t.y(1) < t.hand());
            for high in [1, 5, 20, 50, 77, 100] {
                assert!(t.high(t.y(high)).unwrap().abs_diff(high) <= 1);
            }
            assert_eq!((t.high(t.h - 60.0), t.high(0.0)), (None, Some(100)));
            assert!([0, 40, 100].iter().all(|a| t.across(LEFT + *a as f32 / 100.0 * (w - LEFT - RIGHT)) == *a));
            for n in [1, 2, 7, 10, 24] {
                let all = t.lay(&vec![(Lies::Hand, None); n], None);
                assert!(all.iter().all(|s| s.x >= 40.0 && s.x <= w - 40.0 && s.y <= h - 40.0 && s.turn.abs() < 24.0));
                assert!((all[0].x + all[n - 1].x - w).abs() < 0.1);
            }
        }
        let t = Table { w: 362.0, h: 690.0, marked: false };
        let some = t.lay(&[(Lies::Table(Some(100)), Some(50)), (Lies::Hand, None), (Lies::Table(None), None)], None);
        // each has a place of its own
        let full = t.lay(&[(Lies::Table(Some(100)), None); 7], None);
        assert!(full.iter().enumerate().all(|(i, a)| full[..i].iter().all(|b| (a.x - b.x).abs() > 20.0)));
        assert_eq!(t.lay(&[(Lies::Table(None), None); 30], None).len(), 30);
        assert_eq!((some[0].x, some[0].y, some[1].x), (200.0, 66.0, 181.0));
        // the others close the gap of the one that is held
        let hand = [(Lies::Hand, None); 3];
        let (two, held) = (t.lay(&hand[..2], None), t.lay(&hand, Some(1)));
        assert_eq!((held[0], held[2]), (two[0], two[1]));
    }

    #[test]
    fn a_page_has_its_own_colors() {
        let c = Colors { table: color("#1D3F66"), ..Default::default() };
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(text, r##"{"table":"#1d3f66"}"##);
        assert_eq!(serde_json::from_str::<Colors>(&text).unwrap(), c);
        assert_eq!(serde_json::from_str::<Colors>(r#"{"table":"red","hand":null}"#).unwrap(), Colors::default());
        assert_eq!((color("abcdef"), color("#abc"), color("+12345")), (Some(0xabcdef), None, None));
        // whatever the color is, what stands on it can be read
        for n in 0..4096u32 {
            let one = (n >> 8 & 15) * 0x110000 | (n >> 4 & 15) * 0x1100 | (n & 15) * 0x11;
            let c = Colors { table: Some(one), cards: Some(one), ..Default::default() };
            let (a, b) = c.felt(true);
            assert!(contrast(c.on_felt(true), a).min(contrast(c.on_felt(true), b)) >= 3.0, "{one:06x}");
            for lit in [true, false] {
                let (paper, ink) = c.paper(lit);
                assert!(contrast(ink, paper) >= 4.0, "{one:06x}");
            }
        }
    }
}
