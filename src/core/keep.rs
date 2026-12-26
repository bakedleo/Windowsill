//! How things are now, as the actions that bring that back: for "Remember" and "Put Back" in an automation (auto.rs).

use crate::core::auto::Part;
use crate::core::choose::commands;
use crate::core::pc::{Facts, Screen};
use crate::core::picture::Way;
use crate::core::protocol::Device;
use crate::core::risk;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Kept {
    /// What it is: the key of a `Thing`.
    pub key: String,
    pub back: Vec<Part>,
}

fn part(kind: &str, is: &str) -> Part {
    Part { kind: kind.into(), is: is.into(), ..Default::default() }
}

/// What an action changes, as keys of things that can be remembered.
pub fn changes(p: &Part, screens: &[Screen]) -> Vec<String> {
    match p.kind.as_str() {
        "nvidia" | "windows" | "normal" => {
            let ways = ["nvidia", "windows"].into_iter().filter(|w| p.kind == *w || p.kind == "normal" && (p.is == "both" || p.is == *w));
            ways.flat_map(|w| screens.iter().filter(|s| p.id.is_empty() || s.id == p.id).map(move |s| format!("{w}:{}", s.id))).collect()
        }
        "output" | "input" | "volume" | "mute" => vec![p.kind.clone()],
        // (a condition or a trigger has the kind too, but only an action has the name of a command)
        "device" if !p.text.is_empty() && !p.id.is_empty() => vec![format!("device:{}", p.id)],
        _ => vec![],
    }
}

/// How something is now. None: not known.
pub fn read(key: &str, facts: Option<&Facts>, device: Option<&Device>) -> Option<Kept> {
    let (kind, id) = key.split_once(':').unwrap_or((key, ""));
    let back = match kind {
        "device" => of_device(id, device?),
        "nvidia" | "windows" => {
            let s = facts?.screens.iter().find(|s| s.id == id)?;
            let way = Way::read(kind)?;
            let now = if way == Way::Nvidia { s.nvidia } else { s.windows }?;
            // (nothing of ours yet: what was there before may be a calibration)
            let back = if s.changed { Part { levels: Some(now), ..part(kind, "") } } else { part("normal", kind) };
            vec![Part { id: s.id.clone(), name: s.name.clone(), ..back }]
        }
        "output" | "input" => {
            let s = facts?.sound.as_ref()?;
            let (all, calls) = if kind == "output" { (&s.output, &s.output_calls) } else { (&s.input, &s.input_calls) };
            let one = |is: &str, now: &Option<String>| now.clone().map(|n| Part { id: n.clone(), name: n, ..part(kind, is) });
            [one("not_calls", all), one("calls", calls)].into_iter().flatten().collect()
        }
        "volume" => vec![Part { number: Some(facts?.volume? as f64), ..part("volume", "to") }],
        "mute" => vec![part("mute", if facts?.muted? { "off" } else { "on" })],
        _ => vec![],
    };
    (!back.is_empty()).then(|| Kept { key: key.into(), back })
}

/// Whether the state of a device can be brought back.
pub fn can_keep(d: &Device) -> bool {
    matches!(
        d.kind.as_str(),
        "light"
            | "switch"
            | "input_boolean"
            | "fan"
            | "humidifier"
            | "cover"
            | "valve"
            | "lock"
            | "media_player"
            | "climate"
            | "number"
            | "input_number"
            | "select"
            | "input_select"
            | "vacuum"
    ) && !commands(d).is_empty()
}

