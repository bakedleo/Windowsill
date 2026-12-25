//! How things were before an automation (auto.rs) changed them, as the steps that bring that back.

use crate::core::auto::{commands, Part, TOGGLE};
use crate::core::pc::Facts;
use crate::core::picture::Way;
use crate::core::protocol::Device;
use crate::core::risk;
use serde::{Deserialize, Serialize};

/// Not one that can be chosen: the shutdown that was announced does not come.
pub const CANCEL: &str = "cancel";

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Kept {
    /// What was changed.
    pub key: String,
    pub back: Vec<Part>,
}

/// What a step is about to change, as it is now. Empty: nothing that could be put back.
pub fn before(step: &Part, facts: Option<&Facts>, device: Option<&Device>) -> Vec<Kept> {
    let one = |key: String, back: Part| vec![Kept { key, back: vec![back] }];
    let part = |kind: &str, is: &str| Part { kind: kind.into(), is: is.into(), ..Default::default() };
    let none = Facts::default();
    let f = facts.unwrap_or(&none);
    match step.kind.as_str() {
        "nvidia" | "windows" | "normal" => {
            let ways = match step.way() {
                Some(w) => vec![w],
                None => [Way::Nvidia, Way::Windows].into_iter().filter(|w| step.is == "both" || Way::read(&step.is) == Some(*w)).collect(),
            };
            let mut out = vec![];
            for s in f.screens.iter().filter(|s| step.id.is_empty() || s.id == step.id) {
                for way in &ways {
                    let (kind, now) = if *way == Way::Nvidia { ("nvidia", s.nvidia) } else { ("windows", s.windows) };
                    let Some(now) = now else { continue };
                    // (nothing of ours yet: what was there before may be a calibration)
                    let back = match s.changed {
                        true => Part { levels: Some(now), ..part(kind, "") },
                        false => part("normal", kind),
                    };
                    out.push(Kept { key: format!("{kind}:{}", s.id), back: vec![Part { id: s.id.clone(), name: s.name.clone(), ..back }] });
                }
            }
            out
        }
        "output" | "input" => {
            let Some(s) = &f.sound else { return vec![] };
            let (all, calls) = if step.kind == "output" { (&s.output, &s.output_calls) } else { (&s.input, &s.input_calls) };
            [("not_calls", all), ("calls", calls)]
                .into_iter()
                .filter(|(is, _)| step.is == "all" || step.is == *is)
                .filter_map(|(is, now)| {
                    let name = now.clone()?;
                    Some(Kept { key: format!("{}:{is}", step.kind), back: vec![Part { id: name.clone(), name, ..part(&step.kind, is) }] })
                })
                .collect()
        }
        "volume" => f.volume.map_or(vec![], |v| one("volume".into(), Part { number: Some(v as f64), ..part("volume", "to") })),
        "mute" => f.muted.map_or(vec![], |m| one("mute".into(), part("mute", if m { "off" } else { "on" }))),
        // (nobody wants them to go dark by themselves)
        "monitors" if step.is == "off" && f.monitors != Some(false) => one("monitors".into(), part("monitors", "on")),
        "power" => one("power".into(), part(CANCEL, &step.is)),
        "device" => device.map_or(vec![], |d| of_device(step, d)),
        _ => vec![],
    }
}

fn of_device(step: &Part, d: &Device) -> Vec<Kept> {
    let state = d.state.as_deref().unwrap_or("");
    let mut to: Vec<(String, Option<f64>)> = vec![];
    let mut add = |does: &str, value: Option<f64>| to.push((does.to_string(), value));
    let level = d.level.map(f64::from);
    let what = match (step.is.as_str(), d.kind.as_str()) {
        ("open" | "close" | "level" | "stop", "cover" | "valve") => {
            match (state, level) {
                ("closed", _) => add("close", None),
                (_, Some(l)) if d.can.iter().any(|c| c == "level") => add("level", Some(l)),
                ("open", _) => add("open", None),
                _ => {}
            }
            "place"
        }
        ("lock" | "unlock", _) => {
            match state {
                "locked" => add("lock", None),
                "unlocked" => add("unlock", None),
                _ => {}
            }
            "lock"
        }
        ("on" | "off" | TOGGLE | "brightness", kind) | ("level", kind @ "fan") => {
            match (d.on, kind) {
                (Some(true), "light") if d.brightness.is_some() => add("brightness", d.brightness.map(f64::from)),
                (Some(true), "fan") if level.is_some_and(|l| l > 0.0) => add("level", level),
                (Some(true), _) => add("on", None),
                (Some(false), _) => add("off", None),
                _ => {}
            }
            "power"
        }
        ("play" | "pause" | "stop" | "play_pause", _) => {
            match state {
                "playing" => add("play", None),
                "paused" | "idle" | "on" => add("pause", None),
                _ => {}
            }
            "play"
        }
        ("level", _) => {
            if level.is_some() {
                add("level", level);
            }
            "level"
        }
        ("mute" | "unmute", _) => {
            match d.muted {
                Some(m) => add(if m { "mute" } else { "unmute" }, None),
                None => {}
            }
            "mute"
        }
        ("target", _) => {
            if d.target.is_some() {
                add("target", d.target);
            }
            "target"
        }
        (is, _) if is.starts_with("mode:") => {
            if let Some(m) = &d.mode {
                add(&format!("mode:{m}"), None);
            }
            "mode"
        }
        _ => return vec![],
    };
    let can = commands(d);
    let back: Vec<Part> = to
        .into_iter()
        .filter(|(does, _)| can.iter().any(|c| c.does == *does))
        .map(|(is, number)| Part { kind: "device".into(), id: step.id.clone(), name: step.name.clone(), is, number, ..Default::default() })
        // (a door is never opened without a yes, and nobody is asked for this)
        .filter(|p| p.step().action().is_some_and(|a| risk::question(d, "", &a).is_none()))
        .collect();
    if back.is_empty() { vec![] } else { vec![Kept { key: format!("device:{}:{what}", step.id), back }] }
}

