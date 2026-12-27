//! What is said to Home Assistant's assistant, and what it answers.

use crate::core::protocol::Device;
use crate::core::said::{self, Known, Word};
use serde_json::json;

/// As the integration takes them.
const LONGEST: usize = 2000;
/// Lines that are kept to look at.
const MOST: usize = 100;
/// A question counts as asked while no more than this comes after it.
const AFTER: usize = 160;
/// As the integration says it.
const SILENCE: &str = "Nothing was understood";

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Said by the user, or by the assistant.
    pub mine: bool,
    pub text: String,
    /// It says what went wrong.
    pub bad: bool,
    /// What is in it about the devices the assistant has set, and those that there is no word about.
    pub words: Vec<Word>,
    pub others: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Doing {
    #[default]
    Nothing,
    /// The microphone is on.
    Listening,
    /// Waiting for the answer.
    Thinking,
}

/// What came from Home Assistant about a question.
#[derive(Debug, Clone, PartialEq, Default, serde::Deserialize)]
#[serde(default)]
pub struct News {
    pub seq: u64,
    pub event: String,
    pub text: String,
    /// The assistant starts a new text (it may have looked something up in between).
    pub first: bool,
    /// The answer is a question itself.
    pub more: bool,
    /// The devices the assistant has set, from version 0.30 of the integration on.
    pub changed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Then {
    Nothing,
    /// The user has stopped talking.
    MicOff,
    /// The question is done with.
    Over {
        /// It was asked with the microphone.
        spoken: bool,
        /// None: it did not work.
        answer: Option<String>,
        more: bool,
    },
}

#[derive(Default)]
pub struct Chat {
    pub lines: Vec<Line>,
    pub doing: Doing,
    /// What was understood so far of what is being said. The end of it may still change.
    pub hearing: String,
    seq: u64,
    /// The next question has nothing to do with what was said before.
    fresh: bool,
    spoken: bool,
    /// The last line is an answer that is still coming.
    growing: bool,
    /// The microphone went on by itself, because the assistant had asked something.
    asked: bool,
}

impl Chat {
    fn begin(&mut self, spoken: bool) -> bool {
        self.seq += 1;
        self.spoken = spoken;
        self.growing = false;
        self.asked = false;
        self.hearing.clear();
        self.doing = if spoken { Doing::Listening } else { Doing::Thinking };
        std::mem::take(&mut self.fresh)
    }

    fn put(&mut self, mine: bool, text: &str, bad: bool) {
        self.lines.push(Line { mine, text: text.trim().into(), bad, words: vec![], others: vec![] });
        let over = self.lines.len().saturating_sub(MOST);
        self.lines.drain(..over);
    }

    /// Something typed. Returns the message for Home Assistant; None when there is nothing in it.
    pub fn ask(&mut self, text: &str) -> Option<String> {
        let text: String = text.trim().chars().take(LONGEST).collect();
        if text.is_empty() {
            return None;
        }
        let fresh = self.begin(false);
        self.put(true, &text, false);
        Some(json!({"type": "assist", "seq": self.seq, "text": text, "fresh": fresh}).to_string())
    }

    /// The microphone goes on: the sound follows this message.
    pub fn listen(&mut self) -> String {
        let fresh = self.begin(true);
        json!({"type": "assist", "seq": self.seq, "fresh": fresh}).to_string()
    }

    /// The same, for the reply to what the assistant asked. Saying nothing is fine then.
    pub fn listen_on(&mut self) -> String {
        let m = self.listen();
        self.asked = true;
        m
    }

    /// Everything was said, and the answer may come.
    pub fn listened(&mut self) {
        if self.doing == Doing::Listening {
            self.doing = Doing::Thinking;
        }
    }

    /// Gives up on the question. Returns the message for Home Assistant, if there is one to give up on.
    pub fn stop(&mut self) -> Option<String> {
        if self.doing == Doing::Nothing {
            return None;
        }
        self.doing = Doing::Nothing;
        self.growing = false;
        self.hearing.clear();
        Some(json!({"type": "assist", "seq": self.seq, "stop": true}).to_string())
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.fresh = true;
    }

    /// It does not work, whatever Home Assistant says.
    pub fn fail(&mut self, why: &str) {
        self.doing = Doing::Nothing;
        self.growing = false;
        self.hearing.clear();
        self.put(false, why, true);
    }

