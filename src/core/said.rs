//! What an answer of the assistant says about the devices it has set: the words for their values become controls.

use crate::core::home::{amount, number, speeds, to_level, word};
use crate::core::protocol::Device;
use crate::core::tiles;
use std::ops::Range;

/// Two words for the two states of something: the one for on, open or locked comes first.
const PAIRS: [(&str, &str, &[&str]); 8] = [
    ("on", "off", SWITCHED),
    ("open", "closed", COVERS),
    ("opened", "closed", COVERS),
    ("opening", "closing", COVERS),
    ("locked", "unlocked", &["lock"]),
    ("locking", "unlocking", &["lock"]),
    ("playing", "paused", &["media_player"]),
    ("resumed", "paused", &["media_player"]),
];
const SWITCHED: &[&str] = &["light", "switch", "input_boolean", "fan", "humidifier", "climate", "media_player"];
const COVERS: &[&str] = &["cover", "valve"];
/// Between two devices of which the same is said.
const AND: [&str; 9] = ["and", "the", "both", "as", "well", "plus", "your", "all", "my"];
/// Between a word and the device after it, if the word is about that one.
const OF: [&str; 8] = ["the", "your", "all", "my", "both", "for", "on", "in"];
/// Pixels that the mouse goes from one end of a slider to the other, and for each degree.
const FAR: f32 = 160.0;
const DEGREE: f32 = 7.0;

/// How a value is written.
#[derive(Debug, Clone, PartialEq)]
enum Form {
    /// Percent, and what comes after the number.
    Level(String),
    /// What it is set to: a temperature, a number.
    Target(String),
    /// One of the few speeds of a fan.
    Speed,
    /// One of `PAIRS`, and where a slider stood then.
    Pair(usize, Option<u8>),
    /// The mode of a thermostat, or one of a few to choose from.
    Mode,
}

/// A word in an answer that stands for the value of a device.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub id: String,
    pub at: Range<usize>,
    form: Form,
    /// It began with a capital letter.
    capital: bool,
    /// It comes before the name ("Turned off the lamp"): one of two words has to stay there, with a number behind it.
    before: bool,
}

/// What can be done with it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tap {
    /// On or off, whatever else it can do.
    Switch,
    /// What a click on its tile does.
    Click,
    /// Everything there is to choose.
    List,
}

/// A device an answer may be about: its id, what it is called, and how it is.
pub struct Known {
    pub id: String,
    pub names: Vec<String>,
    pub device: Device,
}

/// Whether there is anything to say and to set about it: a scene has no value.
pub fn has_value(d: &Device) -> bool {
    d.available && !matches!(d.kind.as_str(), "scene" | "script" | "button" | "input_button" | "sensor" | "binary_sensor" | "camera" | "weather" | "event")
}

/// Where its slider stands, its low end, and how far it is from one end to the other, in pixels.
pub fn slide(d: &Device) -> Option<(u8, u8, f32)> {
    match d.kind.as_str() {
        _ if !d.available => None,
        "climate" | "humidifier" => {
            let wide = (d.max? - d.min?) as f32;
            to_level(d).filter(|_| !is_off(d)).map(|l| (l, 0, (wide * DEGREE).max(FAR)))
        }
        _ => tiles::level(d).map(|(level, low)| (level, low, FAR)),
    }
}

fn is_off(d: &Device) -> bool {
    d.on == Some(false) || d.state.as_deref() == Some("off")
}

/// Whether it is what the first word of a pair says.
fn is_first(pair: usize, d: &Device) -> bool {
    let state = d.state.as_deref().unwrap_or("");
    match PAIRS[pair].0 {
        "on" => !is_off(d),
        "open" | "opened" | "opening" => !matches!(state, "closed" | "closing"),
        "locked" | "locking" => matches!(state, "locked" | "locking"),
        _ => matches!(state, "playing" | "buffering"),
    }
}

fn speed(d: &Device) -> Option<String> {
    let level = tiles::level(d)?.0;
    speeds(d).into_iter().find(|s| s.1.abs_diff(level) <= 1).map(|s| s.0)
}

fn mode(d: &Device) -> Option<String> {
    let id = d.mode.as_deref()?;
    Some(d.modes.iter().find(|m| m.id == id)?.name.clone())
}

