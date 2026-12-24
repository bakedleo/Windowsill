//! Which devices report a change with a Windows notification, and what is worth one.

use crate::core::home::word;
use crate::core::protocol::Device;
use serde::{Deserialize, Serialize};

/// Of a device that is watched: which changes count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum When {
    /// Only to unlocked, open, on, ...
    Active,
    /// Only to locked, closed, off, ...
    Rest,
    #[default]
    #[serde(other)]
    Any,
}

/// The words for its two states. None: a device without two such states.
pub fn words(d: &Device) -> Option<(&'static str, &'static str)> {
    Some(match d.kind.as_str() {
        "lock" => ("Unlocked", "Locked"),
        "cover" | "valve" => ("Opened", "Closed"),
        "light" | "switch" | "fan" | "input_boolean" | "humidifier" => ("Turned on", "Turned off"),
        "binary_sensor" => match d.class.as_deref().unwrap_or("") {
            "door" | "window" | "garage_door" | "opening" => ("Opened", "Closed"),
            "lock" => ("Unlocked", "Locked"),
            "moisture" => ("Wet", "Dry"),
            "connectivity" => ("Connected", "Disconnected"),
            "plug" => ("Plugged in", "Unplugged"),
            "presence" => ("Home", "Away"),
            "battery" => ("Low", "Normal"),
            "problem" => ("Problem", "OK"),
            "motion" | "occupancy" | "moving" | "vibration" | "sound" | "smoke" | "gas" | "carbon_monoxide" | "tamper" => ("Detected", "Clear"),
            _ => ("On", "Off"),
        },
        _ => return None,
    })
}

/// Whether there is anything to watch: numbers change all the time, and scenes have no state.
pub fn can_watch(d: &Device) -> bool {
    words(d).is_some() || matches!(d.kind.as_str(), "climate" | "vacuum" | "select" | "input_select")
}

/// The state that counts. None: it is not known, or only on the way to the next one.
pub fn settled(d: &Device) -> Option<String> {
    if !d.available {
        return None;
    }
    let state = || d.state.clone().filter(|s| !matches!(s.as_str(), "" | "unknown" | "unavailable" | "opening" | "closing" | "locking" | "unlocking"));
    match d.kind.as_str() {
        "light" | "switch" | "fan" | "input_boolean" | "humidifier" => d.on.map(|on| if on { "on" } else { "off" }.into()),
        "select" | "input_select" => d.mode.clone(),
        "climate" => d.mode.clone().or_else(state),
        _ => state(),
    }
}

/// What to say about a change from one settled state to another. None: nothing.
pub fn news(d: &Device, when: When, from: &str, to: &str) -> Option<String> {
    if from == to {
        return None;
    }
    let Some((active, rest)) = words(d) else {
        let name = d.modes.iter().find(|m| m.id == to).map(|m| m.name.clone());
        return Some(name.unwrap_or_else(|| word(d)));
    };
    let side = match to {
        "unlocked" | "open" | "on" => When::Active,
        "locked" | "closed" | "off" => When::Rest,
        // (jammed, for one, is always worth knowing)
        _ => return Some(word(d)),
    };
    (when == When::Any || when == side).then(|| if side == When::Active { active } else { rest }.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::protocol::Mode;

    fn d(kind: &str, state: &str) -> Device {
        Device { kind: kind.into(), available: true, state: Some(state.into()), ..Default::default() }
    }

    #[test]
    fn only_what_was_asked_for_is_news() {
        let l = d("lock", "unlocked");
        assert_eq!(news(&l, When::Any, "locked", "unlocked").as_deref(), Some("Unlocked"));
        assert_eq!(news(&l, When::Active, "locked", "unlocked").as_deref(), Some("Unlocked"));
        assert_eq!(news(&l, When::Rest, "locked", "unlocked"), None);
        assert_eq!(news(&l, When::Any, "unlocked", "unlocked"), None);
        assert_eq!(news(&d("lock", "jammed"), When::Active, "locked", "jammed").as_deref(), Some("Jammed"));
        let door = Device { class: Some("door".into()), ..d("binary_sensor", "off") };
        assert_eq!(news(&door, When::Any, "on", "off").as_deref(), Some("Closed"));
    }

    #[test]
    fn states_on_the_way_do_not_count() {
        assert_eq!(settled(&d("lock", "unlocking")), None);
        assert_eq!(settled(&d("cover", "open")).as_deref(), Some("open"));
        assert_eq!(settled(&Device { available: false, ..d("cover", "open") }), None);
        assert_eq!(settled(&Device { on: Some(true), ..d("light", "") }).as_deref(), Some("on"));
    }

    #[test]
    fn modes_are_named() {
        let c = Device { modes: vec![Mode { id: "heat_cool".into(), name: "Heat/Cool".into() }], mode: Some("heat_cool".into()), ..d("climate", "heat_cool") };
        assert_eq!(news(&c, When::Any, "off", &settled(&c).unwrap()).as_deref(), Some("Heat/Cool"));
        assert!(can_watch(&c) && !can_watch(&d("sensor", "21")) && !can_watch(&d("scene", "")));
        assert_eq!(serde_json::from_str::<When>(r#""sometimes""#).unwrap(), When::Any);
    }
}