    /// Finds the words for what the assistant has set in its last answer.
    pub fn name(&mut self, all: &[Known]) {
        if let Some(l) = self.lines.last_mut().filter(|l| !l.mine && !l.bad) {
            l.words = said::place(&l.text, all);
            l.others = all.iter().map(|k| &k.id).filter(|id| l.words.iter().all(|w| w.id != **id)).cloned().collect();
        }
    }

    pub fn came(&mut self, n: News) -> Then {
        // (an answer to what was given up)
        if n.seq != self.seq || self.doing == Doing::Nothing {
            return Then::Nothing;
        }
        match n.event.as_str() {
            "listened" => {
                self.listened();
                Then::MicOff
            }
            "hearing" => {
                self.hearing = n.text.trim().into();
                Then::Nothing
            }
            "heard" => {
                self.listened();
                self.hearing.clear();
                self.put(true, &n.text, false);
                Then::MicOff
            }
            "part" => {
                self.growing &= !n.first;
                if n.text.is_empty() {
                    return Then::Nothing;
                }
                match self.lines.last_mut().filter(|_| self.growing) {
                    Some(l) => l.text.push_str(&n.text),
                    None => {
                        self.put(false, "", false);
                        self.lines.last_mut().into_iter().for_each(|l| l.text = n.text.trim_start().into());
                        self.growing = true;
                    }
                }
                Then::Nothing
            }
            "answer" => {
                let text = if n.text.trim().is_empty() { "Done" } else { n.text.trim() };
                match self.lines.last_mut().filter(|_| self.growing) {
                    Some(l) => l.text = text.into(),
                    None => self.put(false, text, false),
                }
                self.doing = Doing::Nothing;
                self.growing = false;
                Then::Over { spoken: self.spoken, answer: Some(text.into()), more: n.more || asks(text) }
            }
            "failed" if self.asked && n.text == SILENCE => {
                self.doing = Doing::Nothing;
                self.hearing.clear();
                Then::Over { spoken: self.spoken, answer: None, more: false }
            }
            "failed" => {
                self.fail(if n.text.is_empty() { "The assistant did not answer" } else { &n.text });
                Then::Over { spoken: self.spoken, answer: None, more: false }
            }
            // (from a newer integration)
            _ => Then::Nothing,
        }
    }
}

/// Whether an answer waits for a reply. Home Assistant says so only when the very last character is a question
/// mark, but assistants like to add something: "Which one? The lamp and the desk light are both on."
fn asks(text: &str) -> bool {
    let ends = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '/' | '=' | '&' | '%'));
    let marks = text.char_indices().filter(|(_, c)| matches!(c, '?' | '？' | '؟'));
    let Some(rest) = marks.map(|(i, c)| &text[i + c.len_utf8()..]).filter(|r| ends(r.chars().next())).last() else {
        return false;
    };
    rest.chars().count() <= AFTER
}