fn upper(text: &str) -> String {
    let mut c = text.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The value of a device beside its name, where an answer has no word for it.
pub fn value(d: &Device) -> String {
    match d.kind.as_str() {
        "climate" | "humidifier" if is_off(d) => "Off".into(),
        "climate" | "humidifier" | "number" | "input_number" => match (d.target, d.low.zip(d.high)) {
            (Some(t), _) => amount(d, t),
            (None, Some((a, b))) => format!("{} to {}", amount(d, a), amount(d, b)),
            _ => word(d),
        },
        "select" | "input_select" => mode(d).unwrap_or_else(|| word(d)),
        "light" | "fan" if is_off(d) => "Off".into(),
        "media_player" | "cover" | "valve" if d.level.is_none_or(|l| l == 0) || is_off(d) => word(d),
        _ => speed(d).or_else(|| tiles::level(d).map(|l| format!("{}%", l.0))).unwrap_or_else(|| match d.on {
            Some(on) => if on { "On" } else { "Off" }.into(),
            None => word(d),
        }),
    }
}

impl Word {
    /// The word as it is now.
    pub fn now(&self, d: &Device) -> String {
        let text = match &self.form {
            Form::Level(_) | Form::Speed if is_off(d) => "off".into(),
            Form::Target(_) if is_off(d) => "off".into(),
            Form::Level(after) => format!("{}{after}", tiles::level(d).map_or(0, |l| l.0)),
            Form::Target(after) => match d.target {
                Some(t) => format!("{}{after}", number(t)),
                None => value(d),
            },
            Form::Speed => speed(d).map(|s| s.to_lowercase()).or_else(|| Some(format!("{}%", tiles::level(d)?.0))).unwrap_or_default(),
            Form::Mode => mode(d).unwrap_or_else(|| word(d)).to_lowercase(),
            Form::Pair(i, was) => {
                let (yes, no, _) = PAIRS[*i];
                let level = tiles::level(d).map(|l| l.0).filter(|l| Some(*l) != *was && !matches!(d.kind.as_str(), "media_player"));
                // ("Closed the blinds" does not become "Open the blinds")
                let yes = if self.before && yes == "open" { "opened" } else { yes };
                match (is_first(*i, d), level) {
                    (false, _) => no.into(),
                    (true, Some(l)) if self.before => format!("{yes} ({})", speed(d).map_or_else(|| format!("{l}%"), |s| s.to_lowercase())),
                    (true, Some(l)) if yes == "on" => format!("{l}%"),
                    (true, Some(l)) if l < 100 => format!("{l}% open"),
                    _ => yes.into(),
                }
            }
        };
        if self.capital {
            upper(&text)
        } else {
            text
        }
    }

    /// Whether it can be dragged: what the slider sets has to be seen in it.
    pub fn slides(&self, d: &Device) -> bool {
        !matches!((&self.form, d.kind.as_str()), (Form::Pair(..), "media_player") | (Form::Mode, _))
    }

    pub fn tap(&self, d: &Device) -> Tap {
        match (&self.form, d.kind.as_str()) {
            (Form::Pair(0, _), _) => Tap::Switch,
            (Form::Level(_), "media_player") | (Form::Target(_) | Form::Mode, _) => Tap::List,
            _ => Tap::Click,
        }
    }
}

/// The words of a text, and where they are.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at + text[at..].find(char::is_alphanumeric)?;
        let len = text[start..].find(|c: char| !c.is_alphanumeric()).unwrap_or(text.len() - start);
        at = start + len;
        Some((start, &text[start..at]))
    })
}

fn only(text: &str, of: &[&str]) -> bool {
    words(text).all(|w| of.contains(&w.1))
}

/// It does not begin or end within a word.
fn whole(text: &str, at: &Range<usize>) -> bool {
    let in_word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    !in_word(text[..at.start].chars().next_back()) && !in_word(text[at.end..].chars().next())
}

/// Where a text has a word.
fn finds(text: &str, what: &str) -> Vec<Range<usize>> {
    let all = text.match_indices(what).map(|(i, _)| i..i + what.len());
    if what.is_empty() {
        vec![]
    } else {
        all.filter(|r| whole(text, r)).collect()
    }
}

