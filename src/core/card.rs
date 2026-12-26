//! The tiles of this PC on the popup: picture, sound and power. Each is a card with several controls, or, with only
//! one of them left, a tile like any other. The same can be there more than once, each with its own choices.

use crate::core::pc::{Facts, Screen};
use crate::core::picture::Way;
use crate::core::tiles::Size;
use serde::{Deserialize, Serialize};

/// In place of the id of a monitor: all of them are set to the same.
pub const ALL: &str = "all";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Card {
    Picture(Picture),
    Sound { show: Vec<String> },
    Power { show: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Picture {
    /// The id of one, or `ALL`. Empty: it is chosen on the card.
    pub monitor: String,
    /// None: it is chosen on the card.
    pub way: Option<Way>,
    pub show: Vec<String>,
    /// What was chosen on the card last.
    pub on_monitor: String,
    pub on_way: Way,
}

impl Default for Picture {
    fn default() -> Self {
        Picture { monitor: String::new(), way: None, show: vec![], on_monitor: String::new(), on_way: Way::Nvidia }
    }
}

/// A control: what it is called in its id, and its name.
pub type Part = (&'static str, &'static str);

pub const PICTURE: [Part; 5] = [("preset", "Presets"), ("brightness", "Brightness"), ("contrast", "Contrast"), ("gamma", "Gamma"), ("vibrance", "Vibrance")];
pub const SOUND: [Part; 3] = [("volume", "Volume"), ("output", "Output"), ("input", "Microphone")];
pub const POWER: [Part; 7] =
    [("lock", "Lock"), ("monitors", "Screens Off"), ("sleep", "Sleep"), ("restart", "Restart"), ("shut_down", "Shut Down"), ("hibernate", "Hibernate"), ("sign_out", "Sign Out")];
/// A new card for power has these.
const USUAL_POWER: usize = 5;

/// The cards there are.
pub const KINDS: [&str; 3] = ["Picture", "Sound", "Power"];

impl Card {
    /// A new one. `part`: only this control, as a tile.
    pub fn new(kind: &str, part: Option<&str>, facts: Option<&Facts>) -> Option<Card> {
        let all: &[Part] = match kind {
            "Picture" => &PICTURE,
            "Sound" => &SOUND,
            "Power" => &POWER,
            _ => return None,
        };
        let show: Vec<String> = match part {
            Some(p) => vec![all.iter().find(|a| a.0 == p)?.0.to_string()],
            None => all.iter().take(if kind == "Power" { USUAL_POWER } else { all.len() }).map(|p| p.0.to_string()).collect(),
        };
        let screens = facts.map_or(&[][..], |f| &f.screens);
        let nvidia = screens.iter().any(|s| s.nvidia.is_some());
        let way = if nvidia { Way::Nvidia } else { Way::Windows };
        Some(match kind {
            "Picture" => {
                let first = screens.iter().find(|s| has(s, way)).or(screens.first()).map(|s| s.id.clone()).unwrap_or_else(|| ALL.into());
                let one = part.is_some();
                // (nothing to choose where there is only one)
                Card::Picture(Picture {
                    monitor: if one || screens.len() == 1 { first.clone() } else { String::new() },
                    way: (one || !nvidia).then_some(way),
                    show,
                    on_monitor: first,
                    on_way: way,
                })
            }
            "Sound" => Card::Sound { show },
            _ => Card::Power { show },
        })
    }

    /// Up to 0.19 each control was a device of its own.
    pub fn of_device(id: &str) -> Option<Card> {
        let id = id.strip_prefix("pc:")?;
        let parts: Vec<&str> = id.splitn(3, ':').collect();
        if let [way, what, screen] = parts[..] {
            let what = PICTURE.iter().find(|p| p.0 == what)?.0;
            let way = Way::read(way)?;
            return Some(Card::Picture(Picture { monitor: screen.into(), way: Some(way), show: vec![what.into()], on_monitor: screen.into(), on_way: way }));
        }
        let of = |all: &[Part]| all.iter().any(|p| p.0 == id).then(|| vec![id.to_string()]);
        of(&SOUND).map(|show| Card::Sound { show }).or_else(|| of(&POWER).map(|show| Card::Power { show }))
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Card::Picture(_) => KINDS[0],
            Card::Sound { .. } => KINDS[1],
            Card::Power { .. } => KINDS[2],
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            Card::Picture(_) => "monitor",
            Card::Sound { .. } => "volume-high",
            Card::Power { .. } => "power",
        }
    }

    fn show(&self) -> &[String] {
        match self {
            Card::Picture(Picture { show, .. }) | Card::Sound { show } | Card::Power { show } => show,
        }
    }

    /// Everything it could show.
    pub fn all(&self) -> &'static [Part] {
        match self {
            Card::Picture(_) => &PICTURE,
            Card::Sound { .. } => &SOUND,
            Card::Power { .. } => &POWER,
        }
    }

    /// Windows has no vibrance.
    pub fn offers(&self, part: &str) -> bool {
        !matches!(self, Card::Picture(Picture { way: Some(Way::Windows), .. }) if part == "vibrance")
    }

    /// What it shows, in the usual order.
    pub fn shown(&self) -> Vec<Part> {
        let mut all: Vec<Part> = self.all().iter().filter(|p| self.offers(p.0) && self.show().iter().any(|s| s == p.0)).copied().collect();
        if all.is_empty() {
            all.push(self.all()[if matches!(self, Card::Picture(_)) { 1 } else { 0 }]);
        }
        all
    }

    /// What is on the card now: with Windows chosen on it, no vibrance either.
    pub fn on_it(&self) -> Vec<Part> {
        let mut all = self.shown();
        if matches!(self, Card::Picture(p) if p.now_way() == Way::Windows) && all.len() > 1 {
            all.retain(|p| p.0 != "vibrance");
        }
        all
    }

    /// Shows a control, or no longer. The last one stays.
    pub fn turn(&mut self, part: &str) {
        let mut now: Vec<String> = self.shown().iter().map(|p| p.0.to_string()).collect();
        match now.iter().position(|p| p == part) {
            Some(_) if now.len() == 1 => return,
            Some(i) => _ = now.remove(i),
            None if self.offers(part) && self.all().iter().any(|p| p.0 == part) => now.push(part.into()),
            None => return,
        }
        match self {
            Card::Picture(Picture { show, .. }) | Card::Sound { show } | Card::Power { show } => *show = now,
        }
    }

    /// The control that is left, if there is nothing to choose on it either: a tile like any other.
    pub fn single(&self) -> Option<&'static str> {
        let open = matches!(self, Card::Picture(p) if p.monitor.is_empty() || p.way.is_none());
        match self.shown()[..] {
            [one] if !open => Some(one.0),
            _ => None,
        }
    }

    /// What a control is as a device of this PC.
    pub fn id(&self, part: &str, facts: Option<&Facts>) -> String {
        match self {
            Card::Picture(p) => format!("pc:{}:{part}:{}", if p.now_way() == Way::Nvidia { "nvidia" } else { "windows" }, p.now_monitor(facts)),
            _ => format!("pc:{part}"),
        }
    }

    pub fn sizes(&self) -> Vec<Size> {
        use Size::*;
        if let Some(one) = self.single() {
            return match (self, one) {
                (Card::Power { .. }, _) => vec![Small, Wide],
                (_, "volume") => vec![Small, Wide, Tall, Row],
                (_, "preset" | "output" | "input") => vec![Small, Wide, Row],
                _ => vec![Wide, Tall, Row],
            };
        }
        match self {
            Card::Picture(p) => {
                let shown = self.shown();
                let sliders = shown.iter().filter(|s| s.0 != "preset").count();
                let high = 63.0 + if p.second_line(sliders < shown.len()) { 41.0 } else { 0.0 } + 37.0 * sliders as f32;
                vec![if high <= 86.0 {
                    Row
                } else if high <= 176.0 {
                    Banner
                } else {
                    High
                }]
            }
            Card::Sound { .. } => vec![Banner],
            Card::Power { .. } => match self.shown().len() {
                2 => vec![Wide, Row],
                n if n <= USUAL_POWER => vec![Row],
                _ => vec![Banner],
            },
        }
    }

    /// The size a new tile has.
    pub fn first_size(&self) -> Size {
        let all = self.sizes();
        match self {
            Card::Power { .. } => all[0],
            _ => all.iter().copied().find(|s| *s == Size::Wide).unwrap_or(all[0]),
        }
    }
}