fn of_device(id: &str, d: &Device) -> Vec<Part> {
    if !d.available {
        return vec![];
    }
    let state = d.state.as_deref().unwrap_or("");
    let level = d.level.map(f64::from);
    let mode = || d.mode.as_ref().map(|m| (format!("mode:{m}"), None));
    let one = |does: &str| (does.to_string(), None);
    let mut to: Vec<(String, Option<f64>)> = vec![];
    match d.kind.as_str() {
        "light" | "switch" | "input_boolean" | "fan" | "humidifier" => match d.on {
            Some(true) => {
                match (d.brightness, level) {
                    (Some(b), _) => to.push(("brightness".into(), Some(b.into()))),
                    (None, Some(l)) if l > 0.0 && d.kind == "fan" => to.push(("level".into(), Some(l))),
                    _ => to.push(one("on")),
                }
                to.extend(mode());
            }
            Some(false) => to.push(one("off")),
            None => {}
        },
        "cover" | "valve" => {
            match (state, level) {
                // (one that only tilts may be closed two ways)
                ("closed", _) if d.only_tilt().is_none() => to.push(one("close")),
                (_, Some(l)) if d.can.iter().any(|c| c == "level") => to.push(("level".into(), Some(l))),
                ("closed", _) => to.push(one("close")),
                ("open", _) => to.push(one("open")),
                _ => {}
            }
            to.extend(d.tilt.as_ref().filter(|t| !t.only).and_then(|t| t.now).map(|l| ("tilt".into(), Some(l.into()))));
        }
        "lock" => match state {
            "locked" => to.push(one("lock")),
            "unlocked" => to.push(one("unlock")),
            _ => {}
        },
        "media_player" if state == "off" => to.push(one("off")),
        "media_player" => {
            to.extend(level.map(|l| ("level".into(), Some(l))));
            to.extend(d.muted.map(|m| one(if m { "mute" } else { "unmute" })));
            match state {
                "playing" => to.push(one("play")),
                "paused" | "idle" => to.push(one("pause")),
                _ => {}
            }
        }
        // (the temperature needs a mode that has one)
        "climate" => {
            to.extend(mode());
            to.extend(d.target.map(|t| ("target".into(), Some(t))));
        }
        "number" | "input_number" => to.extend(d.target.map(|t| ("target".into(), Some(t)))),
        "select" | "input_select" => to.extend(mode()),
        "vacuum" => match state {
            "cleaning" => to.push(one("start")),
            "docked" => to.push(one("dock")),
            _ => {}
        },
        _ => {}
    }
    let can = commands(d);
    to.into_iter()
        .filter(|(does, _)| can.iter().any(|c| c.does == *does))
        .map(|(is, number)| Part { kind: "device".into(), id: id.into(), is, number, ..Default::default() })
        // (a door is never opened without a yes, and nobody is asked for this)
        .filter(|p| p.step().action().is_some_and(|a| risk::question(d, "", &a).is_none()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::pc::Sound;
    use crate::core::picture::Levels;

    fn device(d: Device) -> Vec<(String, Option<f64>)> {
        read("device:x", None, Some(&d)).into_iter().flat_map(|k| k.back).map(|p| (p.is, p.number)).collect()
    }

    #[test]
    fn devices() {
        let d = |kind: &str, state: &str, can: &[&str]| Device {
            kind: kind.into(),
            available: true,
            state: Some(state.into()),
            can: can.iter().map(|c| c.to_string()).collect(),
            ..Default::default()
        };
        let one = |does: &str, v: Option<f64>| vec![(does.to_string(), v)];
        let lamp = Device { on: Some(true), can_dim: true, brightness: Some(40), ..d("light", "on", &[]) };
        assert!(can_keep(&lamp) && !can_keep(&d("scene", "", &[])) && !can_keep(&d("sensor", "", &[])));
        assert_eq!(device(lamp.clone()), one("brightness", Some(40.0)));
        assert_eq!(device(Device { on: Some(false), ..lamp.clone() }), one("off", None));
        assert_eq!(device(Device { available: false, ..lamp }), []);
        assert_eq!(device(d("media_player", "playing", &["play", "pause"])), one("play", None));
        // a door that was unlocked stays locked; one that was locked is locked again
        assert_eq!(device(d("lock", "unlocked", &[])), []);
        assert_eq!(device(d("lock", "locked", &[])), one("lock", None));
        let garage = |state: &str| Device { class: Some("garage".into()), ..d("cover", state, &["open", "close"]) };
        assert_eq!(device(garage("open")), []);
        assert_eq!(device(garage("closed")), one("close", None));
        assert_eq!(device(Device { level: Some(30), ..d("cover", "open", &["open", "close", "level"]) }), one("level", Some(30.0)));
        // blinds go back the way they were closed, and shutters get their slats back too
        let tilt = |only| Some(crate::core::protocol::Tilt { open: 50, closed: vec![0, 100], now: Some(100), set: true, only });
        let blinds = Device { level: Some(100), tilt: tilt(true), ..d("cover", "closed", &["open", "close", "level"]) };
        assert_eq!(device(blinds), one("level", Some(100.0)));
        let shutter = Device { level: Some(0), tilt: tilt(false), ..d("cover", "closed", &["open", "close", "level"]) };
        assert_eq!(device(shutter), [("close".to_string(), None), ("tilt".to_string(), Some(100.0))]);
    }

    #[test]
    fn this_pc() {
        let screen = |id: &str, changed| Screen {
            id: id.into(),
            nvidia: Some(Levels { contrast: 60, ..Default::default() }),
            windows: Some(Levels::default()),
            changed,
            ..Default::default()
        };
        let sound = Sound { output: Some("Speakers".into()), output_calls: Some("Headset".into()), ..Default::default() };
        let f = Facts { screens: vec![screen("a", true), screen("b", false)], sound: Some(sound), volume: Some(30), muted: Some(false), ..Default::default() };
        let of = |key: &str| read(key, Some(&f), None).map(|k| k.back).unwrap_or_default();
        assert_eq!(of("nvidia:a")[0].levels.unwrap().contrast, 60);
        assert_eq!((of("nvidia:b")[0].kind.as_str(), of("nvidia:b")[0].is.as_str()), ("normal", "nvidia"));
        assert_eq!(of("nvidia:gone"), []);
        assert_eq!(of("output").iter().map(|p| (p.id.as_str(), p.is.as_str())).collect::<Vec<_>>(), [("Speakers", "not_calls"), ("Headset", "calls")]);
        assert_eq!(of("input"), []);
        assert_eq!((of("volume")[0].number, of("mute")[0].is.as_str()), (Some(30.0), "on"));
        assert_eq!(read("volume", None, None), None);
        assert_eq!(changes(&part("nvidia", ""), &f.screens), ["nvidia:a", "nvidia:b"]);
        assert_eq!(changes(&Part { id: "a".into(), ..part("normal", "both") }, &f.screens), ["nvidia:a", "windows:a"]);
        assert_eq!(changes(&part("wait", ""), &f.screens), Vec::<String>::new());
    }
}