/// The numbers of a text, each with what comes after it: "%", " percent", "°F", " degrees" or nothing.
fn numbers(text: &str) -> Vec<(Range<usize>, f64, String)> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(start) = text[at..].find(|c: char| c.is_ascii_digit()).map(|i| i + at) {
        let digits = |from: usize| from + text[from..].find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len() - from);
        let mut end = digits(start);
        if text[end..].starts_with('.') && digits(end + 1) > end + 1 {
            end = digits(end + 1);
        }
        at = end;
        let Ok(v) = text[start..end].parse() else { continue };
        let after = ["%", " %", " percent", "°f", "°c", "°", " °f", " °c", " degrees", " degree"].into_iter().find(|a| text[end..].starts_with(a)).unwrap_or("");
        let range = start..end + after.len();
        if whole(text, &range) && !text[..start].ends_with(['.', ':', '-', '/']) && !text[end..].starts_with(':') {
            out.push((range, v, after.into()));
        }
    }
    out
}

/// The words that could be the value of this device, the best one first.
fn values(text: &str, d: &Device) -> Vec<(Range<usize>, Form)> {
    let mut out = vec![];
    let slides = tiles::level(d);
    let numbers = numbers(text);
    let near = |v: f64, now: Option<f64>| now.is_some_and(|n| (n - v).abs() < 1.01);
    if d.target.is_some() || matches!(d.kind.as_str(), "climate" | "humidifier" | "number" | "input_number") {
        let is = |n: &&(Range<usize>, f64, String)| d.target.is_some_and(|t| (t - n.1).abs() < 0.05);
        let unit = |n: &&(Range<usize>, f64, String)| if d.kind == "humidifier" { n.2.contains(['%', 'p']) } else { n.2.contains(['°', 'd']) };
        // (it may also say how warm it is)
        out.extend(numbers.iter().filter(is).chain(numbers.iter().filter(|n| d.target.is_none() && unit(n))).map(|n| (n.0.clone(), Form::Target(n.2.clone()))));
    } else if let Some((level, _)) = slides {
        let percent: Vec<_> = numbers.iter().rev().filter(|n| n.2.contains(['%', 'p'])).collect();
        let exact = percent.iter().filter(|n| near(n.1, Some(level as f64)));
        out.extend(exact.chain(percent.iter()).map(|n| (n.0.clone(), Form::Level(n.2.clone()))));
    }
    let named = |names: Vec<String>, form: Form| {
        let mut all: Vec<_> = names.iter().flat_map(|n| finds(text, &n.to_ascii_lowercase())).map(|r| (r, form.clone())).collect();
        all.sort_by_key(|r| std::cmp::Reverse(r.0.start));
        all
    };
    // ("1" is a speed, but not a word for one)
    out.extend(named(speeds(d).into_iter().map(|s| s.0).filter(|s| s.len() > 1).collect(), Form::Speed));
    out.extend(named(mode(d).into_iter().collect(), Form::Mode).into_iter().filter(|_| !is_off(d)));
    for (i, (yes, no, _)) in PAIRS.iter().enumerate().filter(|p| p.1 .2.contains(&d.kind.as_str())) {
        let now = if is_first(i, d) { *yes } else { *no };
        out.extend(finds(text, now).into_iter().rev().map(|r| (r, Form::Pair(i, slides.map(|l| l.0)))));
    }
    out
}

/// The sentences of a text.
fn sentences(text: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut from = 0;
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        let over = match c {
            '\n' | ';' => true,
            '.' | '!' | '?' => text[end..].chars().next().is_none_or(char::is_whitespace),
            _ => false,
        };
        if over {
            out.push(from..end);
            from = end;
        }
    }
    out.push(from..text.len());
    out
}

