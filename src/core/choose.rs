//! What can be chosen for the parts of an automation (auto.rs): the kinds of triggers, conditions and actions, the
//! fields of each, and how it reads on its card.

use crate::core::auto::{Again, Join, Part, Rule, Section, Slot, Thing};
use crate::core::button::{choices, Choice, Number, Step};
use crate::core::home::{number, value, with_unit};
use crate::core::keep;
use crate::core::limit::typed;
use crate::core::pc::{Screen, Sound};
use crate::core::picture::{Levels, Preset, Way, STANDARD};
use crate::core::protocol::Device;
use crate::core::risk;
use crate::core::watch::{settled, words as two_words};
use chrono::NaiveTime;

/// What can be added.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    pub group: &'static str,
    pub icon: &'static str,
    pub label: &'static str,
    pub kind: &'static str,
    is: &'static str,
}

const fn k(group: &'static str, icon: &'static str, label: &'static str, kind: &'static str, is: &'static str) -> Kind {
    Kind { group, icon, label, kind, is }
}

const PC: &str = "This PC";
const PICTURE: &str = "Picture and Sound";
pub const BLOCKS: &str = "Building Blocks";

const WHEN: [Kind; 11] = [
    k(PC, "application-outline", "Program", "program", "running"),
    k(PC, "fullscreen", "Full-Screen", "full", "on"),
    k(PC, "monitor-lock", "Lock", "locked", "on"),
    k(PC, "timer-sand", "Idle", "idle", ""),
    k(PC, "account-outline", "Sign In", "signin", ""),
    k("Sound", "headphones", "Output Device", "outdev", "in"),
    k("Sound", "microphone-plus", "Input Device", "indev", "in"),
    k("Sound", "speaker", "Default Output Changes", "defout", "sound"),
    k("Sound", "microphone", "Default Input Changes", "defin", "sound"),
    k("Home", "home-outline", "Home Device", "device", ""),
    k("Time", "clock-outline", "Time", "time", ""),
];

const IFS: [Kind; 12] = [
    k("Automation", "ray-start-arrow", "Triggered By", "trigger", ""),
    k(PC, "application-outline", "Program", "program", "running"),
    k(PC, "monitor", "PC State", "pc", "not_locked"),
    k("Sound", "headphones", "Output Device", "outdev", "in"),
    k("Sound", "microphone-plus", "Input Device", "indev", "in"),
    k("Sound", "speaker", "Default Output", "defout", "sound"),
    k("Sound", "microphone", "Default Input", "defin", "sound"),
    k("Home", "home-outline", "Home Device", "device", ""),
    k("Time", "clock-outline", "Time", "time", ""),
    k("Time", "calendar-week", "Days", "days", ""),
    k(BLOCKS, "gate-or", "Any of These", "any", ""),
    k(BLOCKS, "gate-nor", "None of These", "not", ""),
];

const DO: [Kind; 26] = [
    k(PICTURE, "monitor-shimmer", "NVIDIA Picture", "nvidia", ""),
    k(PICTURE, "monitor-shimmer", "Windows Picture", "windows", ""),
    k(PICTURE, "backup-restore", "Reset Picture", "normal", "both"),
    k(PICTURE, "speaker", "Sound Output", "output", "all"),
    k(PICTURE, "microphone", "Microphone", "input", "all"),
    k(PICTURE, "volume-high", "Volume", "volume", "to"),
    k(PICTURE, "volume-off", "Mute", "mute", "off"),
    k(PICTURE, "play-pause", "Media", "media", "play_pause"),
    k("Remember", "content-save-outline", "Remember", "remember", ""),
    k("Remember", "restore", "Put Back", "back", ""),
    k("Home", "home-outline", "Home Device", "device", ""),
    k("Home", "gesture-tap", "Popup Button", "button", ""),
    k("Home", "cctv", "Camera", "camera", ""),
    k("Tell Me", "message-badge-outline", "Notification", "note", ""),
    k("Tell Me", "bullhorn-outline", "Say Something", "say", ""),
    k(PC, "monitor-off", "Monitors", "monitors", "off"),
    k(PC, "monitor-lock", "Lock", "lock", ""),
    k(PC, "power", "Power", "power", "shut_down"),
    k(BLOCKS, "call-split", "If / Then / Else", "if", ""),
    k(BLOCKS, "arrow-decision-outline", "Choose", "choose", ""),
    k(BLOCKS, "source-branch", "At the Same Time", "same", ""),
    k(BLOCKS, "filter-outline", "Go On Only If", "only", ""),
    k(BLOCKS, "repeat", "Repeat", "repeat", "times"),
    k(BLOCKS, "timer-outline", "Wait", "wait", "seconds"),
    k(BLOCKS, "timer-sand", "Wait for Trigger", "await", ""),
    k(BLOCKS, "stop-circle-outline", "Stop", "stop", ""),
];

pub fn kinds(section: Section) -> &'static [Kind] {
    match section {
        Section::When => &WHEN,
        Section::Ifs => &IFS,
        Section::Do => &DO,
    }
}

pub fn icon(section: Section, p: &Part) -> &'static str {
    kinds(section).iter().find(|k| k.kind == p.kind).map_or("help-circle-outline", |k| k.icon)
}

/// The devices at home that can be chosen for it: id and name.
pub fn devices(section: Section, w: &World) -> Vec<(String, String)> {
    let part = Part { kind: "device".into(), ..Default::default() };
    match part.fields(section, w).into_iter().next().map(|f| f.what) {
        Some(What::Choice { all, .. }) => all.into_iter().filter(|a| !a.0.is_empty()).collect(),
        _ => vec![],
    }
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
    /// The triggers of the automation, by number.
    pub triggers: Vec<(String, String)>,
    /// Whether what one of them waits for lasts, and can be over.
    pub lasts: bool,
    /// What it remembers, and what it changes.
    pub remembers: Vec<String>,
    pub changes: Vec<String>,
}

/// Something to fill in, with its name above it.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub label: &'static str,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// What each is, and how it is called.
    Choice {
        key: Key,
        all: Vec<(String, String)>,
        now: usize,
    },
    Number {
        value: Option<f64>,
        least: f64,
        most: f64,
        whole: bool,
        unit: String,
    },
    Time {
        key: Key,
        value: String,
    },
    Text {
        value: String,
        hint: &'static str,
    },
    Days(Vec<u8>),
    /// What can be remembered: see `things`.
    Things,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Id,
    Is,
    From,
    To,
    Preset,
    By,
    Ends,
}

/// Chosen in the list of programs: one that does not run now.
pub const ANOTHER: &str = "?another";
const OWN_VALUES: &str = "own";
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
/// So many are shown of what a search finds.
const FOUND: usize = 24;

