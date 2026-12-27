//! What the app remembers. The key is stored encrypted for the Windows user (src/app/sys.rs).

use crate::core::appearance::Appearance;
use crate::core::auto::{Group, Rule};
use crate::core::button::Button;
use crate::core::limit::Limit;
use crate::core::live::Wish;
use crate::core::patch::Loose;
use crate::core::pc::Shared;
use crate::core::picture::Preset;
use crate::core::stack::Corner;
use crate::core::tiles::Layout;
use crate::core::watch::When;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// The sizes of the popup, in percent.
pub const SIZES: std::ops::RangeInclusive<u32> = 60..=130;
const SIZE_STEP: u32 = 5;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub connection: Connection,
    /// The popup, as designed in Settings.
    pub popup: Layout,
    /// How large the popup is on this PC, in percent. None: as large as Windows makes everything.
    pub popup_size: Option<u32>,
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
    /// Never given out twice.
    pub last_button: u32,
    /// Where the popup was dragged to, while it stays open there.
    pub popup_at: Option<(i32, i32)>,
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
    /// The groups of the automations, in their order.
    pub groups: Vec<Group>,
    /// They are shown as the Patch Bay, not as a list.
    pub patch_bay: bool,
    /// What lies on the Patch Bay without a cable.
    pub loose: Loose,
    /// The order of its cards on both sides, once somebody has moved one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cards: Option<[Vec<u32>; 2]>,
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
        Assistant { shortcut: String::new(), aloud: true, home_voice: true, wake: false, muted: false, bar: Bar::Off }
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Updates {
    /// 0 install by itself, 1 ask, 2 never look
    #[serde(rename = "install")]
    pub mode: i32,
    pub pre_releases: bool,
    /// Versions that did not start here.
    pub bad: Vec<String>,
}

impl Default for Updates {
    fn default() -> Self {
        Updates { mode: 0, pre_releases: crate::VERSION.starts_with("0."), bad: vec![] }
    }
}

impl Settings {
    /// Unreadable settings are kept aside as settings.bad.json, and the app starts afresh. What this version does
    /// not know goes from the file at once.
    pub fn load(file: &Path) -> Settings {
        let Ok(text) = std::fs::read_to_string(file) else {
            return Settings::default();
        };
        let mut s: Settings = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
            Ok(s) => s,
            Err(e) => {
                log::error!("settings cannot be read ({e}); starting afresh");
                let _ = std::fs::copy(file, file.with_extension("bad.json"));
                return Settings::default();
            }
        };
        // (up to 0.18 asking was the usual, and the file does not say who chose it: they install by themselves once)
        let old = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')).ok();
        if old.is_some_and(|v| v["updates"]["mode"] == 2) {
            s.updates.mode = 2;
        }
        s.popup.tidy();
        if serde_json::to_string_pretty(&s).is_ok_and(|now| now != text) {
            if let Err(e) = s.save(file) {
                log::warn!("settings cannot be written: {e}");
            }
        }
        s
    }

    /// Written beside the old file and then put in its place, so there is always a whole one.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let new = file.with_extension("new");
        std::fs::write(&new, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(new, file)
    }

    /// In percent.
    pub fn popup_size(&self) -> u32 {
        self.popup_size.unwrap_or(100).clamp(*SIZES.start(), *SIZES.end())
    }

    /// To the nearest step. True: it is another one now.
    pub fn set_popup_size(&mut self, percent: u32) -> bool {
        let to = ((percent + SIZE_STEP / 2) / SIZE_STEP * SIZE_STEP).clamp(*SIZES.start(), *SIZES.end());
        let other = to != self.popup_size();
        self.popup_size = (to != 100).then_some(to);
        other
    }

    pub fn paired(&self) -> bool {
        !self.connection.key.is_empty() && !self.connection.address.is_empty()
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_popup_has_a_size() {
        let mut s = Settings::default();
        assert_eq!(s.popup_size(), 100);
        assert!(s.set_popup_size(73) && s.popup_size() == 75 && !s.set_popup_size(76));
        assert!(s.set_popup_size(5) && s.popup_size() == 60);
        assert!(s.set_popup_size(500) && s.popup_size() == 130);
        assert!(s.set_popup_size(101) && s.popup_size.is_none());
        s.popup_size = Some(1000);
        assert_eq!(s.popup_size(), 130);
    }

    #[test]
    fn settings_survive_a_round_trip_and_odd_files() {
        let dir = std::env::temp_dir().join(format!("windowsill-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        assert_eq!(Settings::load(&file), Settings::default());
        let mut s = Settings::default();
        s.connection.address = "http://ha:8123".into();
        s.new_button();
        s.save(&file).unwrap();
        assert_eq!(Settings::load(&file), s);
        // (asking for updates: once it changes to installing them, and then it stays as it is set)
        for (old, new) in [(r#"{"updates":{"mode":1}}"#, 0), (r#"{"updates":{"mode":2}}"#, 2), (r#"{"updates":{"install":1}}"#, 1)] {
            std::fs::write(&file, old).unwrap();
            assert_eq!((Settings::load(&file).updates.mode, Settings::load(&file).updates.mode), (new, new));
        }
        // (what is not known goes from the file)
        std::fs::write(&file, r#"{"shortcut":"Ctrl+Alt+J","appearance":{"theme":"sepia","colors":"red"},"future":1}"#).unwrap();
        assert_eq!(Settings::load(&file).shortcut, "Ctrl+Alt+J");
        let now = std::fs::read_to_string(&file).unwrap();
        assert!(now.contains("Ctrl+Alt+J") && !now.contains("future"));
        std::fs::write(&file, "{").unwrap();
        assert_eq!(Settings::load(&file), Settings::default());
        assert!(dir.join("settings.bad.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
