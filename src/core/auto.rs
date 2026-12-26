//! Automations that somebody builds in Settings: what starts one, what has to be so as well, and its steps.
//! Here is what they consist of, what can be chosen for each part, and how they read. Following what happens is
//! in follow.rs, putting things back in undo.rs.

use crate::core::button::{choices, Choice, Number, Step};
use crate::core::home::{number, value, with_unit};
use crate::core::limit::typed;
use crate::core::pc::{Screen, Sound};
use crate::core::picture::{Levels, Preset, Way, STANDARD};
use crate::core::protocol::Device;
use crate::core::risk;
use crate::core::watch::{settled, words as two_words};
use chrono::NaiveTime;
use serde::{Deserialize, Serialize};

pub const MOST_RULES: usize = 200;
pub const MOST_PARTS: usize = 40;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rule {
    /// Never given out twice.
    pub id: u32,
    pub name: String,
    pub on: bool,
    /// Any of these starts it.
    pub when: Vec<Part>,
    /// Looked at when it starts: all of them have to be so, or with `any` one of them.
    pub ifs: Vec<Part>,
    pub any: bool,
    pub then: Vec<Part>,
    pub end: End,
    pub after: Vec<Part>,
}

/// What follows once it is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum End {
    /// Everything as it was before.
    #[default]
    Back,
    Leave,
    /// `after`.
    Then,
}

/// A trigger, a condition or a step. What of it counts depends on the kind.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Part {
    pub kind: String,
    /// A device, a monitor (empty: all of them), a camera, a button. A program and a sound device by name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// What it was called when it was chosen.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// "running", "above", "brightness", ...
    #[serde(skip_serializing_if = "String::is_empty")]
    pub is: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<f64>,
    /// "22:30"
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
    /// 0: Monday.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<u8>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The number of a preset, so that it may be renamed; 0: Standard. None: `levels`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub levels: Option<Levels>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    When,
    Ifs,
    Then,
    After,
}

impl Section {
    pub const ALL: [Section; 4] = [Section::When, Section::Ifs, Section::Then, Section::After];

    fn is_steps(self) -> bool {
        matches!(self, Section::Then | Section::After)
    }
}

/// What can be added.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    pub group: &'static str,
    pub icon: &'static str,
    pub label: &'static str,
    kind: &'static str,
    is: &'static str,
}

const fn k(group: &'static str, icon: &'static str, label: &'static str, kind: &'static str, is: &'static str) -> Kind {
    Kind { group, icon, label, kind, is }
}

const WHEN: [Kind; 12] = [
    k("Programs", "application-cog-outline", "A Program Is Running", "program", "running"),
    k("Programs", "application-outline", "A Program Is in Front", "program", "front"),
    k("Programs", "application-export", "A Program Closes", "program", "closes"),
    k("Programs", "fullscreen", "Something Is Full-Screen", "full", "on"),
    k("Programs", "fullscreen-exit", "Full-Screen Is Over", "full", "off"),
    k("This PC", "monitor-lock", "The PC Is Locked", "locked", "on"),
    k("This PC", "lock-open-variant-outline", "The PC Is Unlocked", "locked", "off"),
    k("This PC", "timer-sand", "Nobody Uses the PC", "idle", ""),
    k("This PC", "account-outline", "You Sign In", "signin", ""),
    k("This PC", "headphones", "A Sound Device Comes or Goes", "sound", "in"),
    k("Time and Home", "clock-outline", "A Time of Day", "time", ""),
    k("Time and Home", "home-outline", "A Home Device Changes", "device", ""),
];

const IFS: [Kind; 6] = [
    k("Conditions", "clock-outline", "The Time Is Between", "time", ""),
    k("Conditions", "calendar-week", "Certain Days", "days", ""),
    k("Conditions", "home-outline", "A Home Device", "device", ""),
    k("Conditions", "application-outline", "A Program", "program", "running"),
    k("Conditions", "monitor", "This PC", "pc", "locked"),
    k("Conditions", "headphones", "A Sound Device", "sound", "in"),
];

const THEN: [Kind; 18] = [
    k("Picture and Sound", "monitor-shimmer", "NVIDIA Picture", "nvidia", ""),
    k("Picture and Sound", "monitor-shimmer", "Windows Picture", "windows", ""),
    k("Picture and Sound", "restore", "Picture Back to Normal", "normal", "both"),
    k("Picture and Sound", "speaker", "Choose the Sound Output", "output", "all"),
    k("Picture and Sound", "microphone", "Choose the Microphone", "input", "all"),
    k("Picture and Sound", "volume-high", "Set the Volume", "volume", "to"),
    k("Picture and Sound", "volume-off", "Mute", "mute", "off"),
    k("Picture and Sound", "play-pause", "Play, Pause or Skip", "media", "play_pause"),
    k("Home", "home-outline", "Control a Home Device", "device", ""),
    k("Home", "gesture-tap", "Press One of Your Buttons", "button", ""),
    k("Home", "cctv", "Show a Camera", "camera", ""),
    k("Tell Me", "message-badge-outline", "Show a Notification", "note", ""),
    k("Tell Me", "bullhorn-outline", "Say Something", "say", ""),
    k("This PC", "monitor-off", "Monitors On or Off", "monitors", "off"),
    k("This PC", "monitor-lock", "Lock the PC", "lock", ""),
    k("This PC", "power", "Shut Down, Sleep or Restart", "power", "shut_down"),
    k("Timing", "timer-outline", "Wait", "wait", "seconds"),
    k("Timing", "stop-circle-outline", "Stop Here", "stop", ""),
];