/// What could be asked, from the devices the user has: a light, a lock, a temperature.
pub fn ideas<'a>(devices: impl Iterator<Item = (String, &'a Device)>) -> Vec<String> {
    let mut found: [Option<String>; 3] = Default::default();
    for (name, d) in devices.filter(|(_, d)| d.available) {
        let (i, text) = match (d.kind.as_str(), d.class.as_deref()) {
            ("light", _) => (0, format!("Turn {} the {name}", if d.on == Some(true) { "off" } else { "on" })),
            ("lock", _) => (1, format!("Is the {name} locked?")),
            ("sensor", Some("temperature")) => (2, format!("What is the {name}?")),
            _ => continue,
        };
        found[i].get_or_insert(text);
    }
    found.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn news(seq: u64, event: &str, text: &str) -> News {
        News { seq, event: event.into(), text: text.into(), ..Default::default() }
    }

    fn texts(c: &Chat) -> Vec<(bool, &str)> {
        c.lines.iter().map(|l| (l.mine, l.text.as_str())).collect()
    }

    #[test]
    fn typed_question() {
        let mut c = Chat::default();
        assert_eq!(c.ask("  "), None);
        assert_eq!(c.ask(" Is it warm? ").unwrap(), json!({"type": "assist", "seq": 1, "text": "Is it warm?", "fresh": false}).to_string());
        assert_eq!(c.doing, Doing::Thinking);
        // an answer that comes in pieces, after a first text that is not the answer yet
        c.came(News { first: true, ..news(1, "part", "") });
        c.came(news(1, "part", "Let me "));
        c.came(news(1, "part", "look."));
        c.came(News { first: true, ..news(1, "part", "") });
        c.came(news(1, "part", " It is"));
        assert_eq!(texts(&c), [(true, "Is it warm?"), (false, "Let me look."), (false, "It is")]);
        assert_eq!(c.came(news(1, "answer", "It is 70 degrees.")), Then::Over { spoken: false, answer: Some("It is 70 degrees.".into()), more: false });
        assert_eq!(texts(&c)[2], (false, "It is 70 degrees."));
        assert_eq!(c.doing, Doing::Nothing);
        // late news changes nothing
        assert_eq!(c.came(news(1, "failed", "x")), Then::Nothing);
        assert_eq!(c.lines.len(), 3);
    }

    #[test]
    fn spoken_question() {
        let mut c = Chat::default();
        c.clear();
        assert_eq!(c.listen(), json!({"type": "assist", "seq": 1, "fresh": true}).to_string());
        assert_eq!(c.doing, Doing::Listening);
        c.came(news(1, "hearing", "Lights "));
        c.came(news(1, "hearing", "Lights of"));
        assert_eq!((c.doing, c.hearing.as_str(), c.lines.len()), (Doing::Listening, "Lights of", 0));
        assert_eq!(c.came(news(1, "listened", "")), Then::MicOff);
        // (it stays until the final words are there)
        assert_eq!(c.hearing, "Lights of");
        assert_eq!(c.came(news(1, "heard", " Lights off.")), Then::MicOff);
        assert_eq!((c.hearing.as_str(), c.lines.len()), ("", 1));
        assert_eq!(c.came(News { more: true, ..news(1, "answer", "Which ones?") }), Then::Over { spoken: true, answer: Some("Which ones?".into()), more: true });
        // the next one belongs to it
        assert!(c.listen().contains(r#""fresh":false"#));
        assert_eq!(c.came(news(2, "failed", "Nothing was understood")), Then::Over { spoken: true, answer: None, more: false });
        assert!(c.lines[2].bad);
    }

    #[test]
    fn asks_back() {
        for yes in [
            "Which room?",
            "Which one? The lamp and the desk light are both on.",
            "**Do you want me to turn it off?**",
            "Should I lock it? 🔒",
            "Did you mean \"office\"? Just say yes, or name another room.",
            "どの部屋ですか？",
        ] {
            assert!(asks(yes), "{yes}");
        }
        let long = format!("Do you know what? {}", "The light is on. ".repeat(12));
        for no in ["The lamp is on.", "", "See http://ha.local/?q=1 for more.", &long] {
            assert!(!asks(no), "{no}");
        }
        // it counts also when Home Assistant does not say so
        let mut c = Chat::default();
        c.listen();
        assert!(matches!(c.came(news(1, "answer", "Which one? Both are on.")), Then::Over { more: true, .. }));
        // and then nobody has to reply
        c.listen_on();
        assert_eq!(c.came(news(2, "failed", SILENCE)), Then::Over { spoken: true, answer: None, more: false });
        assert_eq!((c.doing, c.lines.len()), (Doing::Nothing, 1));
        c.listen_on();
        c.came(news(3, "failed", "The assistant did not answer"));
        assert!(c.lines[1].bad);
        c.listen();
        c.came(news(4, "failed", SILENCE));
        assert!(c.lines[2].bad);
    }

    #[test]
    fn giving_up() {
        let mut c = Chat::default();
        assert_eq!(c.stop(), None);
        c.ask("One");
        assert_eq!(c.stop().unwrap(), json!({"type": "assist", "seq": 1, "stop": true}).to_string());
        c.ask("Two");
        assert_eq!(c.came(news(1, "answer", "to the first")), Then::Nothing);
        assert_eq!(texts(&c), [(true, "One"), (true, "Two")]);
    }

    #[test]
    fn ideas_from_the_devices() {
        let d = |kind: &str, class: Option<&str>, on| Device { kind: kind.into(), class: class.map(Into::into), on, available: true, ..Default::default() };
        let all = [
            ("Fan", d("fan", None, Some(true))),
            ("Lamp", d("light", None, Some(true))),
            ("Other lamp", d("light", None, Some(false))),
            ("Hall humidity", d("sensor", Some("humidity"), None)),
            ("Front door", d("lock", None, None)),
        ];
        assert_eq!(ideas(all.iter().map(|(n, d)| (n.to_string(), d))), ["Turn off the Lamp", "Is the Front door locked?"]);
    }
}
