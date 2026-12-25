//! What the app remembers. The key is stored encrypted for the Windows user (src/app/sys.rs).

use crate::core::appearance::Appearance;
use crate::core::auto::{Olds, Rule};
use crate::core::button::Button;
use crate::core::limit::Limit;
use crate::core::live::Wish;
use crate::core::picture::Preset;
use crate::core::pc::Shared;
use crate::core::stack::Corner;
use crate::core::tiles::{Layout, Tile};
use crate::core::watch::When;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub connection: Connection,
    pub pins: Vec<Pin>,
    /// The popup, as designed in Settings.
    pub popup: Layout,
    /// The popup of version 0.4: only read, and turned into `popup`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tiles: Vec<Tile>,
    /// Opens and closes the popup: "Ctrl+Alt+H". Empty: none.
    pub shortcut: String,
    /// Devices whose changes are reported by a Windows notification.
    pub watched: BTreeMap<String, When>,
    /// Sensors that are reported when their number gets too low or too high.
    pub limits: BTreeMap<String, Limit>,
    /// Devices with a live card.
    pub live: BTreeMap<String, Wish>,
    /// Several commands behind one tile.
    pub buttons: Vec<Button>,
    /// Never given out twice either.
    pub last_button: u32,
    /// Where the popup was dragged to, while it stays open there.
    pub popup_at: Option<(i32, i32)>,
    /// Never given out twice: Windows remembers by it where the user put an icon.
    pub last_pin_id: u32,
    pub appearance: Appearance,
    pub updates: Updates,
    /// What Home Assistant may see of this PC, and do with it.
    pub pc: Shared,
    pub assistant: Assistant,
    /// Notifications wait while something is full-screen.
    pub quiet: Quiet,
    /// Where notifications are shown.
    pub notes: Notes,
    pub rules: Vec<Rule>,
    pub last_rule: u32,
    /// The ready-made ones up to version 0.16: only read, and turned into `rules`.
    #[serde(skip_serializing)]
    pub autos: Olds,
    pub door: Door,
    /// How loud a camera is, 0 to 100. Missing: 100.
    pub volumes: BTreeMap<String, u32>,
    /// Pictures of a monitor under a name.
    pub presets: Vec<Preset>,
    pub last_preset: u32,
}

/// Live video when somebody is at the door. All three are devices; empty: not chosen.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Door {
    pub bell: String,
    pub camera: String,
    pub light: String,
    /// None: the user has not said. Then it is on, unless Porchlight does the same on this PC.
    pub on: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Quiet {
    pub full_screen: bool,
}

impl Default for Quiet {
    fn default() -> Self {
        Quiet { full_screen: true }
    }
}

/// The stack of notifications: chosen as in Porchlight and Tapline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Notes {
    /// \\.\DISPLAY2, and its lasting id (core::monitor). Empty: the primary one.
    pub monitor: String,
    pub monitor_id: String,
    pub corner: Corner,
    /// As wide as a popup with so many columns.
    pub columns: usize,
}

impl Default for Notes {
    fn default() -> Self {
        Notes { monitor: String::new(), monitor_id: String::new(), corner: Corner::default(), columns: 4 }
    }
}

/// Where on the popup something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Bar {
    #[default]
    Off,
    Top,
    Bottom,
}

/// Talking to Home Assistant's assistant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Assistant {
    /// Opens it. Empty: none, unless the user chose one.
    #[serde(rename = "keys")]
    pub shortcut: String,
    /// Up to version 0.12, which came with one: only read.
    #[serde(rename = "shortcut", skip_serializing)]
    pub old_shortcut: String,
    /// Reads the answer to a spoken question out.
    pub aloud: bool,
    /// With the voice that the assistant has in Home Assistant, if it has one.
    pub home_voice: bool,
    /// Listens for "Okay Nabu", except while muted.
    pub wake: bool,
    pub muted: bool,
    /// The text box for it among the tiles.
    pub bar: Bar,
}

impl Default for Assistant {
    fn default() -> Self {
        Assistant { shortcut: String::new(), old_shortcut: String::new(), aloud: true, home_voice: true, wake: false, muted: false, bar: Bar::Off }
    }
}