type Few = [(&'static str, &'static str)];
const PROGRAM: &Few = &[("running", "starts"), ("closes", "closes"), ("front", "comes to the front"), ("leaves", "is no longer in front")];
const PROGRAM_IF: &Few = &[("running", "is running"), ("not_running", "is not running"), ("front", "is in front"), ("not_front", "is not in front")];
const FULL: &Few = &[("on", "starts"), ("off", "ends")];
const LOCKED: &Few = &[("on", "is locked"), ("off", "is unlocked")];
const IDLE: &Few = &[("", "is not used"), ("back", "is used again")];
const PLUGGED: &Few = &[("in", "is plugged in"), ("out", "is unplugged")];
const PLUGGED_IF: &Few = &[("in", "is plugged in"), ("out", "is not plugged in")];
const DEFAULT_FOR: &Few = &[("sound", "Sound"), ("calls", "Calls")];
const PC_STATE: &Few =
    &[("locked", "is locked"), ("not_locked", "is unlocked"), ("used", "is in use"), ("full", "shows something full-screen"), ("not_full", "shows nothing full-screen")];
const NORMAL: &Few = &[("both", "NVIDIA and Windows"), ("nvidia", "NVIDIA"), ("windows", "Windows")];
const USES: &Few = &[("all", "Everything"), ("not_calls", "Everything but Calls"), ("calls", "Calls Only")];
const VOLUME: &Few = &[("to", "to"), ("up", "up by"), ("down", "down by")];
const MUTE: &Few = &[("off", "Mute"), ("on", "Unmute"), ("over", "Toggle")];
const MEDIA: &Few = &[("play_pause", "Play or Pause"), ("next", "Next"), ("previous", "Previous")];
const MONITORS: &Few = &[("off", "Turn Off"), ("on", "Turn On")];
const POWER: &Few = &[("shut_down", "Shut Down"), ("sleep", "Sleep"), ("restart", "Restart"), ("hibernate", "Hibernate"), ("sign_out", "Sign Out")];
const ENDS: &Few = &[("", "Go On"), ("stop", "Stop")];
const UNITS: &Few = &[("seconds", "Seconds"), ("minutes", "Minutes"), ("hours", "Hours")];
const REPEAT: &Few = &[("times", "a number of times"), ("while", "while"), ("until", "until")];

pub fn again(a: Again) -> &'static str {
    match a {
        Again::StartOver => "Start Over",
        Again::Ignore => "Ignore",
        Again::Wait => "Wait Its Turn",
    }
}

/// Switches something to what it is not.
pub const TOGGLE: &str = "toggle";