pub fn kinds(section: Section) -> &'static [Kind] {
    match section {
        Section::When => &WHEN,
        Section::Ifs => &IFS,
        Section::Then | Section::After => &THEN,
    }
}

/// One of them by what it is. Its first kind, if there is no such one.
pub fn find(section: Section, kind: &str, is: &str) -> &'static Kind {
    let all = kinds(section);
    all.iter().find(|k| k.kind == kind && k.is == is).unwrap_or(&all[0])
}

pub fn icon(section: Section, p: &Part) -> &'static str {
    let of = || kinds(section).iter().filter(|k| k.kind == p.kind);
    of().find(|k| k.is == p.is).or(of().next()).map_or("help-circle-outline", |k| k.icon)
}

/// What there is to choose from.
#[derive(Debug, Clone, Default)]
pub struct World {
    /// Those with a window now.
    pub programs: Vec<String>,
    pub screens: Vec<Screen>,
    pub presets: Vec<Preset>,
    pub sound: Sound,
    /// Id, name with its room, and how it is.
    pub devices: Vec<(String, String, Device)>,
    pub buttons: Vec<(String, String)>,
    /// 10:30 PM instead of 22:30.
    pub twelve: bool,
}

/// What a line in the editor consists of.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    Word(String),
    /// What each is, and how it is called.
    Choice { key: Key, all: Vec<(String, String)>, now: usize },
    Number { value: Option<f64>, least: f64, most: f64, whole: bool, unit: String },
    Time { key: Key, value: String },
    Text { value: String, hint: &'static str },
    Days(Vec<u8>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Id,
    Is,
    From,
    To,
    Preset,
}

/// Chosen in the list of programs: one that does not run now.
pub const ANOTHER: &str = "?another";
const OWN_VALUES: &str = "own";
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

const PROGRAM: [(&str, &str); 4] = [("running", "is running"), ("front", "is in front"), ("closes", "closes"), ("leaves", "is no longer in front")];
const PROGRAM_IF: [(&str, &str); 4] = [("running", "is running"), ("not_running", "is not running"), ("front", "is in front"), ("not_front", "is not in front")];
const FULL: [(&str, &str); 2] = [("on", "something fills the screen"), ("off", "nothing fills the screen any more")];
const LOCKED: [(&str, &str); 2] = [("on", "locked"), ("off", "unlocked")];
const PLUGGED: [(&str, &str); 2] = [("in", "is plugged in"), ("out", "is unplugged")];
const PC: [(&str, &str); 5] = [
    ("locked", "is locked"),
    ("not_locked", "is not locked"),
    ("used", "is in use"),
    ("full", "is showing something full-screen"),
    ("not_full", "is not showing anything full-screen"),
];
const NORMAL: [(&str, &str); 3] = [("both", "NVIDIA and Windows"), ("nvidia", "NVIDIA"), ("windows", "Windows")];
const USES: [(&str, &str); 3] = [("all", "everything"), ("not_calls", "everything but calls"), ("calls", "calls only")];
const VOLUME: [(&str, &str); 3] = [("to", "to"), ("up", "up by"), ("down", "down by")];
const MUTE: [(&str, &str); 3] = [("off", "off"), ("on", "on"), ("over", "over")];
const MEDIA: [(&str, &str); 3] = [("play_pause", "Play or pause"), ("next", "Skip to the next"), ("previous", "Go back to the previous")];
const MONITORS: [(&str, &str); 2] = [("off", "off"), ("on", "on")];
const POWER: [(&str, &str); 5] = [("shut_down", "Shut down"), ("sleep", "Sleep"), ("restart", "Restart"), ("hibernate", "Hibernate"), ("sign_out", "Sign out")];
const UNITS: [(&str, &str); 3] = [("seconds", "seconds"), ("minutes", "minutes"), ("hours", "hours")];

/// Switches something to what it is not.
pub const TOGGLE: &str = "toggle";

/// All that a device can be told in a step.
pub fn commands(d: &Device) -> Vec<Choice> {
    let mut c = choices(d);
    let has = |does: &str| c.iter().any(|c| c.does == does);
    if has("on") && has("off") {
        c.insert(2, Choice { does: TOGGLE.into(), label: "Switch over".into(), number: None });
    }
    c
}

/// What can be so with a device: how it is kept, and how it is called. Empty: nothing that could be followed.
pub fn states(d: &Device) -> Vec<(String, String)> {
    let all = |s: &[(&str, &str)]| s.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
    let modes = || d.modes.iter().map(|m| (format!("mode:{}", m.id), m.name.to_lowercase())).collect::<Vec<_>>();
    let warmth = [("above", "above"), ("below", "below")];
    match d.kind.as_str() {
        "sensor" if d.unit.is_some() || value(d).is_some() => all(&warmth),
        "number" | "input_number" | "weather" => all(&warmth),
        "climate" => all(&warmth).into_iter().chain(modes()).collect(),
        "select" | "input_select" => modes(),
        "media_player" => all(&[("playing", "playing"), ("not:playing", "not playing")]),
        "vacuum" => all(&[("cleaning", "cleaning"), ("docked", "on its dock")]),
        "event" => all(&[("rings", "rings")]),
        kind => match two_words(d) {
            Some((active, rest)) => {
                let (a, r) = match kind {
                    "lock" => ("unlocked", "locked"),
                    "cover" | "valve" => ("open", "closed"),
                    _ => ("on", "off"),
                };
                // ("Turned on", "Opened")
                let short = |w: &str| match w {
                    "Opened" => "open".into(),
                    w => w.strip_prefix("Turned ").unwrap_or(w).to_lowercase(),
                };
                let ok = |w: &str| if w == "OK" { "all right".to_string() } else { short(w) };
                vec![(a.into(), ok(active)), (r.into(), ok(rest))]
            }
            None => vec![],
        },
    }
}

fn has_number(is: &str) -> bool {
    matches!(is, "above" | "below")
}

/// The number that can be compared.
fn measured(d: &Device) -> Option<f64> {
    match d.kind.as_str() {
        "climate" | "weather" => d.current,
        "number" | "input_number" => d.target,
        _ => value(d),
    }
}

/// Whether a device is in a state. None: it is not known.
pub fn device_is(d: &Device, is: &str, than: Option<f64>) -> Option<bool> {
    if !d.available {
        return None;
    }
    if has_number(is) {
        let (now, than) = (measured(d)?, than?);
        return Some(if is == "above" { now > than } else { now < than });
    }
    let now = settled(d)?;
    Some(match (is.strip_prefix("mode:"), is.strip_prefix("not:")) {
        (Some(mode), _) => now == mode,
        (_, Some(not)) => now != not,
        _ => now == is,
    })
}

// ---------------------------------------------------------------- times

/// "22:30", "10:30 pm", "7" or "7am" as it is kept.
pub fn read_time(text: &str) -> Option<String> {
    let t = text.trim().to_lowercase().replace(['.', ' '], "");
    let (t, half) = match (t.strip_suffix("am").or(t.strip_suffix('a')), t.strip_suffix("pm").or(t.strip_suffix('p'))) {
        (Some(t), _) => (t.to_string(), Some(0)),
        (_, Some(t)) => (t.to_string(), Some(12)),
        _ => (t, None),
    };
    let (h, m) = t.split_once(':').unwrap_or((&t, "0"));
    let (mut h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    if let Some(half) = half {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + half;
    }
    NaiveTime::from_hms_opt(h, m, 0).map(|t| t.format("%H:%M").to_string())
}

pub fn clock(time: &str, twelve: bool) -> String {
    match NaiveTime::parse_from_str(time, "%H:%M") {
        Ok(t) if twelve => t.format("%-I:%M %p").to_string(),
        _ => time.into(),
    }
}

/// Whether a time is in a span, which may go past midnight. The end does not belong to it.
pub fn between(now: NaiveTime, from: &str, to: &str) -> bool {
    let read = |t: &str| NaiveTime::parse_from_str(t, "%H:%M").unwrap_or_default();
    let (from, to) = (read(from), read(to));
    match from <= to {
        true => from <= now && now < to,
        false => now >= from || now < to,
    }
}

// ---------------------------------------------------------------- a part

/// A list, with what is chosen in it even if that is not there at the moment.
fn pick(key: Key, mut all: Vec<(String, String)>, now: &str, name: &str, ask: &str) -> Field {
    let at = all.iter().position(|a| a.0 == now);
    let now = at.unwrap_or_else(|| {
        let text = if now.is_empty() { ask.to_string() } else { format!("{} (not here)", if name.is_empty() { now } else { name }) };
        all.insert(0, (now.into(), text));
        0
    });
    Field::Choice { key, all, now }
}

fn few(key: Key, all: &[(&str, &str)], now: &str) -> Field {
    pick(key, all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), now, "", "Choose")
}

fn same(names: &[String]) -> Vec<(String, String)> {
    names.iter().map(|n| (n.clone(), n.clone())).collect()
}

fn whole(value: Option<f64>, least: f64, most: f64, unit: &str) -> Field {
    Field::Number { value, least, most, whole: true, unit: unit.into() }
}

impl Part {
    /// A new one, with what is usual.
    pub fn new(kind: &Kind, section: Section, w: &World) -> Part {
        let mut p = Part { kind: kind.kind.into(), is: kind.is.into(), ..Default::default() };
        match (kind.kind, section.is_steps()) {
            ("idle", _) => p.number = Some(10.0),
            ("time", _) => (p.from, p.to) = ((if section == Section::When { "22:00" } else { "18:00" }).into(), "23:30".into()),
            ("days", _) => p.days = vec![0, 1, 2, 3, 4],
            ("volume", _) => p.number = Some(40.0),
            ("power", _) => p.number = Some(10.0),
            ("wait", _) => p.number = Some(30.0),
            ("nvidia" | "windows", _) => p.levels = Some(Levels::default()),
            _ => {}
        }
        if section == Section::When && kind.kind != "time" {
            p.to.clear();
        }
        // (with one monitor there is nothing to choose)
        if let (true, [one]) = (matches!(kind.kind, "nvidia" | "windows" | "normal"), &w.screens[..]) {
            (p.id, p.name) = (one.id.clone(), one.name.clone());
        }
        p
    }

    pub fn way(&self) -> Option<Way> {
        Way::read(&self.kind)
    }

    /// Whether it lasts, so that it can be over again.
    pub fn lasts(&self) -> bool {
        match self.kind.as_str() {
            "program" => matches!(self.is.as_str(), "running" | "front"),
            "full" | "locked" => self.is == "on",
            "idle" => true,
            "sound" => self.is == "in",
            "device" => self.is != "rings",
            _ => false,
        }
    }

    /// How long a wait is.
    pub fn ms(&self) -> u64 {
        let unit = match self.is.as_str() {
            "minutes" => 60_000.0,
            "hours" => 3_600_000.0,
            _ => 1000.0,
        };
        (self.number.unwrap_or(1.0).clamp(0.0, 999.0) * unit) as u64
    }

    /// What a home device is told, as a step of a button.
    pub fn step(&self) -> Step {
        Step { device: self.id.clone(), does: self.is.clone(), value: self.number, name: self.name.clone(), ..Default::default() }
    }

    /// What is still missing. None: nothing.
    pub fn gap(&self, section: Section) -> Option<&'static str> {
        let needs = matches!(self.kind.as_str(), "program" | "sound" | "device" | "output" | "input" | "button" | "camera");
        match self.kind.as_str() {
            _ if needs && self.id.is_empty() => Some("Something is not chosen yet"),
            "device" if self.is.is_empty() => Some("Something is not chosen yet"),
            "device" if !section.is_steps() && has_number(&self.is) && self.number.is_none() => Some("A number is missing"),
            "note" | "say" if self.text.trim().is_empty() => Some("The text is missing"),
            "days" if self.days.is_empty() => Some("Choose at least one day"),
            _ => None,
        }
    }

    pub fn fields(&self, section: Section, w: &World) -> Vec<Field> {
        let word = |t: &str| Field::Word(t.into());
        let is = |all: &[(&str, &str)]| few(Key::Is, all, &self.is);
        let time = |key, value: &str| Field::Time { key, value: clock(value, w.twelve) };
        let device = |ok: fn(&Device) -> bool| {
            let all = w.devices.iter().filter(|d| ok(&d.2)).map(|d| (d.0.clone(), d.1.clone())).collect();
            pick(Key::Id, all, &self.id, &self.name, "Choose a Device")
        };
        let monitor = || {
            let all = std::iter::once((String::new(), "all monitors".to_string())).chain(w.screens.iter().map(|s| (s.id.clone(), s.name.clone()))).collect();
            pick(Key::Id, all, &self.id, &self.name, "")
        };
        let sound = |names: Vec<String>| pick(Key::Id, same(&names), &self.id, &self.id, "Choose a Device");
        let program = || {
            let mut all = same(&w.programs);
            if !self.id.is_empty() && !w.programs.contains(&self.id) {
                all.push((self.id.clone(), self.id.clone()));
                all.sort_by_key(|a| a.1.to_lowercase());
            }
            all.push((ANOTHER.into(), "Another program...".into()));
            pick(Key::Id, all, &self.id, &self.id, "Choose a Program")
        };
        let all_sound = || w.sound.outputs.iter().chain(&w.sound.inputs).cloned().collect::<Vec<_>>();
        match (section.is_steps(), self.kind.as_str()) {
            (false, "program") => vec![program(), is(if section == Section::When { &PROGRAM } else { &PROGRAM_IF })],
            (false, "full") => vec![is(&FULL)],
            (false, "locked") => vec![word("the PC is"), is(&LOCKED)],
            (false, "idle") => vec![word("nobody has used the PC for"), whole(self.number, 1.0, 600.0, "minutes")],
            (false, "signin") => vec![word("you sign in to Windows")],
            (false, "sound") => vec![sound(all_sound()), is(&PLUGGED)],
            (false, "time") if section == Section::When => vec![word("it is"), time(Key::From, &self.from)],
            (false, "time") => vec![word("the time is between"), time(Key::From, &self.from), word("and"), time(Key::To, &self.to)],
            (false, "days") => vec![word("it is"), Field::Days(self.days.clone())],
            (false, "pc") => vec![word("the PC"), is(&PC)],
            (false, "device") => {
                let mut out = vec![device(match section {
                    Section::When => |d| !states(d).is_empty(),
                    _ => |d| d.kind != "event" && !states(d).is_empty(),
                })];
                let d = w.device(&self.id);
                if self.id.is_empty() {
                    return out;
                }
                if self.is == "rings" {
                    out.push(word("rings"));
                    return out;
                }
                out.push(word(if section == Section::When && !has_number(&self.is) { "becomes" } else { "is" }));
                out.push(pick(Key::Is, d.map(states).unwrap_or_default(), &self.is, self.is.trim_start_matches("mode:"), "Choose"));
                if has_number(&self.is) {
                    let unit = d.and_then(|d| d.unit.clone()).unwrap_or_default();
                    out.push(Field::Number { value: self.number, least: -1_000_000.0, most: 1_000_000.0, whole: false, unit });
                }
                out
            }
            (true, "nvidia" | "windows") => {
                let way = self.way().unwrap_or(Way::Windows);
                let mut all = vec![(OWN_VALUES.to_string(), "these values".to_string()), ("0".into(), format!("{STANDARD} (preset)"))];
                all.extend(w.presets.iter().filter(|p| p.way == way).map(|p| (p.id.to_string(), format!("{} (preset)", p.name))));
                let now = self.preset.map_or(OWN_VALUES.to_string(), |p| p.to_string());
                vec![word(&format!("Set the {} picture on", way.name())), monitor(), word("to"), pick(Key::Preset, all, &now, "Deleted preset", "")]
            }
            (true, "normal") => vec![word("Set the picture back to normal on"), monitor(), word("for"), is(&NORMAL)],
            (true, "output") => vec![word("Play sound on"), sound(w.sound.outputs.clone()), word("for"), is(&USES)],
            (true, "input") => vec![word("Use the microphone"), sound(w.sound.inputs.clone()), word("for"), is(&USES)],
            (true, "volume") => vec![word("Set the volume"), is(&VOLUME), whole(self.number, 0.0, 100.0, "%")],
            (true, "mute") => vec![word("Turn the sound"), is(&MUTE)],
            (true, "media") => vec![is(&MEDIA)],
            (true, "device") => {
                let mut out = vec![device(|d| !commands(d).is_empty())];
                if self.id.is_empty() {
                    return out;
                }
                let c = w.device(&self.id).map(commands).unwrap_or_default();
                let number = c.iter().find(|c| c.does == self.is).and_then(|c| c.number.clone());
                let known = Step { label: String::new(), ..self.step() }.words("", None);
                let name = if self.text.is_empty() { known.trim_start_matches(&format!("{}: ", self.name)).to_string() } else { self.text.clone() };
                out.push(pick(Key::Is, c.into_iter().map(|c| (c.does, c.label)).collect(), &self.is, &name, "Choose"));
                match (number, self.number) {
                    (Some(n), v) => out.push(Field::Number { value: v, least: n.min, most: n.max, whole: n.whole, unit: n.unit }),
                    (None, Some(v)) => out.push(word(&number_text(v))),
                    _ => {}
                }
                out
            }
            (true, "button") => vec![word("Press"), pick(Key::Id, w.buttons.clone(), &self.id, &self.name, "Choose a Button")],
            (true, "camera") => vec![word("Show the camera"), device(|d| d.kind == "camera")],
            (true, "note") => vec![word("Show the notification"), Field::Text { value: self.text.clone(), hint: "What it says" }],
            (true, "say") => vec![word("Say"), Field::Text { value: self.text.clone(), hint: "What is read out" }],
            (true, "monitors") => vec![word("Turn all monitors"), is(&MONITORS)],
            (true, "lock") => vec![word("Lock the PC")],
            (true, "power") => vec![is(&POWER), word("after a warning of"), whole(self.number, 1.0, 60.0, "minutes")],
            (true, "wait") => vec![word("Wait"), Field::Number { value: self.number, least: 1.0, most: 999.0, whole: false, unit: String::new() }, is(&UNITS)],
            (true, "stop") => vec![word("Stop here, and leave out the steps below")],
            _ => vec![word("This is from a newer version of Windowsill")],
        }
    }

    /// Something was chosen in a list: the `at`th thing in the field `field`.
    pub fn choose(&mut self, section: Section, w: &World, field: usize, at: usize) {
        let Some(Field::Choice { key, all, .. }) = self.fields(section, w).into_iter().nth(field) else { return };
        let Some((what, label)) = all.into_iter().nth(at) else { return };
        match key {
            Key::Is => {
                self.is = what;
                if self.kind == "device" && section.is_steps() {
                    self.fit(section, w);
                } else if self.kind == "device" && !has_number(&self.is) {
                    self.number = None;
                }
            }
            Key::Preset => {
                self.preset = what.parse().ok();
                self.levels = self.preset.is_none().then(|| self.levels.unwrap_or_default());
            }
            Key::Id if what == self.id || what == ANOTHER => {}
            Key::Id => {
                (self.id, self.name) = (what, label);
                if self.kind == "device" {
                    self.fit(section, w);
                }
            }
            Key::From | Key::To => {}
        }
    }

    /// The command and its number, or the state, as far as the device has them; else the first it has.
    fn fit(&mut self, section: Section, w: &World) {
        let Some(d) = w.device(&self.id) else { return };
        if section.is_steps() {
            let all = commands(d);
            let Some(c) = all.iter().find(|c| c.does == self.is).or(all.first()) else { return };
            let had = self.number.filter(|v| c.does == self.is && c.number.as_ref().is_some_and(|n| fits(*v, n)));
            self.number = c.number.as_ref().map(|n| had.unwrap_or(n.usual));
            (self.is, self.text) = (c.does.clone(), c.label.clone());
        } else {
            let all = states(d);
            if !all.iter().any(|s| s.0 == self.is) {
                self.is = all.first().map(|s| s.0.clone()).unwrap_or_default();
            }
            self.number = has_number(&self.is).then(|| measured(d).map(f64::round)).flatten();
        }
    }

    /// Something was typed. Returns what is wrong with it.
    pub fn typed(&mut self, section: Section, w: &World, field: usize, text: &str) -> Result<(), String> {
        match self.fields(section, w).into_iter().nth(field) {
            Some(Field::Number { least, most, whole, unit, .. }) => match typed(text) {
                Ok(Some(v)) if (least..=most).contains(&v) && (!whole || v.fract() == 0.0) => {
                    self.number = Some(v);
                    Ok(())
                }
                _ if most > 100_000.0 => Err("Type a number".into()),
                _ => Err(format!("Type {} from {} to {}", if whole { "a whole number" } else { "a number" }, number(least), with_unit(&number(most), Some(&unit).filter(|u| !u.is_empty()).map(|u| u.as_str())))),
            },
            Some(Field::Time { key, .. }) => {
                let t = read_time(text).ok_or(if w.twelve { "Type a time such as 10:30 PM" } else { "Type a time such as 22:30" })?;
                *(if key == Key::To { &mut self.to } else { &mut self.from }) = t;
                Ok(())
            }
            Some(Field::Text { .. }) => {
                self.text = text.chars().filter(|c| !c.is_control()).take(500).collect();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub fn day(&mut self, day: u8) {
        match self.days.iter().position(|d| *d == day) {
            Some(i) => drop(self.days.remove(i)),
            None if day < 7 => self.days.push(day),
            None => {}
        }
        self.days.sort_unstable();
    }

    /// "the PC is locked"
    pub fn words(&self, section: Section, w: &World) -> String {
        let mut out = vec![];
        for f in self.fields(section, w) {
            out.push(match f {
                Field::Word(t) => t,
                Field::Choice { all, now, .. } if all[now].0.is_empty() && all[now].1.starts_with("Choose") => "...".into(),
                Field::Choice { all, now, .. } => all[now].1.clone(),
                Field::Number { value, unit, .. } => match value {
                    Some(v) if unit == "minutes" && v == 1.0 => "1 minute".into(),
                    Some(v) if unit.is_empty() => number(v),
                    Some(v) => with_unit(&number(v), Some(&unit)),
                    None => "?".into(),
                },
                Field::Time { value, .. } => value,
                Field::Text { value, .. } => format!("\"{}\"", value.trim()),
                Field::Days(d) => match d.len() {
                    0 => "no day".into(),
                    7 => "any day".into(),
                    _ => d.iter().filter_map(|d| DAYS.get(*d as usize)).copied().collect::<Vec<_>>().join(", "),
                },
            });
        }
        let levels = self.levels.filter(|_| section.is_steps() && self.preset.is_none());
        if let (Some(way), Some(l)) = (self.way(), levels) {
            let n = Levels::default();
            let mut what = vec![];
            if l.brightness != n.brightness {
                what.push(format!("brightness {}", l.brightness));
            }
            if l.contrast != n.contrast {
                what.push(format!("contrast {}", l.contrast));
            }
            if l.gamma != n.gamma {
                what.push(format!("gamma {:.2}", l.gamma));
            }
            if way == Way::Nvidia && l.vibrance != n.vibrance {
                what.push(format!("vibrance {}", l.vibrance));
            }
            out.pop();
            out.push(if what.is_empty() { "normal".into() } else { what.join(", ") });
        }
        if section.is_steps() && self.kind == "device" && out.len() > 1 {
            let mut what = out[1].to_string();
            if out.len() > 2 {
                what = what.strip_prefix("Set ").unwrap_or(&what).to_string();
            }
            return format!("{}: {} {}", out[0], lower(&what), out.get(2).cloned().unwrap_or_default()).trim_end().to_string();
        }
        out.join(" ")
    }

    /// What asks before it is done: the question, and the word on the button.
    pub fn question(&self, w: &World) -> Option<(String, &'static str)> {
        let (_, name, d) = w.devices.iter().find(|d| self.kind == "device" && d.0 == self.id)?;
        risk::question(d, name, &self.step().action()?)
    }
}

fn fits(v: f64, n: &Number) -> bool {
    (n.min..=n.max).contains(&v) && (!n.whole || v.fract() == 0.0)
}

fn number_text(v: f64) -> String {
    number(v)
}

fn lower(text: &str) -> String {
    let mut c = text.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

impl World {
    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.0 == id).map(|d| &d.2)
    }
}

// ---------------------------------------------------------------- the whole

impl Rule {
    pub fn title(&self) -> &str {
        match self.name.trim() {
            "" => "Automation",
            name => name,
        }
    }

    pub fn part(&self, s: Section) -> &Vec<Part> {
        match s {
            Section::When => &self.when,
            Section::Ifs => &self.ifs,
            Section::Then => &self.then,
            Section::After => &self.after,
        }
    }

    pub fn part_mut(&mut self, s: Section) -> &mut Vec<Part> {
        match s {
            Section::When => &mut self.when,
            Section::Ifs => &mut self.ifs,
            Section::Then => &mut self.then,
            Section::After => &mut self.after,
        }
    }

    /// Whether there is something to do when it is over.
    pub fn ends(&self) -> bool {
        self.when.iter().any(Part::lasts)
    }

    /// The sections that count.
    fn used(&self) -> impl Iterator<Item = (Section, &Part)> {
        let after = self.ends() && self.end == End::Then;
        Section::ALL.into_iter().filter(move |s| *s != Section::After || after).flat_map(|s| self.part(s).iter().map(move |p| (s, p)))
    }

    /// What is missing before it can be saved. None: nothing.
    pub fn gap(&self) -> Option<&'static str> {
        if self.when.is_empty() {
            return Some("Add at least one trigger");
        }
        if self.then.is_empty() {
            return Some("Add at least one step");
        }
        self.used().find_map(|(s, p)| p.gap(s))
    }

    pub fn needs_programs(&self) -> bool {
        self.when.iter().chain(&self.ifs).any(|p| p.kind == "program")
    }

    /// "When the PC is locked: Desk lamp: turn off. Put everything back when it is over."
    pub fn sentence(&self, w: &World) -> String {
        if self.when.is_empty() || self.then.is_empty() {
            return "Add at least one trigger and one step.".into();
        }
        let all = |s: Section, with: &str| self.part(s).iter().map(|p| p.words(s, w)).map(|t| if matches!(s, Section::Then | Section::After) { start_low(&t) } else { t }).collect::<Vec<_>>().join(with);
        let mut t = format!("When {}", all(Section::When, ", or when "));
        if !self.ifs.is_empty() {
            t += &format!(", but only if {}", all(Section::Ifs, if self.any { " or " } else { " and " }));
        }
        t += &format!(": {}.", all(Section::Then, ", then "));
        // (what is not chosen yet is "...")
        t = t.replace("....", "...");
        if self.ends() {
            match self.end {
                End::Back => t += " Put everything back when it is over.",
                End::Then if !self.after.is_empty() => t += &format!(" When it is over: {}.", all(Section::After, ", then ")),
                _ => {}
            }
        }
        t
    }

    /// For one that is new or was copied.
    pub fn is_empty(&self) -> bool {
        self.when.is_empty() && self.ifs.is_empty() && self.then.is_empty() && self.after.is_empty()
    }
}

/// Our own words in the middle of a sentence. The name of a device stays as it is.
fn start_low(t: &str) -> String {
    const OURS: [&str; 17] = [
        "Set ", "Play ", "Use ", "Turn ", "Press ", "Show ", "Say ", "Lock the ", "Shut ", "Sleep ", "Restart ", "Hibernate ", "Sign out ", "Wait ", "Stop here", "Skip ", "Go back ",
    ];
    if OURS.iter().any(|o| t.starts_with(o)) { lower(t) } else { t.into() }
}

// ---------------------------------------------------------------- up to version 0.16

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Old {
    on: bool,
    devices: Vec<String>,
    back: bool,
    minutes: u32,
}

impl Default for Old {
    fn default() -> Self {
        Old { on: false, devices: vec![], back: true, minutes: 10 }
    }
}

/// The four ready-made ones that there were. Only read.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Olds {
    lock: Old,
    away: Old,
    full: Old,
    start: Old,
}