fn has(s: &Screen, way: Way) -> bool {
    s.levels(way).is_some()
}

impl Picture {
    pub fn now_way(&self) -> Way {
        self.way.unwrap_or(self.on_way)
    }

    /// The id of the monitor it is about now, or `ALL`.
    pub fn now_monitor(&self, facts: Option<&Facts>) -> String {
        if !self.monitor.is_empty() {
            return self.monitor.clone();
        }
        let screens = facts.map_or(&[][..], |f| &f.screens);
        // (one that is unplugged cannot be chosen)
        if self.on_monitor == ALL || screens.is_empty() || screens.iter().any(|s| s.id == self.on_monitor) {
            return self.on_monitor.clone();
        }
        screens[0].id.clone()
    }

    /// Its name for people.
    pub fn monitor_name(&self, facts: Option<&Facts>) -> String {
        let id = self.now_monitor(facts);
        match facts.and_then(|f| f.screens.iter().find(|s| s.id == id)) {
            _ if id == ALL => "All Monitors".into(),
            Some(s) => s.name.clone(),
            None => "Monitor".into(),
        }
    }

    /// Whether what is chosen on the card needs a line of its own below the name.
    pub fn second_line(&self, presets: bool) -> bool {
        self.way.is_none() || self.monitor.is_empty() && presets
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::picture::Levels;

    fn facts(nvidia: bool) -> Facts {
        let screen = |id: &str| Screen { id: id.into(), name: id.to_uppercase(), nvidia: nvidia.then(Levels::default), windows: Some(Levels::default()), ..Default::default() };
        Facts { screens: vec![screen("a"), screen("b")], ..Default::default() }
    }

    #[test]
    fn a_card_becomes_a_tile_when_one_control_is_left() {
        let f = facts(true);
        let mut c = Card::new("Picture", None, Some(&f)).unwrap();
        assert_eq!((c.single(), c.sizes()), (None, vec![Size::High]));
        assert_eq!(c.id("gamma", Some(&f)), "pc:nvidia:gamma:a");
        for p in ["preset", "contrast", "gamma", "vibrance"] {
            c.turn(p);
        }
        // (the last one stays, and what can be chosen on it keeps it a card)
        c.turn("brightness");
        assert_eq!((c.shown(), c.single()), (vec![("brightness", "Brightness")], None));
        let Card::Picture(p) = &mut c else { panic!() };
        (p.monitor, p.way) = (ALL.into(), Some(Way::Windows));
        assert_eq!((c.single(), c.id("brightness", Some(&f)).as_str()), (Some("brightness"), "pc:windows:brightness:all"));
        c.turn("vibrance");
        assert_eq!(c.shown().len(), 1);
        let mut c = Card::new("Picture", None, Some(&f)).unwrap();
        let Card::Picture(p) = &mut c else { panic!() };
        p.on_way = Way::Windows;
        assert_eq!((c.shown().len(), c.on_it().len()), (5, 4));
    }

    #[test]
    fn one_control_starts_with_the_first_monitor() {
        let one = |nvidia| Card::new("Picture", Some("gamma"), Some(&facts(nvidia))).unwrap().id("gamma", None);
        assert_eq!((one(true).as_str(), one(false).as_str()), ("pc:nvidia:gamma:a", "pc:windows:gamma:a"));
        assert_eq!(Card::new("Power", None, None).unwrap().shown().len(), 5);
        assert_eq!(Card::new("Power", Some("x"), None), None);
        assert_eq!(Card::new("Power", Some("lock"), None).unwrap().first_size(), Size::Small);
    }

    #[test]
    fn a_monitor_that_is_gone() {
        let p = Picture { on_monitor: "c".into(), ..Default::default() };
        assert_eq!(p.now_monitor(Some(&facts(true))), "a");
        let fixed = Picture { monitor: "c".into(), ..Default::default() };
        assert_eq!((fixed.now_monitor(Some(&facts(true))).as_str(), fixed.monitor_name(None).as_str()), ("c", "Monitor"));
    }

    #[test]
    fn tiles_of_0_19() {
        assert_eq!(Card::of_device("pc:windows:gamma:x:1").unwrap().id("gamma", None), "pc:windows:gamma:x:1");
        assert_eq!(Card::of_device("pc:volume").unwrap().single(), Some("volume"));
        assert_eq!(Card::of_device("pc:shut_down").unwrap().kind(), "Power");
        assert_eq!((Card::of_device("pc:media"), Card::of_device("pc:picture:normal:a"), Card::of_device("light.a")), (None, None, None));
    }

    #[test]
    fn it_survives_the_settings_file() {
        for kind in KINDS {
            let c = Card::new(kind, None, Some(&facts(true))).unwrap();
            assert_eq!(serde_json::from_str::<Card>(&serde_json::to_string(&c).unwrap()).unwrap(), c);
        }
    }
}
