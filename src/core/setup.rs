//! What somebody has set up, as a file: to keep, or to have the same on another PC of the home. The
//! connection is not in it, nor is what Home Assistant may see and do on this PC.

use crate::core::settings::Settings;
use serde_json::{json, Map, Value};

/// Raised only when an older version could not read the file any more.
const FORMAT: u64 = 1;
const LARGEST: usize = 4_000_000;
/// What goes over, as settings.json calls it.
const PARTS: [&str; 15] = ["popup", "pins", "buttons", "lastButton", "lastPinId", "shortcut", "watched", "limits", "appearance", "quiet", "autos", "rules", "lastRule", "presets", "lastPreset"];

pub const NOT_ONE: &str = "This is not a Windowsill setup file";

pub fn write(s: &Settings) -> String {
    let all = serde_json::to_value(s).unwrap_or_default();
    let mut setup: Map<String, Value> = PARTS.iter().filter_map(|k| Some((k.to_string(), all.get(k)?.clone()))).collect();
    setup.insert("assistant".into(), json!({"keys": s.assistant.shortcut, "aloud": s.assistant.aloud, "bar": s.assistant.bar}));
    // (whether it is on depends on what else the PC has)
    setup.insert("door".into(), json!({"bell": s.door.bell, "camera": s.door.camera, "light": s.door.light}));
    serde_json::to_string_pretty(&json!({"windowsillSetup": FORMAT, "version": crate::VERSION, "setup": setup})).unwrap_or_default()
}

/// `now` with what is in the file. The connection, the permissions and the microphone stay as they are here.
pub fn read(file: &[u8], now: &Settings) -> Result<Settings, &'static str> {
    if file.len() > LARGEST {
        return Err(NOT_ONE);
    }
    let text = std::str::from_utf8(file).map_err(|_| NOT_ONE)?;
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| NOT_ONE)?;
    match v["windowsillSetup"].as_u64() {
        None => return Err(NOT_ONE),
        Some(f) if f > FORMAT => return Err("This file is from a newer version of Windowsill. Update this one first"),
        _ => {}
    }
    let setup = v["setup"].as_object().ok_or(NOT_ONE)?;
    let mut all = serde_json::to_value(now).map_err(|_| NOT_ONE)?;
    for k in PARTS {
        if let Some(part) = setup.get(k) {
            all[k] = part.clone();
        }
    }
    for (of, k) in [("assistant", "keys"), ("assistant", "shortcut"), ("assistant", "aloud"), ("assistant", "bar"), ("door", "bell"), ("door", "camera"), ("door", "light")] {
        if let Some(part) = setup.get(of).and_then(|a| a.get(k)) {
            all[of][k] = part.clone();
        }
    }
    let mut s: Settings = serde_json::from_value(all).map_err(|_| "Something in this file cannot be read")?;
    // (a number that was given out here must not come again: Windows remembers icons by it)
    s.last_pin_id = s.last_pin_id.max(now.last_pin_id).max(s.pins.iter().map(|p| p.id).max().unwrap_or(0));
    s.last_preset = s.last_preset.max(now.last_preset).max(s.presets.iter().map(|p| p.id).max().unwrap_or(0));
    s.last_button = s.last_button.max(now.last_button);
    s.last_rule = s.last_rule.max(now.last_rule).max(s.rules.iter().map(|r| r.id).max().unwrap_or(0));
    s.take_old_autos();
    s.popup.tidy();
    s.assistant.take_old();
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::demo::Demo;

    #[test]
    fn the_setup_goes_over_and_the_connection_does_not() {
        let mut from = Demo::default().settings();
        from.connection.key = "SECRETKEY".into();
        from.connection.pc_id = "PCID".into();
        from.assistant.wake = true;
        from.assistant.bar = crate::core::settings::Bar::Top;
        from.assistant.shortcut = "Ctrl+Alt+Q".into();
        from.pc.force = true;
        from.door = crate::core::settings::Door { camera: "camera.x".into(), on: Some(true), ..Default::default() };
        from.presets.push(crate::core::picture::Preset { id: 4, name: "Night".into(), way: crate::core::picture::Way::Nvidia, levels: Default::default() });
        from.add_rule(crate::core::auto::Rule { name: "Evening".into(), on: true, ..Default::default() });
        let file = write(&from);
        for private in ["SECRETKEY", "PCID", "connection", "wake", "force"] {
            assert!(!file.contains(private), "{private}");
        }
        let mut here = Settings::default();
        here.connection.key = "mine".into();
        here.last_pin_id = 900;
        let got = read(file.as_bytes(), &here).unwrap();
        assert_eq!((&got.popup, &got.pins, &got.buttons), (&from.popup, &from.pins, &from.buttons));
        assert_eq!((&got.presets, &got.rules), (&from.presets, &from.rules));
        assert_eq!((got.door.camera.as_str(), got.door.on), ("camera.x", None));
        assert_eq!(got.assistant.bar, crate::core::settings::Bar::Top);
        assert_eq!((got.connection.key.as_str(), got.assistant.shortcut.as_str(), got.assistant.wake, got.pc.force, got.last_pin_id), ("mine", "Ctrl+Alt+Q", false, false, 900));
    }

    #[test]
    fn other_files_change_nothing() {
        let s = Settings::default();
        for bad in ["", "{}", "[1]", "{\"windowsillSetup\":1}", "{\"windowsillSetup\":99,\"setup\":{}}", "{\"windowsillSetup\":1,\"setup\":{\"pins\":5}}"] {
            assert!(read(bad.as_bytes(), &s).is_err(), "{bad}");
        }
        assert!(read(&[0xff, 0xfe], &s).is_err());
        assert_eq!(read(b"{\"windowsillSetup\":1,\"setup\":{}}", &s).unwrap(), s);
        // from version 0.16
        let old = read(br#"{"windowsillSetup":1,"setup":{"autos":{"full":{"on":true,"devices":["l"]}}}}"#, &s).unwrap();
        assert_eq!(old.rules.len(), 1);
    }
}