impl Olds {
    /// Those that were on, as automations like all others.
    pub fn rules(self) -> Vec<Rule> {
        let of = |name: &str, kind: &str, is: &str, does: &str, o: Old| {
            (o.on && !o.devices.is_empty()).then(|| Rule {
                name: name.into(),
                on: true,
                when: vec![Part { kind: kind.into(), is: is.into(), number: (kind == "idle").then_some(o.minutes.max(1) as f64), ..Default::default() }],
                then: o.devices.into_iter().map(|id| Part { kind: "device".into(), id, is: does.into(), ..Default::default() }).collect(),
                end: if o.back { End::Back } else { End::Leave },
                ..Default::default()
            })
        };
        let all = [
            of("When I lock this PC", "locked", "on", "off", self.lock),
            of("When I am away from this PC", "idle", "", "off", self.away),
            of("When something is full-screen", "full", "on", "off", self.full),
            of("When I sign in to this PC", "signin", "", "on", self.start),
        ];
        all.into_iter().flatten().collect()
    }
}

/// The old ones only knew "off", which means "pause" for a speaker that can do that. And they had no names.
pub fn complete(p: &mut Part, name: &str, d: &Device) -> bool {
    if p.kind != "device" || !p.name.is_empty() {
        return false;
    }
    p.name = name.into();
    let can = |what: &str| d.can.iter().any(|c| c == what);
    if d.kind == "media_player" && can("play") && can("pause") {
        p.is = if p.is == "on" { "play" } else { "pause" }.into();
    }
    p.text = commands(d).into_iter().find(|c| c.does == p.is).map(|c| c.label).unwrap_or_default();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::demo::Demo;
    use crate::core::protocol::Mode;

    fn world() -> World {
        let device = |kind: &str| Device { kind: kind.into(), available: true, ..Default::default() };
        let sensor = Device { text: Some("71.6".into()), unit: Some("°F".into()), ..device("sensor") };
        let lamp = Device { can_dim: true, on: Some(true), ..device("light") };
        let heat = Device { modes: vec![Mode { id: "heat".into(), name: "Heat".into() }], current: Some(20.0), ..device("climate") };
        let d = |id: &str, name: &str, d: Device| (id.to_string(), name.to_string(), d);
        World {
            programs: vec!["Night Harbor".into(), "Web browser".into()],
            screens: vec![Screen { id: "a_1".into(), name: "Left".into(), ..Default::default() }, Screen { id: "b_2".into(), name: "Right".into(), ..Default::default() }],
            presets: vec![Preset { id: 7, name: "Games".into(), way: Way::Nvidia, levels: Levels::default() }],
            sound: Sound { outputs: vec!["Speakers".into(), "Headset".into()], inputs: vec!["Webcam".into()], ..Default::default() },
            devices: vec![
                d("l", "Desk lamp", lamp),
                d("t", "Office temperature", sensor),
                d("f", "Front door", Device { state: Some("locked".into()), ..device("lock") }),
                d("h", "Heating", heat),
                d("b", "Doorbell", device("event")),
            ],
            buttons: vec![("btn:1".into(), "Film time".into())],
            twelve: true,
        }
    }

    fn new(s: Section, label: &str, w: &World) -> Part {
        Part::new(kinds(s).iter().find(|k| k.label == label).unwrap_or_else(|| panic!("{label}")), s, w)
    }

    /// Chooses by what is written in the list.
    fn choose(p: &mut Part, s: Section, w: &World, field: usize, label: &str) {
        let Field::Choice { all, .. } = &p.fields(s, w)[field] else { panic!("{field} is no list") };
        let at = all.iter().position(|a| a.1 == label).unwrap_or_else(|| panic!("no {label} in {all:?}"));
        p.choose(s, w, field, at);
    }

    #[test]
    fn everything_that_can_be_added_reads_well() {
        let w = world();
        for s in Section::ALL {
            for k in kinds(s) {
                let p = Part::new(k, s, &w);
                assert!(!p.fields(s, &w).is_empty(), "{k:?}");
                assert!(!p.words(s, &w).contains("newer version"), "{k:?}");
                assert_eq!(crate::core::glyph::known(Some(k.icon), "x"), k.icon, "{k:?}");
                let text = serde_json::to_string(&p).unwrap();
                assert_eq!(serde_json::from_str::<Part>(&text).unwrap(), p);
            }
        }
    }

    #[test]
    fn one_for_a_game() {
        let w = world();
        let mut r = Rule { when: vec![new(Section::When, "A Program Is Running", &w)], then: vec![new(Section::Then, "NVIDIA Picture", &w)], ..Default::default() };
        assert_eq!(r.gap(), Some("Something is not chosen yet"));
        choose(&mut r.when[0], Section::When, &w, 0, "Night Harbor");
        choose(&mut r.then[0], Section::Then, &w, 1, "Left");
        assert_eq!(r.gap(), None);
        r.then[0].levels = Some(Levels { contrast: 65, ..Default::default() });
        assert_eq!(r.sentence(&w), "When Night Harbor is running: set the NVIDIA picture on Left to contrast 65. Put everything back when it is over.");
        choose(&mut r.then[0], Section::Then, &w, 3, "Games (preset)");
        assert_eq!((r.then[0].preset, r.then[0].levels), (Some(7), None));
        // it is another name, and then it is gone
        let mut w = w;
        w.presets[0].name = "Dark games".into();
        assert!(r.sentence(&w).contains("on Left to Dark games (preset)."));
        w.presets.clear();
        assert!(r.sentence(&w).contains("Deleted preset (not here)"));
    }

    #[test]
    fn devices_and_their_states() {
        let w = world();
        let mut p = new(Section::When, "A Home Device Changes", &w);
        assert_eq!(p.fields(Section::When, &w).len(), 1);
        choose(&mut p, Section::When, &w, 0, "Front door");
        assert_eq!(p.words(Section::When, &w), "Front door becomes unlocked");
        choose(&mut p, Section::When, &w, 0, "Office temperature");
        assert_eq!((p.is.as_str(), p.number), ("above", Some(72.0)));
        p.typed(Section::When, &w, 3, "75.5").unwrap();
        assert!(p.typed(Section::When, &w, 3, "warm").is_err());
        assert_eq!(p.words(Section::When, &w), "Office temperature is above 75.5°");
        assert_eq!(device_is(w.device("t").unwrap(), "above", p.number), Some(false));
        choose(&mut p, Section::When, &w, 0, "Doorbell");
        assert_eq!((p.words(Section::When, &w).as_str(), p.lasts(), p.number), ("Doorbell rings", false, None));
        let mut p = new(Section::Then, "Control a Home Device", &w);
        choose(&mut p, Section::Then, &w, 0, "Desk lamp");
        choose(&mut p, Section::Then, &w, 1, "Set brightness");
        p.typed(Section::Then, &w, 2, "30").unwrap();
        assert_eq!(p.typed(Section::Then, &w, 2, "130").unwrap_err(), "Type a whole number from 1 to 100%");
        assert_eq!(p.words(Section::Then, &w), "Desk lamp: brightness 30%");
        assert_eq!(p.question(&w), None);
        // not there at the moment
        assert!(p.words(Section::Then, &World::default()).starts_with("Desk lamp (not here): "), "{}", p.words(Section::Then, &World::default()));
        choose(&mut p, Section::Then, &w, 0, "Front door");
        choose(&mut p, Section::Then, &w, 1, "Unlock");
        assert_eq!(p.question(&w).unwrap().0, "Unlock Front door?");
        assert!(!device_is(w.device("f").unwrap(), "unlocked", None).unwrap());
    }

    #[test]
    fn all_devices_of_a_home_can_be_followed() {
        for (id, d) in Demo::default().devices() {
            let mut d = d.clone();
            d.available = true;
            for (is, _) in states(&d) {
                assert!(is == "rings" || has_number(&is) || device_is(&d, &is, Some(1.0)).is_some() || settled(&d).is_none(), "{id}: {is}");
            }
        }
    }

    #[test]
    fn times() {
        for (typed, kept) in [("22:30", "22:30"), ("10:30 pm", "22:30"), ("12 AM", "00:00"), ("12pm", "12:00"), ("7", "07:00"), ("7:05 a.m.", "07:05")] {
            assert_eq!(read_time(typed).as_deref(), Some(kept), "{typed}");
        }
        for bad in ["", "25:00", "13 pm", "0 am", "7:60", "soon"] {
            assert_eq!(read_time(bad), None, "{bad}");
        }
        assert_eq!((clock("22:30", true).as_str(), clock("07:05", false).as_str()), ("10:30 PM", "07:05"));
        let at = |t: &str| NaiveTime::parse_from_str(t, "%H:%M").unwrap();
        assert!(between(at("23:00"), "22:00", "06:00") && between(at("05:59"), "22:00", "06:00") && !between(at("06:00"), "22:00", "06:00"));
        assert!(between(at("18:00"), "18:00", "23:30") && !between(at("17:59"), "18:00", "23:30"));
    }

    #[test]
    fn the_old_ones_go_on() {
        let old: Olds = serde_json::from_str(r#"{"lock":{"on":true,"devices":["l","s"]},"away":{"on":false,"devices":["l"]},"full":{"on":true},"start":{"on":true,"devices":["l"],"minutes":5}}"#).unwrap();
        let mut r = old.rules();
        assert_eq!(r.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["When I lock this PC", "When I sign in to this PC"]);
        assert!(r.iter().all(|r| r.gap().is_none() && r.on));
        assert_eq!((r[0].end, r[0].ends(), r[1].ends()), (End::Back, true, false));
        let speaker = Device { kind: "media_player".into(), can: vec!["play".into(), "pause".into()], ..Default::default() };
        assert!(complete(&mut r[0].then[1], "Speaker", &speaker) && !complete(&mut r[0].then[1], "Speaker", &speaker));
        assert_eq!((r[0].then[1].is.as_str(), r[0].then[1].text.as_str()), ("pause", "Pause"));
    }

    #[test]
    fn days() {
        let mut p = new(Section::Ifs, "Certain Days", &world());
        p.day(5);
        p.day(0);
        assert_eq!(p.words(Section::Ifs, &world()), "it is Tue, Wed, Thu, Fri, Sat");
    }
}
