//! Buttons that the user puts together in Settings: several commands, one after the other.

use crate::core::home::{number, with_unit};
use crate::core::protocol::{Action, Device};
use serde::{Deserialize, Serialize};

pub const MOST_STEPS: usize = 30;
pub const ICON: &str = "gesture-tap-button";
const WAIT: &str = "wait";
/// What needs nothing else said, and how it is called in Settings.
const PLAIN: [(&str, &str); 11] = [
    ("open", "Open"),
    ("close", "Close"),
    ("stop", "Stop"),
    ("play", "Play"),
    ("pause", "Pause"),
    ("next", "Next"),
    ("previous", "Previous"),
    ("start", "Start"),
    ("dock", "Send to its dock"),
    ("lock", "Lock"),
    ("unlock", "Unlock"),
];

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Button {
    /// "btn:1"
    pub id: String,
    pub name: String,
    pub icon: String,
    /// The steps after one that failed are left out.
    pub stop: bool,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Step {
    /// Empty: a wait, or not chosen yet.
    pub device: String,
    /// "on", "level", "mode:heat", ... Empty: not chosen yet.
    pub does: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// Device and command as last seen, for when the device is not there.
    pub name: String,
    pub label: String,
}

/// Something a device can be told to do.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub does: String,
    pub label: String,
    pub number: Option<Number>,
}

/// The number that belongs to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Number {
    pub min: f64,
    pub max: f64,
    pub usual: f64,
    pub unit: String,
    pub whole: bool,
}

pub fn is_button(id: &str) -> bool {
    id.starts_with("btn:")
}

/// "3 steps"
pub fn count(n: usize) -> String {
    match n {
        0 => "No steps yet".into(),
        1 => "1 step".into(),
        n => format!("{n} steps"),
    }
}

impl Button {
    pub fn title(&self) -> &str {
        match self.name.trim() {
            "" => "Button",
            name => name,
        }
    }
}

impl Step {
    pub fn wait(seconds: f64) -> Step {
        Step { does: WAIT.into(), value: Some(seconds), ..Default::default() }
    }

    pub fn is_wait(&self) -> bool {
        self.does == WAIT
    }

    /// How long it waits.
    pub fn ms(&self) -> u64 {
        (self.value.unwrap_or(1.0).clamp(0.0, 3600.0) * 1000.0) as u64
    }

    pub fn is_chosen(&self) -> bool {
        self.is_wait() || !self.device.is_empty() && !self.does.is_empty()
    }

    /// The range of a wait, in seconds.
    pub fn waits() -> Number {
        Number { min: 0.5, max: 3600.0, usual: 2.0, unit: "s".into(), whole: false }
    }

    pub fn action(&self) -> Option<Action> {
        let percent = || self.value.map(|v| v.round().clamp(0.0, 100.0) as u8);
        Some(match self.does.as_str() {
            "on" => Action::On,
            "off" => Action::Off,
            "brightness" => Action::Brightness(percent()?.max(1)),
            "level" => Action::Level(percent()?),
            "tilt" => Action::Tilt(percent()?),
            "target" => Action::Target(self.value?),
            "mute" => Action::Mute(true),
            "unmute" => Action::Mute(false),
            "run" => Action::Press("run"),
            does => match does.strip_prefix("mode:") {
                Some(mode) => Action::Mode(mode.into()),
                None => Action::Press(PLAIN.iter().find(|p| p.0 == does)?.0),
            },
        })
    }

    /// "Floor lamp: brightness 20%". `name`: what the device is called now; `d`: how it is now.
    pub fn words(&self, name: &str, d: Option<&Device>) -> String {
        if self.is_wait() {
            return format!("Wait {} s", number(self.value.unwrap_or(1.0)));
        }
        if !self.is_chosen() {
            return "Nothing chosen yet".into();
        }
        let choice = d.and_then(|d| choices(d).into_iter().find(|c| c.does == self.does));
        let label = choice.as_ref().map_or(self.label.as_str(), |c| c.label.as_str());
        let mut what = label.strip_prefix("Set ").unwrap_or(label).to_string();
        if let Some(first) = what.get(..1).map(str::to_lowercase) {
            what.replace_range(..1, &first);
        }
        if let Some(v) = self.value {
            let unit = choice.and_then(|c| c.number).map(|n| n.unit);
            what = format!("{what} {}", with_unit(&number(v), unit.as_deref()));
        }
        format!("{}: {what}", if name.is_empty() { &self.name } else { name })
    }
}