/// The first of each counts: that is how it was before all of it.
pub fn keep(all: &mut Vec<Kept>, new: Vec<Kept>) {
    for k in new {
        if !all.iter().any(|a| a.key == k.key) {
            all.push(k);
        }
    }
}

/// One automation is over. What another one has changed after it stays as that one wants it, and is put back
/// when that is over. Returns the steps for the rest.
pub fn over(kept: Vec<Kept>, later: &mut [&mut Vec<Kept>]) -> Vec<Part> {
    let mut out = vec![];
    for k in kept.into_iter().rev() {
        match later.iter_mut().find_map(|l| l.iter_mut().find(|o| o.key == k.key)) {
            Some(other) => other.back = k.back,
            None => out.extend(k.back),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::pc::{Screen, Sound};
    use crate::core::picture::Levels;

    fn part(kind: &str, id: &str, is: &str) -> Part {
        Part { kind: kind.into(), id: id.into(), is: is.into(), ..Default::default() }
    }

    fn device(d: Device, is: &str) -> Vec<(String, Option<f64>)> {
        before(&part("device", "x", is), None, Some(&d)).into_iter().flat_map(|k| k.back).map(|p| (p.is, p.number)).collect()
    }

    #[test]
    fn devices() {
        let d = |kind: &str, state: &str, can: &[&str]| Device { kind: kind.into(), available: true, state: Some(state.into()), can: can.iter().map(|c| c.to_string()).collect(), ..Default::default() };
        let one = |does: &str, v: Option<f64>| vec![(does.to_string(), v)];
        let lamp = Device { on: Some(true), can_dim: true, brightness: Some(40), ..d("light", "on", &[]) };
        assert_eq!(device(lamp.clone(), "off"), one("brightness", Some(40.0)));
        assert_eq!(device(Device { on: Some(false), ..lamp }, "brightness"), one("off", None));
        assert_eq!(device(d("media_player", "playing", &["play", "pause"]), "pause"), one("play", None));
        assert_eq!(device(d("media_player", "off", &["play", "pause"]), "play"), []);
        // a door that was unlocked stays locked; one that was locked is locked again
        assert_eq!(device(d("lock", "unlocked", &[]), "lock"), []);
        assert_eq!(device(d("lock", "locked", &[]), "unlock"), one("lock", None));
        let garage = |state: &str| Device { class: Some("garage".into()), ..d("cover", state, &["open", "close"]) };
        assert_eq!(device(garage("open"), "close"), []);
        assert_eq!(device(garage("closed"), "open"), one("close", None));
        assert_eq!(device(Device { level: Some(30), ..d("cover", "open", &["open", "close", "level"]) }, "close"), one("level", Some(30.0)));
        assert_eq!(device(d("scene", "", &[]), "run"), []);
    }

    #[test]
    fn this_pc() {
        let screen = |id: &str, changed| Screen { id: id.into(), nvidia: Some(Levels { contrast: 60, ..Default::default() }), windows: Some(Levels::default()), changed, ..Default::default() };
        let sound = Sound { output: Some("Speakers".into()), output_calls: Some("Headset".into()), ..Default::default() };
        let f = Facts { screens: vec![screen("a", true), screen("b", false)], sound: Some(sound), volume: Some(30), muted: Some(false), monitors: Some(true), ..Default::default() };
        let of = |p: Part| before(&p, Some(&f), None);
        let a = of(part("nvidia", "", ""));
        assert_eq!(a.iter().map(|k| k.key.as_str()).collect::<Vec<_>>(), ["nvidia:a", "nvidia:b"]);
        assert_eq!((a[0].back[0].levels.unwrap().contrast, a[1].back[0].kind.as_str(), a[1].back[0].is.as_str()), (60, "normal", "nvidia"));
        assert_eq!(of(part("normal", "a", "both")).len(), 2);
        assert_eq!(of(part("output", "Headset", "all")).iter().map(|k| k.back[0].id.as_str()).collect::<Vec<_>>(), ["Speakers", "Headset"]);
        assert_eq!(of(part("volume", "", "up"))[0].back[0].number, Some(30.0));
        assert_eq!(of(part("mute", "", "off"))[0].back[0].is, "on");
        assert_eq!(of(part("monitors", "", "on")), []);
        assert_eq!(of(part("wait", "", "")), []);
        assert_eq!(before(&part("volume", "", "to"), None, None), []);
    }

    #[test]
    fn two_that_change_the_same() {
        let kept = |key: &str, id: &str| Kept { key: key.into(), back: vec![part("output", id, "")] };
        let mut first = vec![];
        keep(&mut first, vec![kept("sound", "Speakers"), kept("volume", "30")]);
        keep(&mut first, vec![kept("sound", "Headset")]);
        assert_eq!(first.len(), 2);
        let mut second = vec![kept("sound", "Headset")];
        // the first one ends first: only what the second has not touched goes back
        let ids = |p: Vec<Part>| p.into_iter().map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(ids(over(first, &mut [&mut second])), ["30"]);
        assert_eq!(ids(over(second, &mut [])), ["Speakers"]);
    }
}