/// The words of an answer that stand for the values of these devices. A word that is about several of them is none.
pub fn place(text: &str, all: &[Known]) -> Vec<Word> {
    // (every letter stays where it is)
    let low = text.to_ascii_lowercase();
    let mut named: Vec<(Range<usize>, usize)> = vec![];
    for (i, k) in all.iter().enumerate() {
        named.extend(k.names.iter().flat_map(|n| finds(&low, &n.trim().to_ascii_lowercase())).map(|r| (r, i)));
    }
    // (of two that overlap, the longer one: "Desk Lamp", not "Lamp")
    named.sort_by_key(|n| (std::cmp::Reverse(n.0.len()), n.0.start));
    let mut names: Vec<(Range<usize>, usize)> = vec![];
    for n in named {
        if names.iter().all(|o| o.0.end <= n.0.start || n.0.end <= o.0.start) {
            names.push(n);
        }
    }
    names.sort_by_key(|n| n.0.start);
    let mut out: Vec<Word> = vec![];
    for sentence in sentences(&low) {
        let here: Vec<_> = names.iter().filter(|n| n.0.start >= sentence.start && n.0.start < sentence.end).collect();
        // several names of which the same is said
        let mut groups: Vec<Vec<&(Range<usize>, usize)>> = vec![];
        for n in here {
            match groups.last_mut().filter(|g| g.last().is_some_and(|l| only(&low[l.0.end..n.0.start], &AND))) {
                Some(g) => g.push(n),
                None => groups.push(vec![n]),
            }
        }
        let mut free = sentence.start;
        for (i, g) in groups.iter().enumerate() {
            let (first, last) = (&g[0], &g[g.len() - 1]);
            let known = &all[first.1];
            let next = groups.get(i + 1).map(|n| n[0].0.start);
            let end = next.unwrap_or(sentence.end);
            // (a word right before the next name is about that one)
            let own = |r: &Range<usize>| next.is_none_or(|n| !only(&low[r.end..n], &OF));
            let after = values(&low[last.0.end..end], &known.device).into_iter().map(|(r, f)| (r.start + last.0.end..r.end + last.0.end, f)).find(|v| own(&v.0));
            let found = match after {
                Some((r, f)) => Some((r, f, false)),
                None => values(&low[free..first.0.start], &known.device).into_iter().map(|(r, f)| (r.start + free..r.end + free, f, true)).next(),
            };
            free = last.0.end;
            let Some((at, form, before)) = found else { continue };
            free = free.max(at.end);
            if g.len() == 1 && !out.iter().any(|w| w.id == known.id) {
                let capital = text[at.clone()].starts_with(char::is_uppercase);
                out.push(Word { id: known.id.clone(), at, form, capital, before });
            }
        }
    }
    out.sort_by_key(|w| w.at.start);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::protocol::Mode;

    fn known(id: &str, name: &str, d: Device) -> Known {
        Known { id: id.into(), names: vec![name.into()], device: Device { available: true, ..d } }
    }
    fn light(name: &str, level: u8) -> Known {
        known(name, name, Device { kind: "light".into(), on: Some(level > 0), can_dim: true, brightness: Some(level), ..Default::default() })
    }
    fn switch(name: &str, on: bool) -> Known {
        known(name, name, Device { kind: "switch".into(), on: Some(on), ..Default::default() })
    }
    fn fan(level: u8) -> Known {
        known("fan", "Fan", Device { kind: "fan".into(), on: Some(level > 0), level: Some(level), steps: Some(3), can: vec!["level".into()], ..Default::default() })
    }
    fn thermostat() -> Known {
        let modes = [("heat", "Heat"), ("cool", "Cool"), ("off", "Off")].map(|(id, name)| Mode { id: id.into(), name: name.into() }).to_vec();
        let d = Device { kind: "climate".into(), state: Some("cool".into()), mode: Some("cool".into()), modes, target: Some(70.0), current: Some(74.0), ..Default::default() };
        known("t", "Thermostat", Device { min: Some(45.0), max: Some(95.0), unit: Some("°F".into()), ..d })
    }
    fn cover(name: &str, state: &str, level: u8) -> Known {
        known(name, name, Device { kind: "cover".into(), state: Some(state.into()), level: Some(level), can: vec!["level".into()], ..Default::default() })
    }
    /// The answer with its words in brackets.
    fn marked(text: &str, all: &[Known]) -> String {
        let mut out = text.to_string();
        for w in place(text, all).iter().rev() {
            out.replace_range(w.at.clone(), &format!("[{}]", &text[w.at.clone()]));
        }
        out
    }

    #[test]
    fn finds_the_words() {
        let all = [light("Ceiling Light", 70), fan(66), switch("Coffee Maker", false), thermostat(), cover("Office Blinds", "open", 40)];
        for yes in [
            "I set the ceiling light to [70%].",
            "The ceiling light went from 30% to [70 percent], and the fan is on [medium].",
            "Set the fan to [medium] and turned [off] the coffee maker.",
            "Turned [off] the coffee maker and set the fan to [66%].",
            "[70%] for the ceiling light and [66%] for the fan.",
            "The coffee maker is [off]. The office blinds are now at [40%].",
            "The thermostat is set to [70°], and it is 74° inside.",
            "The thermostat is on [cool] now.",
            "Set the thermostat to [70].",
            "**Ceiling Light**: [70%]\n**Fan**: [Medium]",
            "[Opened] the office blinds.",
        ] {
            assert_eq!(marked(&yes.replace(['[', ']'], ""), &all), yes);
        }
        let mut cabinet = light("Office Cabinet", 0);
        cabinet.names.push("Cabinet".into());
        for yes in ["Turned [off] the cabinet light in the office.", "The office cabinet light is now [off].", "Done, I've turned [off] the Office Cabinet.", "The cabinet light is [off]!"] {
            assert_eq!(marked(&yes.replace(['[', ']'], ""), std::slice::from_ref(&cabinet)), yes);
        }
        // what is said of several at once, and what is not said at all
        for no in
            ["Turned off the coffee maker and the fan.", "The ceiling light, the fan and the coffee maker are off.", "Done.", "The fan is ready for the season.", "It is 7:30."]
        {
            assert_eq!(marked(no, &all), no);
        }
        assert_eq!(marked("The desk lamp is at 70%.", &[light("Lamp", 70), light("Desk Lamp", 70)]), "The desk lamp is at [70%].");
        assert_eq!(marked("Turned on the lamp in the hall.", &[light("Lamp", 80)]), "Turned [on] the lamp in the hall.");
    }

    #[test]
    fn follows_the_device() {
        let now = |text: &str, was: &Known, is: &Known| place(text, std::slice::from_ref(was))[0].now(&is.device);
        let lamp = light("Lamp", 70);
        assert_eq!(now("Lamp at 70 percent", &lamp, &light("Lamp", 55)), "55 percent");
        assert_eq!(now("Lamp at 70%", &lamp, &light("Lamp", 0)), "off");
        // on stays on until it is changed; before the name the number is only added
        assert_eq!(now("The lamp is on", &lamp, &lamp), "on");
        assert_eq!(now("The lamp is on", &lamp, &light("Lamp", 55)), "55%");
        assert_eq!(now("Turned on the lamp", &lamp, &lamp), "on");
        assert_eq!(now("Turned off the lamp", &light("Lamp", 0), &light("Lamp", 55)), "on (55%)");
        assert_eq!(now("Turned off the fan", &fan(0), &fan(66)), "on (medium)");
        assert_eq!(now("Turned on the lamp", &lamp, &light("Lamp", 0)), "off");
        assert_eq!(now("Fan: Medium", &fan(66), &fan(33)), "Low");
        assert_eq!(now("Fan: Medium", &fan(66), &fan(0)), "Off");
        assert_eq!(now("Closed the blinds", &cover("Blinds", "closed", 0), &cover("Blinds", "open", 30)), "Opened (30%)");
        assert_eq!(now("The blinds are open", &cover("Blinds", "open", 100), &cover("Blinds", "open", 30)), "30% open");
        let mut warm = thermostat();
        warm.device.target = Some(71.5);
        assert_eq!(now("Thermostat to 70 degrees", &thermostat(), &warm), "71.5 degrees");
        warm.device.state = Some("off".into());
        assert_eq!(now("Thermostat to 70°F", &thermostat(), &warm), "off");
    }

    #[test]
    fn values_beside_a_name() {
        let v = |k: Known| value(&k.device);
        assert_eq!([v(light("a", 70)), v(light("a", 0)), v(fan(66)), v(fan(50)), v(switch("a", true)), v(thermostat())], ["70%", "Off", "Medium", "50%", "On", "70°"]);
        assert_eq!([v(cover("a", "closed", 0)), v(cover("a", "open", 40))], ["Closed", "40%"]);
        assert_eq!(slide(&thermostat().device), Some((50, 0, 350.0)));
        assert!(slide(&switch("a", true).device).is_none());
        assert!(!has_value(&Device { kind: "scene".into(), available: true, ..Default::default() }));
    }
}