/// "Turn On": how one of our own names stands in a list. In a sentence it stays "turn on".
pub fn titled(text: &str) -> String {
    let word = |w: &str| match w.chars().next() {
        Some(c) if !matches!(w, "to" | "in" | "the") => c.to_uppercase().chain(w.chars().skip(1)).collect(),
        _ => w.to_string(),
    };
    text.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

impl Choice {
    /// For a list. (A mode has its name from Home Assistant, and keeps it.)
    pub fn title(&self) -> String {
        if self.does.starts_with("mode:") {
            self.label.clone()
        } else {
            titled(&self.label)
        }
    }
}

/// All that a device can be told in a button. Empty: it only shows something.
pub fn choices(d: &Device) -> Vec<Choice> {
    let can = |what: &str| d.can.iter().any(|c| c == what);
    let mut out: Vec<Choice> = vec![];
    let mut add = |does: &str, label: &str, number: Option<Number>| out.push(Choice { does: does.into(), label: label.into(), number });
    let percent = |min: f64, usual: f64| Some(Number { min, max: 100.0, usual, unit: "%".into(), whole: true });
    let kind = d.kind.as_str();
    if matches!(kind, "light" | "switch" | "input_boolean" | "fan" | "humidifier") || kind == "media_player" && can("turn_on") {
        add("on", "Turn on", None);
    }
    if matches!(kind, "light" | "switch" | "input_boolean" | "fan" | "humidifier") || kind == "media_player" && can("turn_off") {
        add("off", "Turn off", None);
    }
    match kind {
        "light" if d.can_dim => add("brightness", "Set brightness", percent(1.0, 50.0)),
        "scene" | "script" | "button" | "input_button" => add("run", "Run", None),
        "lock" => {
            add("lock", "Lock", None);
            add("unlock", "Unlock", None);
        }
        "cover" | "valve" | "vacuum" | "media_player" => PLAIN.iter().filter(|p| can(p.0)).for_each(|p| add(p.0, p.1, None)),
        _ => {}
    }
    if can("level") {
        let label = match kind {
            "fan" => "Set speed",
            "cover" if d.only_tilt().is_some() => "Set tilt",
            "cover" | "valve" => "Set position",
            _ => "Set volume",
        };
        add("level", label, percent(0.0, 50.0));
    }
    if d.tilt.as_ref().is_some_and(|t| t.set && !t.only) {
        add("tilt", "Set tilt", percent(0.0, 50.0));
    }
    if can("mute") {
        add("mute", "Mute", None);
        add("unmute", "Unmute", None);
    }
    // (the modes of a thermostat before its temperature: that needs one that is on)
    let before = match kind {
        "climate" => "",
        "media_player" => "Source: ",
        "select" | "input_select" => "Choose ",
        _ => "Mode: ",
    };
    for m in &d.modes {
        add(&format!("mode:{}", m.id), &format!("{before}{}", m.name), None);
    }
    let whole = |v: Option<f64>| v.is_some_and(|v| v.fract() == 0.0);
    match kind {
        "climate" if d.min.is_some() || d.target.is_some() => {
            let (min, max) = (d.min.unwrap_or(5.0), d.max.unwrap_or(95.0));
            let usual = d.target.unwrap_or((min + max) / 2.0).round().clamp(min, max);
            add("target", "Set temperature", Some(Number { min, max, usual, unit: d.unit.clone().unwrap_or("°".into()), whole: false }));
        }
        "humidifier" => {
            let (min, max) = (d.min.unwrap_or(0.0), d.max.unwrap_or(100.0));
            add("target", "Set humidity", Some(Number { min, max, usual: d.target.unwrap_or(45.0).clamp(min, max.max(min)), unit: "%".into(), whole: true }));
        }
        "number" | "input_number" => {
            let (min, max) = (d.min.unwrap_or(0.0), d.max.unwrap_or(100.0));
            let whole = whole(d.step) && whole(d.min);
            add("target", "Set to", Some(Number { min, max, usual: d.target.unwrap_or(min), unit: d.unit.clone().unwrap_or_default(), whole }));
        }
        _ => {}
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    Open,
    Now,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Waits {
    Nothing,
    /// A wait of the user's, until then.
    Until(u64),
    /// The answer to this request; after a while it goes on without.
    Answer {
        seq: u64,
        until: u64,
    },
}

/// A button at work. It goes on as it was when it was pressed, whatever is changed in Settings meanwhile.
#[derive(Debug, Clone)]
pub struct Run {
    pub button: Button,
    pub marks: Vec<Mark>,
    /// The step it is at.
    pub at: usize,
    pub waits: Waits,
    /// Which device did not do what it was told, and why.
    pub failed: Vec<(String, String)>,
}

impl Run {
    pub fn new(button: Button) -> Run {
        let mut r = Run { marks: vec![Mark::Open; button.steps.len()], button, at: 0, waits: Waits::Nothing, failed: vec![] };
        r.mark(Mark::Now);
        r
    }

    fn mark(&mut self, m: Mark) {
        if let Some(x) = self.marks.get_mut(self.at) {
            *x = m;
        }
    }

    pub fn step(&self) -> Option<&Step> {
        self.button.steps.get(self.at)
    }

    /// The step is over: well, or with what went wrong for whom.
    pub fn over(&mut self, error: Option<(String, String)>) {
        self.waits = Waits::Nothing;
        self.mark(if error.is_some() { Mark::Failed } else { Mark::Done });
        let end = error.is_some() && self.button.stop;
        self.failed.extend(error);
        self.at = if end { self.marks.len() } else { self.at + 1 };
        self.mark(Mark::Now);
    }

    /// What to tell the user in the end. None: all went well.
    pub fn trouble(&self) -> Option<String> {
        let left = self.marks.iter().filter(|m| **m == Mark::Open).count();
        let rest = if left > 0 { format!(" {} left out.", count(left)) } else { String::new() };
        match &self.failed[..] {
            [] => None,
            [(who, why)] => Some(format!("{who}: {}.{rest}", why.trim_end_matches('.'))),
            more => {
                let mut who: Vec<&str> = more.iter().map(|f| f.0.as_str()).collect();
                who.dedup();
                Some(format!("{} did not work: {}.{rest}", count(more.len()), who.join(", ")))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::demo::Demo;

    #[test]
    fn everything_that_is_offered_can_be_done() {
        let home = Demo::default();
        let mut seen = 0;
        for (id, d) in home.devices() {
            for c in choices(d) {
                let step = Step { device: id.clone(), does: c.does.clone(), value: c.number.as_ref().map(|n| n.usual), ..Default::default() };
                assert!(step.action().is_some(), "{id}: {c:?}");
                if let Some(n) = c.number {
                    assert!(n.min <= n.usual && n.usual <= n.max, "{id}: {n:?}");
                }
                seen += 1;
            }
            assert_eq!(choices(d).is_empty(), matches!(d.kind.as_str(), "sensor" | "binary_sensor" | "camera" | "weather"), "{id}");
        }
        assert!(seen > 25);
    }

    #[test]
    fn a_run_from_step_to_step() {
        let button = |stop| Button { stop, steps: vec![Step::wait(1.0), Step::wait(2.0), Step::wait(3.0)], ..Default::default() };
        let bad = |who: &str| Some((who.to_string(), "not available".to_string()));
        let mut r = Run::new(button(false));
        assert_eq!(r.marks, [Mark::Now, Mark::Open, Mark::Open]);
        r.over(None);
        r.over(bad("Lamp"));
        assert_eq!((&r.marks[..], r.at), (&[Mark::Done, Mark::Failed, Mark::Now][..], 2));
        assert_eq!(r.trouble().as_deref(), Some("Lamp: not available."));
        r.over(None);
        assert!(r.step().is_none() && r.trouble().as_deref() == Some("Lamp: not available."));
        let mut r = Run::new(button(false));
        r.over(bad("Lamp"));
        r.over(bad("Lamp"));
        r.over(bad("Fan"));
        assert_eq!(r.trouble().as_deref(), Some("3 steps did not work: Lamp, Fan."));
        // one that stops
        let mut r = Run::new(button(true));
        r.over(bad("Lamp"));
        assert!(r.step().is_none());
        assert_eq!(r.trouble().as_deref(), Some("Lamp: not available. 2 steps left out."));
        assert!(Run::new(Button::default()).step().is_none());
    }

    #[test]
    fn steps_in_words() {
        let lamp = Device { kind: "light".into(), can_dim: true, ..Default::default() };
        let step = |does: &str, value| Step { device: "x".into(), does: does.into(), value, name: "Old lamp".into(), label: "Turn on".into() };
        assert_eq!(step("brightness", Some(20.0)).words("Lamp", Some(&lamp)), "Lamp: brightness 20%");
        assert_eq!(step("off", None).words("Lamp", Some(&lamp)), "Lamp: turn off");
        assert_eq!(step("on", None).words("", None), "Old lamp: turn on");
        assert_eq!(Step::wait(2.5).words("", None), "Wait 2.5 s");
        assert_eq!((Step::wait(2.5).ms(), Step::wait(1e12).ms()), (2500, 3_600_000));
        assert_eq!(Step::default().words("", None), "Nothing chosen yet");
        assert!(Step::default().action().is_none() && step("explode", None).action().is_none() && step("level", None).action().is_none());
    }
}