impl Assistant {
    /// The shortcut that came with the older versions goes; one that the user chose stays.
    pub fn take_old(&mut self) {
        let old = std::mem::take(&mut self.old_shortcut);
        if self.shortcut.is_empty() && old != "Ctrl+Alt+Space" {
            self.shortcut = old;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Connection {
    /// "http://homeassistant.local:8123"
    pub address: String,
    /// Made once, 32 hex digits. Home Assistant knows this PC by it.
    pub pc_id: String,
    /// Encrypted.
    pub key: String,
    pub home: String,
    /// Certificates noted while pairing: host to SHA-256.
    pub certificates: BTreeMap<String, String>,
}

/// A room or a device with an icon of its own in the notification area.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Pin {
    /// One of these two is empty.
    pub room: String,
    pub device: String,
    pub id: u32,
    /// As last seen, to show the icon before Home Assistant has answered.
    pub name: String,
    pub icon: Option<String>,
    /// A left click does what the icon on a tile does, instead of opening the controls.
    pub click_acts: bool,
    /// Does what a left click does. Empty: none.
    pub shortcut: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Updates {
    /// 0 install by itself, 1 ask, 2 never look
    pub mode: i32,
    pub pre_releases: bool,
    /// Versions that did not start here.
    pub bad: Vec<String>,
}

impl Default for Updates {
    fn default() -> Self {
        Updates { mode: 1, pre_releases: crate::VERSION.starts_with("0."), bad: vec![] }
    }
}

impl Settings {
    /// Unreadable settings are kept aside as settings.bad.json, and the app starts afresh.
    pub fn load(file: &Path) -> Settings {
        let Ok(text) = std::fs::read_to_string(file) else {
            return Settings::default();
        };
        let mut s = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_else(|e| {
            log::error!("settings cannot be read ({e}); starting afresh");
            let _ = std::fs::copy(file, file.with_extension("bad.json"));
            Settings::default()
        });
        if !s.tiles.is_empty() {
            let old = std::mem::take(&mut s.tiles);
            if s.popup.is_empty() {
                s.popup = Layout::from_order(old);
            }
        }
        s.popup.tidy();
        s.assistant.take_old();
        s.take_old_autos();
        s
    }

    /// Written beside the old file and then put in its place, so there is always a whole one.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let new = file.with_extension("new");
        std::fs::write(&new, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(new, file)
    }

    pub fn paired(&self) -> bool {
        !self.connection.key.is_empty() && !self.connection.address.is_empty()
    }

    pub fn is_pinned(&self, room: &str) -> bool {
        !room.is_empty() && self.pins.iter().any(|p| p.room == room)
    }

    pub fn is_device_pinned(&self, device: &str) -> bool {
        !device.is_empty() && self.pins.iter().any(|p| p.device == device)
    }

    pub fn set_pinned(&mut self, room: &str, name: &str, icon: Option<&str>, on: bool) {
        self.put_pin(Pin { room: room.into(), name: name.into(), icon: icon.map(Into::into), ..Default::default() }, on);
    }

    pub fn set_device_pinned(&mut self, device: &str, name: &str, icon: &str, on: bool) {
        self.put_pin(Pin { device: device.into(), name: name.into(), icon: Some(icon.into()), ..Default::default() }, on);
    }

    fn put_pin(&mut self, pin: Pin, on: bool) {
        let there = |p: &Pin| (&p.room, &p.device) == (&pin.room, &pin.device);
        if !on {
            self.pins.retain(|p| !there(p));
        } else if !self.pins.iter().any(there) {
            self.last_pin_id = self.last_pin_id.max(100) + 1;
            self.pins.push(Pin { id: self.last_pin_id, ..pin });
        }
    }

    pub fn take_old_autos(&mut self) {
        for r in std::mem::take(&mut self.autos).rules() {
            self.add_rule(r);
        }
    }

    /// Returns its number.
    pub fn add_rule(&mut self, r: Rule) -> u32 {
        self.last_rule += 1;
        self.rules.push(Rule { id: self.last_rule, ..r });
        self.last_rule
    }

    pub fn rule(&self, id: u32) -> Option<&Rule> {
        self.rules.iter().find(|r| r.id == id)
    }

    pub fn button(&self, id: &str) -> Option<&Button> {
        self.buttons.iter().find(|b| b.id == id)
    }

    /// A button with nothing in it yet. Returns its id.
    pub fn new_button(&mut self) -> String {
        self.last_button += 1;
        let id = format!("btn:{}", self.last_button);
        self.buttons.push(Button { id: id.clone(), icon: crate::core::button::ICON.into(), ..Default::default() });
        id
    }

    pub fn pin(&self, id: u32) -> Option<&Pin> {
        self.pins.iter().find(|p| p.id == id)
    }

    pub fn pin_mut(&mut self, id: u32) -> Option<&mut Pin> {
        self.pins.iter_mut().find(|p| p.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip_and_odd_files() {
        let dir = std::env::temp_dir().join(format!("windowsill-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        assert_eq!(Settings::load(&file), Settings::default());
        let mut s = Settings::default();
        s.connection.address = "http://ha:8123".into();
        s.set_pinned("r1", "Office", Some("mdi:desk"), true);
        s.set_pinned("r2", "Kitchen", None, true);
        s.save(&file).unwrap();
        assert_eq!(Settings::load(&file), s);
        std::fs::write(&file, r#"{"pins":[{"room":"x"}],"appearance":{"theme":"sepia","colors":"red"},"future":1}"#).unwrap();
        assert_eq!(Settings::load(&file).pins[0].room, "x");
        // the popup of version 0.4
        std::fs::write(&file, r#"{"tiles":[{"device":"a","size":"large","name":"A","icon":"fan"},{"device":"b","size":"small"}]}"#).unwrap();
        let s = Settings::load(&file);
        assert_eq!((s.tiles.len(), s.popup.tiles().count(), s.popup.tile("b").unwrap().col), (0, 2, 2));
        // the shortcut that older versions came with, one of the user's own, and the same chosen by now
        for (saved, now) in [(r#"{"shortcut":"Ctrl+Alt+Space"}"#, ""), (r#"{"shortcut":"Ctrl+Alt+J"}"#, "Ctrl+Alt+J"), (r#"{"keys":"Ctrl+Alt+Space"}"#, "Ctrl+Alt+Space")] {
            std::fs::write(&file, format!(r#"{{"assistant":{saved}}}"#)).unwrap();
            let s = Settings::load(&file);
            assert_eq!(s.assistant.shortcut, now);
            s.save(&file).unwrap();
            assert_eq!(Settings::load(&file).assistant.shortcut, now);
        }
        // the ready-made automations of version 0.16
        std::fs::write(&file, r#"{"autos":{"lock":{"on":true,"devices":["l"]},"away":{"on":false,"devices":["l"]}}}"#).unwrap();
        let s = Settings::load(&file);
        assert_eq!((s.rules.len(), s.rules[0].id, s.last_rule), (1, 1, 1));
        s.save(&file).unwrap();
        assert_eq!(Settings::load(&file), s);
        std::fs::write(&file, "{").unwrap();
        assert_eq!(Settings::load(&file), Settings::default());
        assert!(dir.join("settings.bad.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_pin_id_is_not_used_again() {
        let mut s = Settings::default();
        s.set_pinned("a", "A", None, true);
        let first = s.pins[0].id;
        s.set_pinned("a", "A", None, false);
        assert!(!s.is_pinned("a"));
        s.set_pinned("a", "A", None, true);
        assert!(s.pins[0].id > first);
        // a device beside the room; pinned again, it keeps what was set
        s.set_device_pinned("a", "Lamp", "lamp", true);
        s.pins[1].click_acts = true;
        s.set_device_pinned("a", "Lamp", "lamp", true);
        assert_eq!((s.pins.len(), s.pins[1].click_acts, s.is_device_pinned("a"), s.is_device_pinned("")), (2, true, true, false));
        s.set_device_pinned("a", "Lamp", "lamp", false);
        assert!(s.is_pinned("a") && !s.is_device_pinned("a"));
    }
}