/// All that a device can be told in a step.
pub fn commands(d: &Device) -> Vec<Choice> {
    let mut c = choices(d);
    let has = |does: &str| c.iter().any(|c| c.does == does);
    if has("on") && has("off") {
        c.insert(2, Choice { does: TOGGLE.into(), label: "Toggle".into(), number: None });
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
fn pick(key: Key, mut all: Vec<(String, String)>, now: &str, name: &str, ask: &str) -> What {
    let at = all.iter().position(|a| a.0 == now);
    let now = at.unwrap_or_else(|| {
        let text = if now.is_empty() { ask.to_string() } else { format!("{} (not here)", if name.is_empty() { now } else { name }) };
        all.insert(0, (now.into(), text));
        0
    });
    What::Choice { key, all, now }
}

fn few(key: Key, all: &Few, now: &str) -> What {
    pick(key, all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), now, "", "Choose")
}

fn same(names: &[String]) -> Vec<(String, String)> {
    names.iter().map(|n| (n.clone(), n.clone())).collect()
}

fn word(all: &Few, now: &str) -> String {
    all.iter().find(|a| a.0 == now).map_or("...", |a| a.1).to_string()
}

/// How a trigger says that a device gets into a state.
fn verb(is: &str, label: &str) -> String {
    match (is, label) {
        ("above", _) => "goes above".into(),
        ("below", _) => "goes below".into(),
        ("rings", _) => "rings".into(),
        ("playing", _) => "starts playing".into(),
        ("not:playing", _) => "stops playing".into(),
        ("cleaning", _) => "starts cleaning".into(),
        ("docked", _) => "is back on its dock".into(),
        (_, "on") => "turns on".into(),
        (_, "off") => "turns off".into(),
        (_, "open") => "opens".into(),
        (_, "closed") => "closes".into(),
        (_, "locked" | "unlocked") => format!("is {label}"),
        (_, label) => format!("becomes {label}"),
    }
}

/// The states of a device, as a trigger or a condition says it. `p`: with what it has, if that is another one.
fn said(p: &Part, d: &Device, section: Section) -> Vec<(String, String)> {
    let mut all = states(d);
    if section == Section::Ifs {
        all.retain(|s| s.0 != "rings");
    }
    if let Some(not) = p.is.strip_prefix("not:").filter(|_| !all.iter().any(|s| s.0 == p.is)) {
        let name = d.modes.iter().find(|m| m.id == not).map_or(not.to_string(), |m| m.name.to_lowercase());
        all.push((p.is.clone(), format!("not {name}")));
    }
    all.into_iter().map(|(is, l)| if section == Section::When { (is.clone(), verb(&is, &l)) } else { (is, format!("is {l}")) }).collect()
}

fn list_word(section: Section, all: &[Part], w: &World) -> String {
    // (names stay as they are)
    let named = |p: &Part| !p.called.is_empty() || !p.id.is_empty() && !matches!(p.kind.as_str(), "defout" | "defin") || p.kind == "days";
    let title = |p: &Part| {
        let t = p.title(section, w);
        if named(p) {
            t
        } else {
            t[..1].to_lowercase() + &t[1..]
        }
    };
    let titles: Vec<String> = all.iter().filter(|p| !p.off).map(title).collect();
    if titles.is_empty() {
        return "...".into();
    }
    titles.join(if section == Section::When { " or " } else { " and " })
}

impl Part {
    /// A new one, with what is usual.
    pub fn new(kind: &Kind, section: Section, w: &World) -> Part {
        let mut p = Part { kind: kind.kind.into(), is: kind.is.into(), ..Default::default() };
        match kind.kind {
            "idle" => p.number = Some(10.0),
            "time" if section == Section::When => p.from = "22:00".into(),
            "time" => (p.from, p.to) = ("18:00".into(), "23:30".into()),
            "days" => p.days = vec![0, 1, 2, 3, 4],
            "volume" => p.number = Some(40.0),
            "power" | "await" => p.number = Some(10.0),
            "wait" => p.number = Some(30.0),
            "repeat" => p.number = Some(3.0),
            "choose" => p.options = vec![Default::default()],
            "same" => p.options = vec![Default::default(); 2],
            "nvidia" | "windows" => p.levels = Some(Levels::default()),
            "trigger" => p.by = w.triggers.first().and_then(|t| t.0.parse().ok()).unwrap_or(0),
            _ => {}
        }
        // (with one monitor there is nothing to choose)
        if let (true, [one]) = (matches!(kind.kind, "nvidia" | "windows" | "normal"), &w.screens[..]) {
            (p.id, p.name) = (one.id.clone(), one.name.clone());
        }
        p
    }

    /// The same for one of the `devices`.
    pub fn of_device(section: Section, id: &str, w: &World) -> Part {
        let mut p = Part { kind: "device".into(), ..Default::default() };
        if let Some(Field { what: What::Choice { all, .. }, .. }) = p.fields(section, w).first() {
            let at = all.iter().position(|a| a.0 == id).unwrap_or(0);
            p.choose(section, w, 0, at);
        }
        p
    }

    /// What is still missing in it, without what is in its lists. None: nothing.
    pub fn gap(&self, section: Section) -> Option<&'static str> {
        let needs = matches!(self.kind.as_str(), "program" | "device" | "output" | "input" | "button" | "camera");
        match self.kind.as_str() {
            _ if self.off => None,
            _ if needs && self.id.is_empty() => Some("Something is not chosen yet"),
            "defout" | "defin" if section == Section::Ifs && self.id.is_empty() => Some("Something is not chosen yet"),
            "device" if self.is.is_empty() => Some("Something is not chosen yet"),
            "device" if section != Section::Do && has_number(&self.is) && self.number.is_none() => Some("A number is missing"),
            "note" | "say" if self.text.trim().is_empty() => Some("The text is missing"),
            "days" if self.days.is_empty() => Some("Choose at least one day"),
            "trigger" if self.by == 0 => Some("Choose a trigger"),
            "remember" if self.what.is_empty() => Some("Choose what to remember"),
            "await" if self.when.is_empty() => Some("Add at least one trigger"),
            "any" | "not" | "if" | "only" if self.ifs.is_empty() => Some("Add at least one condition"),
            "repeat" if self.is != "times" && self.ifs.is_empty() => Some("Add at least one condition"),
            "choose" if self.options.iter().any(|o| o.ifs.is_empty()) => Some("Add at least one condition to each option"),
            "same" if self.options.iter().any(|o| o.then.is_empty()) => Some("Add at least one action to each branch"),
            _ => None,
        }
    }

    pub fn fields(&self, section: Section, w: &World) -> Vec<Field> {
        let f = |label: &'static str, what: What| Field { label, what };
        let is = |label: &'static str, all: &Few| f(label, few(Key::Is, all, &self.is));
        let time = |label, key, value: &str| f(label, What::Time { key, value: clock(value, w.twelve) });
        let whole = |label, least: f64, most: f64, unit: &str| f(label, What::Number { value: self.number, least, most, whole: true, unit: unit.into() });
        let device = |label, ok: &dyn Fn(&Device) -> bool| {
            let all = w.devices.iter().filter(|d| ok(&d.2)).map(|d| (d.0.clone(), d.1.clone())).collect();
            f(label, pick(Key::Id, all, &self.id, &self.name, "Choose a Device"))
        };
        let monitor = || {
            let all = std::iter::once((String::new(), "All Monitors".to_string())).chain(w.screens.iter().map(|s| (s.id.clone(), s.name.clone()))).collect();
            f("Monitor", pick(Key::Id, all, &self.id, &self.name, ""))
        };
        let sound = |names: &[String], any: bool| {
            let mut all = same(names);
            if any {
                all.insert(0, (String::new(), "Any Device".into()));
            }
            f("Device", pick(Key::Id, all, &self.id, &self.id, "Choose a Device"))
        };
        let program = || {
            let mut all = same(&w.programs);
            if !self.id.is_empty() && !w.programs.contains(&self.id) {
                all.push((self.id.clone(), self.id.clone()));
                all.sort_by_key(|a| a.1.to_lowercase());
            }
            all.push((ANOTHER.into(), "Another Program...".into()));
            f("Program", pick(Key::Id, all, &self.id, &self.id, "Choose a Program"))
        };
        let when = section == Section::When;
        match (section, self.kind.as_str()) {
            (Section::When, "full") => vec![is("When It", FULL)],
            (Section::When, "locked") => vec![is("When the PC", LOCKED)],
            (Section::When, "idle") if self.is == "back" => vec![is("When the PC", IDLE), whole("After Minutes Away", 1.0, 600.0, "")],
            (Section::When, "idle") => vec![is("When the PC", IDLE), whole("For Minutes", 1.0, 600.0, "")],
            (Section::When, "time") => vec![time("At", Key::From, &self.from)],
            (Section::When | Section::Ifs, "program") => vec![program(), if when { is("When It", PROGRAM) } else { is("State", PROGRAM_IF) }],
            (Section::When | Section::Ifs, "outdev" | "indev") => {
                let names = if self.kind == "outdev" { &w.sound.outputs } else { &w.sound.inputs };
                vec![sound(names, true), if when { is("When It", PLUGGED) } else { is("State", PLUGGED_IF) }]
            }
            (Section::When | Section::Ifs, "defout" | "defin") => {
                let names = if self.kind == "defout" { &w.sound.outputs } else { &w.sound.inputs };
                let mut d = sound(names, when);
                d.label = if when { "Changes To" } else { "Device" };
                vec![d, is("For", DEFAULT_FOR)]
            }
            (Section::When | Section::Ifs, "device") => {
                let mut out = vec![device("Device", &|d| states(d).iter().any(|s| when || s.0 != "rings"))];
                if self.id.is_empty() {
                    return out;
                }
                let d = w.device(&self.id);
                let all = d.map(|d| said(self, d, section)).unwrap_or_default();
                out.push(f(if when { "When It" } else { "State" }, pick(Key::Is, all, &self.is, self.is.trim_start_matches("mode:"), "Choose")));
                if has_number(&self.is) {
                    let unit = d.and_then(|d| d.unit.clone()).unwrap_or_default();
                    out.push(f("Value", What::Number { value: self.number, least: -1_000_000.0, most: 1_000_000.0, whole: false, unit }));
                }
                out
            }
            (Section::Ifs, "trigger") => {
                let by = if self.by == 0 { String::new() } else { self.by.to_string() };
                vec![f("Trigger", pick(Key::By, w.triggers.clone(), &by, "Deleted Trigger", "Choose a Trigger"))]
            }
            (Section::Ifs, "time") => vec![time("After", Key::From, &self.from), time("Before", Key::To, &self.to)],
            (Section::Ifs, "days") => vec![f("Days", What::Days(self.days.clone()))],
            (Section::Ifs, "pc") => vec![is("The PC", PC_STATE)],
            (Section::Do, "nvidia" | "windows") => {
                let way = self.way().unwrap_or(Way::Windows);
                let mut all = vec![(OWN_VALUES.to_string(), "Own Values".to_string()), ("0".into(), STANDARD.to_string())];
                all.extend(w.presets.iter().filter(|p| p.way == way).map(|p| (p.id.to_string(), p.name.clone())));
                let now = self.preset.map_or(OWN_VALUES.to_string(), |p| p.to_string());
                vec![monitor(), f("Preset", pick(Key::Preset, all, &now, "Deleted Preset", ""))]
            }
            (Section::Do, "normal") => vec![monitor(), is("Picture", NORMAL)],
            (Section::Do, "output") => vec![sound(&w.sound.outputs, false), is("For", USES)],
            (Section::Do, "input") => vec![sound(&w.sound.inputs, false), is("For", USES)],
            (Section::Do, "volume") => vec![is("Set", VOLUME), whole("Percent", 0.0, 100.0, "%")],
            (Section::Do, "mute") => vec![is("Action", MUTE)],
            (Section::Do, "media") => vec![is("Action", MEDIA)],
            (Section::Do, "remember") => vec![f("What", What::Things)],
            (Section::Do, "device") => {
                let mut out = vec![device("Device", &|d| !commands(d).is_empty())];
                if self.id.is_empty() {
                    return out;
                }
                let c = w.device(&self.id).map(commands).unwrap_or_default();
                let number = c.iter().find(|c| c.does == self.is).and_then(|c| c.number.clone());
                out.push(f("Action", pick(Key::Is, c.into_iter().map(|c| (c.does.clone(), c.title())).collect(), &self.is, &self.told(), "Choose")));
                if let Some(n) = number {
                    out.push(f("Value", What::Number { value: self.number, least: n.min, most: n.max, whole: n.whole, unit: n.unit }));
                }
                out
            }
            (Section::Do, "button") => vec![f("Button", pick(Key::Id, w.buttons.clone(), &self.id, &self.name, "Choose a Button"))],
            (Section::Do, "camera") => vec![device("Camera", &|d| d.kind == "camera")],
            (Section::Do, "note" | "say") => vec![f("Text", What::Text { value: self.text.clone(), hint: if self.kind == "say" { "What is read out" } else { "What it says" } })],
            (Section::Do, "monitors") => vec![is("Action", MONITORS)],
            (Section::Do, "power") => vec![is("Action", POWER), whole("Warn Minutes Before", 1.0, 60.0, "")],
            (Section::Do, "repeat") if self.is == "times" => vec![is("Repeat", REPEAT), whole("Times", 1.0, 100.0, "")],
            (Section::Do, "repeat") => vec![is("Repeat", REPEAT)],
            (Section::Do, "wait") => {
                let mut out = vec![f("Time", What::Number { value: self.number, least: 1.0, most: 999.0, whole: false, unit: String::new() }), is("Unit", UNITS)];
                if w.lasts || self.ends {
                    out.push(f("When the Trigger Is Over", few(Key::Ends, ENDS, if self.ends { "stop" } else { "" })));
                }
                out
            }
            (Section::Do, "await") => vec![whole("At Most Minutes", 1.0, 600.0, "")],
            _ => vec![],
        }
    }

    /// What a device is told, as it was called when that was chosen.
    fn told(&self) -> String {
        let known = Step { label: self.text.clone(), value: None, ..self.step() }.words("-", None);
        known.trim_start_matches("-: ").to_string()
    }

    /// Something was chosen in a list: the `at`th thing in the field `field`.
    pub fn choose(&mut self, section: Section, w: &World, field: usize, at: usize) {
        let Some(Field { what: What::Choice { key, all, .. }, .. }) = self.fields(section, w).into_iter().nth(field) else { return };
        let Some((what, label)) = all.into_iter().nth(at) else { return };
        match key {
            Key::Is => {
                self.is = what;
                if self.kind == "device" && section == Section::Do {
                    self.fit(section, w);
                } else if self.kind == "device" && !has_number(&self.is) {
                    self.number = None;
                }
            }
            Key::Preset => {
                self.preset = what.parse().ok();
                self.levels = self.preset.is_none().then(|| self.levels.unwrap_or_default());
            }
            Key::By => self.by = what.parse().unwrap_or(0),
            Key::Ends => self.ends = what == "stop",
            Key::Id if what == self.id || what == ANOTHER => {}
            Key::Id => {
                self.name = if what.is_empty() { String::new() } else { label };
                self.id = what;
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
        if section == Section::Do {
            let all = commands(d);
            let Some(c) = all.iter().find(|c| c.does == self.is).or(all.first()) else { return };
            let had = self.number.filter(|v| c.does == self.is && c.number.as_ref().is_some_and(|n| fits(*v, n)));
            self.number = c.number.as_ref().map(|n| had.unwrap_or(n.usual));
            (self.is, self.text) = (c.does.clone(), c.label.clone());
        } else {
            let all = said(&Part::default(), d, section);
            if !all.iter().any(|s| s.0 == self.is) {
                self.is = all.first().map(|s| s.0.clone()).unwrap_or_default();
            }
            self.number = has_number(&self.is).then(|| measured(d).map(f64::round)).flatten();
        }
    }

    /// Something was typed. Returns what is wrong with it.
    pub fn typed(&mut self, section: Section, w: &World, field: usize, text: &str) -> Result<(), String> {
        match self.fields(section, w).into_iter().nth(field).map(|f| f.what) {
            Some(What::Number { least, most, whole, unit, .. }) => match typed(text) {
                Ok(Some(v)) if (least..=most).contains(&v) && (!whole || v.fract() == 0.0) => {
                    self.number = Some(v);
                    Ok(())
                }
                _ if most > 100_000.0 => Err("Type a number".into()),
                _ => Err(format!(
                    "Type {} from {} to {}",
                    if whole { "a whole number" } else { "a number" },
                    number(least),
                    with_unit(&number(most), Some(&unit).filter(|u| !u.is_empty()).map(|u| u.as_str()))
                )),
            },
            Some(What::Time { key, .. }) => {
                let t = read_time(text).ok_or(if w.twelve { "Type a time such as 10:30 PM" } else { "Type a time such as 22:30" })?;
                *(if key == Key::To { &mut self.to } else { &mut self.from }) = t;
                Ok(())
            }
            Some(What::Text { .. }) => {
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

    /// To be remembered, or no longer.
    pub fn thing(&mut self, t: Thing) {
        match self.what.iter().position(|o| o.key == t.key) {
            Some(i) => drop(self.what.remove(i)),
            None => self.what.push(t),
        }
    }

    /// How it reads on its card: the name it was given, or what it is.
    pub fn title(&self, section: Section, w: &World) -> String {
        match self.called.trim() {
            "" => self.says(section, w),
            name => name.into(),
        }
    }

    /// The same in few words, for a card.
    pub fn brief(&self, section: Section, w: &World) -> String {
        if !self.called.trim().is_empty() {
            return self.title(section, w);
        }
        let on = match self.fields(section, w).first().map(|f| &f.what) {
            Some(What::Choice { all, now, .. }) if !self.id.is_empty() => format!(" on {}", all[*now].1),
            _ => String::new(),
        };
        let t = match (section, self.kind.as_str()) {
            (Section::Do, "volume") => {
                let way = match self.is.as_str() {
                    "up" => " Up",
                    "down" => " Down",
                    _ => "",
                };
                format!("Volume{way} {}%", self.number.map_or("...".into(), number))
            }
            (Section::Do, "nvidia" | "windows") => {
                let way = self.way().unwrap_or(Way::Windows).name();
                match self.preset {
                    None if self.picture() != STANDARD => format!("{way}{on}: {}", self.picture()),
                    None => format!("{way} Picture{on}: {STANDARD}"),
                    Some(id) => {
                        let name = w.presets.iter().find(|p| p.id == id).map_or(if id == 0 { STANDARD } else { "Deleted Preset" }, |p| p.name.as_str());
                        format!("{way} Picture{on}: {name}")
                    }
                }
            }
            (Section::When, "idle") => self.says(section, w).replacen("The PC is not used", "Not used", 1).replacen("The PC is used", "Used", 1),
            _ => self.says(section, w),
        };
        // (that it is not there, the card shows)
        if !t.contains(" (not here)") {
            return t;
        }
        let t = t.replace(" (not here)", "");
        match t.split_once(": ").filter(|_| section == Section::Do && self.kind == "device") {
            Some((name, does)) => format!("{name}: {}", does.split(['_', ' ']).map(capital).collect::<Vec<_>>().join(" ")),
            None => t,
        }
    }

    /// A condition in as few words as a box on a cable has room for.
    pub fn briefest(&self, w: &World) -> String {
        let clocks = || match &self.fields(Section::Ifs, w)[..] {
            [Field { what: What::Time { value: a, .. }, .. }, Field { what: What::Time { value: b, .. }, .. }, ..] => Some((a.replace(":00 ", " "), b.replace(":00 ", " "))),
            _ => None,
        };
        match self.kind.as_str() {
            _ if !self.called.trim().is_empty() => self.title(Section::Ifs, w),
            "time" => match clocks() {
                Some((a, b)) => {
                    // ("6 to 11 PM")
                    let a = match (a.split_once(' '), b.split_once(' ')) {
                        (Some((a, x)), Some((_, y))) if x == y => a.to_string(),
                        _ => a,
                    };
                    format!("{a} to {b}")
                }
                None => self.title(Section::Ifs, w),
            },
            "days" => match &self.days[..] {
                [0, 1, 2, 3, 4] => "Weekdays".into(),
                [5, 6] => "Weekends".into(),
                all if all.len() == 6 => format!("All but {}", (0..7).find(|d| !all.contains(d)).map_or("", |d| DAYS[d as usize])),
                _ => self.title(Section::Ifs, w),
            },
            "pc" => match self.is.as_str() {
                "locked" => "Locked".into(),
                "not_locked" => "Unlocked".into(),
                "used" => "In Use".into(),
                "full" => "Full-Screen".into(),
                "not_full" => "Not Full-Screen".into(),
                _ => self.title(Section::Ifs, w),
            },
            _ => self.brief(Section::Ifs, w),
        }
    }

    /// What it is about is not there any more. None: it is, or that is not known.
    fn lost(&self, w: &World) -> Option<String> {
        let name = if self.name.is_empty() { "This device" } else { &self.name };
        match self.kind.as_str() {
            "device" | "camera" if !self.id.is_empty() && !w.devices.is_empty() && w.device(&self.id).is_none() => Some(format!("{name} is no longer shared with this PC")),
            "button" if !self.id.is_empty() && !w.buttons.iter().any(|b| b.0 == self.id) => Some("This button was deleted".into()),
            "nvidia" | "windows" if self.preset.is_some_and(|id| id != 0 && !w.presets.iter().any(|p| p.id == id)) => Some("This preset was deleted".into()),
            _ => None,
        }
    }

    /// Why it cannot be done as it is: something is missing in it, or in what is in it. None: it can.
    pub fn trouble(&self, section: Section, w: &World) -> Option<String> {
        if self.off {
            return None;
        }
        let inside = |s: Slot| self.list(s)?.iter().find_map(|p| p.trouble(s.section(), w));
        self.gap(section).map(str::to_string).or_else(|| self.lost(w)).or_else(|| self.slots().into_iter().find_map(inside))
    }

    /// What it is, also if it was given a name.
    pub fn says(&self, section: Section, w: &World) -> String {
        let fields = self.fields(section, w);
        // what is written in the field: "..." if nothing is chosen
        let at = |i: usize| match fields.get(i).map(|f| &f.what) {
            Some(What::Choice { all, now, .. }) if all[*now].0.is_empty() && all[*now].1.starts_with("Choose") => "...".to_string(),
            Some(What::Choice { all, now, .. }) => all[*now].1.clone(),
            Some(What::Number { value: Some(v), unit, .. }) => with_unit(&number(*v), Some(unit).filter(|u| !u.is_empty()).map(|u| u.as_str())),
            Some(What::Time { value, .. }) => value.clone(),
            _ => "...".to_string(),
        };
        let minutes = |v: Option<f64>| if v == Some(1.0) { "1 minute".to_string() } else { format!("{} minutes", v.map_or("...".into(), number)) };
        let kind_name = || kinds(section).iter().find(|k| k.kind == self.kind).map_or("", |k| k.label).to_string();
        let on = || if self.id.is_empty() { "all monitors".to_string() } else { at(0) };
        let calls = || if self.is == "calls" { " for calls" } else { "" };
        let when = section == Section::When;
        match (section, self.kind.as_str()) {
            (Section::When, "full") => format!("Full-screen {}", at(0)),
            (Section::When, "locked") => format!("The PC {}", at(0)),
            (Section::When, "idle") if self.is == "back" => format!("The PC is used again after {}", minutes(self.number)),
            (Section::When, "idle") => format!("The PC is not used for {}", minutes(self.number)),
            (Section::When, "signin") => "You sign in to Windows".into(),
            (Section::When, "time") => format!("At {}", at(0)),
            (Section::When | Section::Ifs, "program" | "outdev" | "indev" | "device") => {
                let name = match (self.kind.as_str(), self.id.is_empty()) {
                    ("outdev", true) => "Any output device".into(),
                    ("indev", true) => "Any input device".into(),
                    (_, true) => return kind_name(),
                    _ => at(0),
                };
                let value = if fields.len() > 2 { format!(" {}", at(2)) } else { String::new() };
                format!("{name} {}{value}", at(1))
            }
            (Section::When | Section::Ifs, "defout" | "defin") => {
                let what = if self.kind == "defout" { "output" } else { "input" };
                match (when, self.id.is_empty()) {
                    (true, true) => format!("Default {what}{} changes", calls()),
                    (true, false) => format!("Default {what}{} changes to {}", calls(), at(0)),
                    _ => format!("Default {what}{} is {}", calls(), at(0)),
                }
            }
            (Section::Ifs, "trigger") => format!("Triggered by: {}", if self.by == 0 { "choose a trigger".into() } else { at(0) }),
            (Section::Ifs, "time") => format!("Between {} and {}", at(0), at(1)),
            (Section::Ifs, "days") => match self.days.len() {
                0 => "No day chosen".into(),
                7 => "Any day".into(),
                _ => self.days.iter().filter_map(|d| DAYS.get(*d as usize)).copied().collect::<Vec<_>>().join(", "),
            },
            (Section::Ifs, "pc") => format!("The PC {}", at(0)),
            (Section::Ifs, "any" | "not") => {
                let n = self.ifs.len();
                format!("{} of {n} condition{}", if self.kind == "any" { "Any" } else { "None" }, if n == 1 { "" } else { "s" })
            }
            (Section::Do, "nvidia" | "windows") => {
                let to = if self.preset.is_none() { self.picture() } else { at(1) };
                format!("Set {} picture on {} to {to}", self.way().unwrap_or(Way::Windows).name(), on())
            }
            (Section::Do, "normal") => format!("Reset {} picture on {}", at(1), on()),
            (Section::Do, "output" | "input") => {
                let what = if self.kind == "output" { "Play sound on" } else { "Use" };
                let of = if self.is == "all" { String::new() } else { format!(" ({})", at(1)) };
                if self.id.is_empty() {
                    kind_name()
                } else {
                    format!("{what} {}{of}", at(0))
                }
            }
            (Section::Do, "volume") => format!("Set volume {} {}", at(0), at(1)),
            (Section::Do, "mute") => {
                if self.is == "over" {
                    "Toggle mute".into()
                } else {
                    at(0)
                }
            }
            (Section::Do, "media") => format!("Media: {}", at(0)),
            (Section::Do, "remember") => match self.what.is_empty() {
                true => "Remember nothing yet".into(),
                false => format!("Remember {}", self.what.iter().map(|t| w.thing(t)).collect::<Vec<_>>().join(", ")),
            },
            (Section::Do, "back") => {
                if w.remembers.is_empty() {
                    "Put back: add Remember first".into()
                } else {
                    format!("Put back {}", w.remembers.join(", "))
                }
            }
            (Section::Do, "device") if self.id.is_empty() => kind_name(),
            (Section::Do, "device") => {
                let value = if fields.len() > 2 { format!(" {}", at(2)) } else { String::new() };
                format!("{}: {}{value}", at(0), at(1))
            }
            (Section::Do, "button") => {
                if self.id.is_empty() {
                    kind_name()
                } else {
                    format!("Press {}", at(0))
                }
            }
            (Section::Do, "camera") => {
                if self.id.is_empty() {
                    kind_name()
                } else {
                    format!("Show {}", at(0))
                }
            }
            (Section::Do, "note" | "say") => {
                let text = self.text.trim();
                format!("{}: {}", if self.kind == "say" { "Say" } else { "Notify" }, if text.is_empty() { "no text yet" } else { text })
            }
            (Section::Do, "monitors") => format!("Monitors: {}", at(0)),
            (Section::Do, "lock") => "Lock the PC".into(),
            (Section::Do, "power") => format!("{} after {}", at(0), minutes(self.number)),
            (Section::Do, "if") => {
                if self.ifs.is_empty() {
                    kind_name()
                } else {
                    format!("If {}", list_word(Section::Ifs, &self.ifs, w))
                }
            }
            (Section::Do, "choose") => match self.options.len() {
                1 => "Choose: 1 option".into(),
                n => format!("Choose between {n} options"),
            },
            (Section::Do, "same") => format!("Do {} things at the same time", self.options.len()),
            (Section::Do, "only") => {
                if self.ifs.is_empty() {
                    kind_name()
                } else {
                    format!("Go on only if {}", list_word(Section::Ifs, &self.ifs, w))
                }
            }
            (Section::Do, "repeat") if self.is == "times" => {
                if self.number == Some(1.0) {
                    "Repeat once".into()
                } else {
                    format!("Repeat {} times", at(1))
                }
            }
            (Section::Do, "repeat") => format!("Repeat {} {}", self.is, if self.ifs.is_empty() { "...".into() } else { list_word(Section::Ifs, &self.ifs, w) }),
            (Section::Do, "wait") => {
                let unit = word(UNITS, &self.is).to_lowercase();
                let ifs = if self.ifs.is_empty() { String::new() } else { format!(" if {}", list_word(Section::Ifs, &self.ifs, w)) };
                format!("Wait {} {}{ifs}", at(0), if self.number == Some(1.0) { unit.trim_end_matches('s') } else { &unit })
            }
            (Section::Do, "await") => format!("Wait for {}", if self.when.is_empty() { "a trigger".into() } else { list_word(Section::When, &self.when, w) }),
            (Section::Do, "stop") => "Stop this automation".into(),
            _ => "This is from a newer version of Windowsill".into(),
        }
    }

    /// "contrast 65"
    fn picture(&self) -> String {
        let (l, n) = (self.levels.unwrap_or_default(), Levels::default());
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
        if self.way() == Some(Way::Nvidia) && l.vibrance != n.vibrance {
            what.push(format!("vibrance {}", l.vibrance));
        }
        if what.is_empty() {
            STANDARD.into()
        } else {
            what.join(", ")
        }
    }

    /// What asks before it is done: the question, and the word on the button.
    pub fn question(&self, w: &World) -> Option<(String, &'static str)> {
        let (_, name, d) = w.devices.iter().find(|d| self.kind == "device" && d.0 == self.id)?;
        risk::question(d, name, &self.step().action()?)
    }

    /// What the chips of Remember are: what is chosen, what this automation changes and what else the PC has. With a
    /// search all that it finds. And whether each is chosen.
    pub fn things(&self, w: &World, search: &str) -> Vec<(Thing, bool)> {
        let chosen = |t: &Thing| self.what.iter().any(|o| o.key == t.key);
        let all = w.things();
        let search = search.trim().to_lowercase();
        if !search.is_empty() {
            let fits = |t: &Thing| search.split_whitespace().all(|s| t.name.to_lowercase().contains(s));
            return all.into_iter().filter(fits).take(FOUND).map(|t| (t.clone(), chosen(&t))).collect();
        }
        let mut out: Vec<Thing> = all.iter().filter(|t| w.changes.contains(&t.key)).cloned().collect();
        let mut add = |t: Thing| {
            if !out.iter().any(|o| o.key == t.key) {
                out.push(t);
            }
        };
        self.what.iter().for_each(|t| add(Thing { key: t.key.clone(), name: w.thing(t) }));
        all.into_iter().filter(|t| !t.key.starts_with("device:")).for_each(add);
        out.into_iter().map(|t| (t.clone(), chosen(&t))).collect()
    }
}

fn capital(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn fits(v: f64, n: &Number) -> bool {
    (n.min..=n.max).contains(&v) && (!n.whole || v.fract() == 0.0)
}

impl World {
    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.iter().find(|d| d.0 == id).map(|d| &d.2)
    }

    /// Everything that can be remembered.
    fn things(&self) -> Vec<Thing> {
        let t = |key: String, name: String| Thing { key, name };
        let mut out = vec![];
        for s in &self.screens {
            let of = if self.screens.len() == 1 { String::new() } else { format!(" on {}", s.name) };
            if s.nvidia.is_some() {
                out.push(t(format!("nvidia:{}", s.id), format!("NVIDIA Picture{of}")));
            }
            if s.windows.is_some() {
                out.push(t(format!("windows:{}", s.id), format!("Windows Picture{of}")));
            }
        }
        out.extend([("output", "Sound Output"), ("input", "Microphone"), ("volume", "Volume"), ("mute", "Mute")].map(|(k, n)| t(k.into(), n.into())));
        out.extend(self.devices.iter().filter(|d| keep::can_keep(&d.2)).map(|d| t(format!("device:{}", d.0), d.1.clone())));
        out
    }

    /// What it is called now.
    fn thing(&self, t: &Thing) -> String {
        self.things().into_iter().find(|o| o.key == t.key).map_or(t.name.clone(), |o| o.name)
    }

    /// For the parts of this automation: its triggers, and what it remembers and changes.
    pub fn of(mut self, r: &Rule) -> World {
        self.triggers = r.when.iter().map(|p| (p.no.to_string(), p.title(Section::When, &self))).collect();
        self.lasts = r.when.iter().any(|p| !p.off && p.lasts());
        let (mut remembers, mut changes): (Vec<Thing>, Vec<String>) = (vec![], vec![]);
        r.each(&mut |p| {
            for t in p.what.iter().filter(|t| !remembers.iter().any(|o| o.key == t.key)).cloned().collect::<Vec<_>>() {
                remembers.push(t);
            }
            changes.extend(keep::changes(p, &self.screens));
        });
        self.remembers = remembers.iter().map(|t| self.thing(t)).collect();
        self.changes = changes;
        self
    }
}

impl Rule {
    /// What is missing before it can be saved, and in which part (0: in the automation itself). None: nothing.
    pub fn gap(&self) -> Option<(u32, &'static str)> {
        if self.when.is_empty() {
            return Some((0, "Add at least one trigger"));
        }
        if self.then.is_empty() {
            return Some((0, "Add at least one action"));
        }
        if !self.can_join(self.joined()) {
            return Some((
                0,
                if self.join == Join::All { "Only one of these triggers can be a moment, such as a time" } else { "These triggers are only moments, so none of them can be over" },
            ));
        }
        let all = [(Section::When, &self.when), (Section::Ifs, &self.ifs), (Section::Do, &self.then)];
        all.into_iter().find_map(|(s, l)| l.iter().find_map(|p| gap_in(p, s)))
    }
}

fn gap_in(p: &Part, section: Section) -> Option<(u32, &'static str)> {
    if p.off {
        return None;
    }
    let inside = |s: Slot| p.list(s)?.iter().find_map(|p| gap_in(p, s.section()));
    p.gap(section).map(|g| (p.no, g)).or_else(|| p.slots().into_iter().find_map(inside))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_few_words() {
        let w = World { twelve: true, ..world() };
        let p = |kind: &str, is: &str| Part { kind: kind.into(), is: is.into(), ..Default::default() };
        let time = |a: &str, b: &str| Part { from: a.into(), to: b.into(), ..p("time", "") };
        let days = |d: &[u8]| Part { days: d.to_vec(), ..p("days", "") };
        let all = [time("18:00", "23:00"), time("22:30", "06:00"), days(&[0, 1, 2, 3, 4]), days(&[5, 6]), days(&[0, 1, 2, 3, 4, 5]), days(&[0, 2]), p("pc", "used")];
        let all: Vec<String> = all.iter().map(|p| p.briefest(&w)).collect();
        assert_eq!(all, ["6 to 11 PM", "10:30 PM to 6 AM", "Weekdays", "Weekends", "All but Sun", "Mon, Wed", "In Use"]);
        assert_eq!(time("18:00", "23:00").briefest(&World::default()), "18:00 to 23:00");
        let volume = Part { number: Some(60.0), ..p("volume", "to") };
        assert_eq!((volume.brief(Section::Do, &w), Part { is: "up".into(), ..volume }.brief(Section::Do, &w)), ("Volume 60%".into(), "Volume Up 60%".into()));
        let games = Part { preset: Some(7), ..p("nvidia", "") };
        assert_eq!(games.brief(Section::Do, &w), "NVIDIA Picture: Games");
        assert_eq!(
            Part { id: "a_1".into(), levels: Some(Levels { contrast: 65, ..Default::default() }), preset: None, ..games.clone() }.brief(Section::Do, &w),
            "NVIDIA on Left: contrast 65"
        );
        // what is not there any more
        let gone = Part { id: "light.old".into(), name: "Old Lamp".into(), ..p("device", "on") };
        assert_eq!(gone.brief(Section::Do, &w), "Old Lamp: On");
        assert_eq!(gone.trouble(Section::Do, &w), Some("Old Lamp is no longer shared with this PC".into()));
        assert_eq!((gone.trouble(Section::Do, &World::default()), games.trouble(Section::Do, &w)), (None, None));
        assert!(Part { preset: Some(9), ..games }.trouble(Section::Do, &w).is_some());
        assert!(Part { ifs: vec![gone], ..p("wait", "minutes") }.trouble(Section::Do, &w).is_some());
    }

    use crate::core::auto::Place;
    use crate::core::demo::Demo;
    use crate::core::protocol::Mode;

    fn world() -> World {
        let device = |kind: &str| Device { kind: kind.into(), available: true, ..Default::default() };
        let sensor = Device { text: Some("71.6".into()), unit: Some("°F".into()), ..device("sensor") };
        let lamp = Device { can_dim: true, on: Some(true), ..device("light") };
        let heat = Device { modes: vec![Mode { id: "heat".into(), name: "Heat".into() }], current: Some(20.0), ..device("climate") };
        let d = |id: &str, name: &str, d: Device| (id.to_string(), name.to_string(), d);
        let screen = |id: &str, name: &str| Screen { id: id.into(), name: name.into(), nvidia: Some(Levels::default()), windows: Some(Levels::default()), ..Default::default() };
        World {
            programs: vec!["Night Harbor".into(), "Web browser".into()],
            screens: vec![screen("a_1", "Left"), screen("b_2", "Right")],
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
            ..Default::default()
        }
    }

    fn new(s: Section, label: &str, w: &World) -> Part {
        Part::new(kinds(s).iter().find(|k| k.label == label).unwrap_or_else(|| panic!("{label}")), s, w)
    }

    /// Chooses by what is written in the list.
    fn choose(p: &mut Part, s: Section, w: &World, field: usize, label: &str) {
        let What::Choice { all, .. } = &p.fields(s, w)[field].what else { panic!("{field} is no list") };
        let at = all.iter().position(|a| a.1 == label).unwrap_or_else(|| panic!("no {label} in {all:?}"));
        p.choose(s, w, field, at);
    }

    #[test]
    fn everything_that_can_be_added_reads_well() {
        let w = world();
        for s in [Section::When, Section::Ifs, Section::Do] {
            for k in kinds(s) {
                let p = Part::new(k, s, &w);
                assert!(!p.title(s, &w).contains("newer version"), "{k:?}");
                assert_eq!(crate::core::glyph::known(Some(k.icon), "x"), k.icon, "{k:?}");
                let text = serde_json::to_string(&p).unwrap();
                assert_eq!(serde_json::from_str::<Part>(&text).unwrap(), p);
            }
        }
    }

    #[test]
    fn one_for_a_game() {
        let w = world();
        let mut r = Rule { when: vec![new(Section::When, "Program", &w)], then: vec![new(Section::Do, "NVIDIA Picture", &w)], ..Default::default() };
        r.number();
        assert_eq!(r.gap(), Some((1, "Something is not chosen yet")));
        choose(&mut r.when[0], Section::When, &w, 0, "Night Harbor");
        choose(&mut r.then[0], Section::Do, &w, 0, "Left");
        assert_eq!(r.gap(), None);
        r.then[0].levels = Some(Levels { contrast: 65, ..Default::default() });
        assert_eq!(r.when[0].title(Section::When, &w), "Night Harbor starts");
        assert_eq!(r.then[0].title(Section::Do, &w), "Set NVIDIA picture on Left to contrast 65");
        choose(&mut r.then[0], Section::Do, &w, 1, "Games");
        assert_eq!((r.then[0].preset, r.then[0].levels), (Some(7), None));
        // it is another name, and then it is gone
        let mut w = w;
        w.presets[0].name = "Dark games".into();
        assert_eq!(r.then[0].title(Section::Do, &w), "Set NVIDIA picture on Left to Dark games");
        w.presets.clear();
        assert!(r.then[0].title(Section::Do, &w).contains("Deleted Preset (not here)"));
    }

    #[test]
    fn triggers_and_what_is_remembered() {
        let w = world();
        let mut r = Rule { when: vec![new(Section::When, "Output Device", &w)], ..Default::default() };
        assert_eq!((r.when[0].gap(Section::When), r.when[0].title(Section::When, &w).as_str()), (None, "Any output device is plugged in"));
        choose(&mut r.when[0], Section::When, &w, 0, "Headset");
        r.then = vec![new(Section::Do, "Remember", &w), new(Section::Do, "NVIDIA Picture", &w), new(Section::Do, "If / Then / Else", &w), new(Section::Do, "Put Back", &w)];
        choose(&mut r.then[1], Section::Do, &w, 0, "Right");
        r.number();
        let of = w.clone().of(&r);
        let block = r.then[2].no;
        r.add(Place { of: block, slot: Slot::Ifs }, 0, new(Section::Ifs, "Triggered By", &of)).unwrap();
        assert_eq!(r.then[2].title(Section::Do, &of), "If triggered by: Headset is plugged in");
        // what it changes comes first
        let all = r.then[0].things(&of, "");
        assert_eq!((all[0].0.name.as_str(), all[0].1, all.len()), ("NVIDIA Picture on Right", false, 8));
        assert_eq!(r.gap().unwrap().1, "Choose what to remember");
        r.then[0].thing(all[0].0.clone());
        let lamp = r.then[0].things(&of, "lamp");
        assert_eq!(lamp.len(), 1);
        r.then[0].thing(lamp[0].0.clone());
        assert_eq!(r.then[0].title(Section::Do, &of), "Remember NVIDIA Picture on Right, Desk lamp");
        assert_eq!(r.then[3].title(Section::Do, &w.clone().of(&r)), "Put back NVIDIA Picture on Right, Desk lamp");
        r.then[0].thing(lamp[0].0.clone());
        assert_eq!((r.then[0].what.len(), r.gap()), (1, None));
        r.then[2].ifs.clear();
        assert_eq!(r.gap(), Some((block, "Add at least one condition")));
        r.then[2].off = true;
        assert_eq!(r.gap(), None);
    }

    #[test]
    fn devices_and_their_states() {
        let w = world();
        let mut p = new(Section::When, "Home Device", &w);
        assert_eq!(p.fields(Section::When, &w).len(), 1);
        choose(&mut p, Section::When, &w, 0, "Front door");
        assert_eq!(p.title(Section::When, &w), "Front door is unlocked");
        choose(&mut p, Section::When, &w, 0, "Desk lamp");
        assert_eq!((p.title(Section::When, &w).as_str(), p.title(Section::Ifs, &w).as_str()), ("Desk lamp turns on", "Desk lamp is on"));
        choose(&mut p, Section::When, &w, 0, "Office temperature");
        assert_eq!((p.is.as_str(), p.number), ("above", Some(72.0)));
        p.typed(Section::When, &w, 2, "75.5").unwrap();
        assert!(p.typed(Section::When, &w, 2, "warm").is_err());
        assert_eq!(p.title(Section::When, &w), "Office temperature goes above 75.5°");
        assert_eq!(device_is(w.device("t").unwrap(), "above", p.number), Some(false));
        choose(&mut p, Section::When, &w, 0, "Doorbell");
        assert_eq!((p.title(Section::When, &w).as_str(), p.number), ("Doorbell rings", None));
        choose(&mut p, Section::When, &w, 0, "Heating");
        p.is = "not:heat".into();
        assert_eq!(p.title(Section::When, &w), "Heating becomes not heat");
        let mut p = new(Section::Do, "Home Device", &w);
        choose(&mut p, Section::Do, &w, 0, "Desk lamp");
        choose(&mut p, Section::Do, &w, 1, "Set Brightness");
        p.typed(Section::Do, &w, 2, "30").unwrap();
        assert_eq!(p.typed(Section::Do, &w, 2, "130").unwrap_err(), "Type a whole number from 1 to 100%");
        assert_eq!(p.title(Section::Do, &w), "Desk lamp: Set Brightness 30%");
        assert_eq!(p.question(&w), None);
        // not there at the moment
        assert_eq!(p.title(Section::Do, &World::default()), "Desk lamp (not here): brightness (not here)");
        choose(&mut p, Section::Do, &w, 0, "Front door");
        choose(&mut p, Section::Do, &w, 1, "Unlock");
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
    fn days() {
        let mut p = new(Section::Ifs, "Days", &world());
        p.day(5);
        p.day(0);
        assert_eq!(p.title(Section::Ifs, &world()), "Tue, Wed, Thu, Fri, Sat");
    }
}
