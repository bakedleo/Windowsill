//! Notifications that Home Assistant sends: what they can have, how Windows is told to show them, and the
//! short history of them.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

/// How many the history keeps.
pub const KEPT: usize = 30;
/// Windows takes 5 KB for a whole notification, and shows a few lines of it.
const LONG_TEXT: usize = 700;
const LONG_LINE: usize = 120;

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Button {
    pub action: String,
    pub title: String,
}

/// As it comes from Home Assistant (custom_components/windowsill/notifications.py).
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Notice {
    pub id: String,
    pub tag: Option<String>,
    pub title: Option<String>,
    pub message: String,
    pub buttons: Vec<Button>,
    /// What stands in the empty field for a reply. None: there is no such field.
    pub reply: Option<String>,
    /// What a click opens: a web address, or a page of Home Assistant that starts with a slash.
    pub url: Option<String>,
    /// The id of a room.
    pub room: Option<String>,
    pub sound: String,
    pub critical: bool,
    /// Read out, and with `only_aloud` not shown at all (after a chime, unless that is false).
    pub aloud: bool,
    pub only_aloud: bool,
    pub chime: bool,
    /// Base64.
    pub picture: Option<String>,
}

impl Notice {
    pub fn read(data: &Value) -> Option<Notice> {
        let mut n = Notice::deserialize(data).ok()?;
        // (the id becomes part of a file name)
        if n.id.is_empty() || n.id.len() > 64 || !n.id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        n.buttons.truncate(5);
        Some(n)
    }

    /// The name Windows knows it by. A later one with the same name takes its place.
    pub fn name(&self) -> String {
        self.tag.as_deref().map_or_else(|| self.id.clone(), name_of_tag)
    }

    /// What Windows is to show. `picture`: a file. `urgent`: Windows knows notifications that ask to be
    /// shown while Do not disturb is on.
    pub fn xml(&self, picture: Option<&Path>, urgent: bool) -> String {
        let id = &self.id;
        let scenario = if self.critical && urgent { " scenario=\"urgent\"" } else { "" };
        let mut x = format!("<toast launch=\"open:{id}\"{scenario}><visual><binding template=\"ToastGeneric\">");
        if let Some(t) = self.title.as_deref().filter(|t| !t.trim().is_empty()) {
            x += &format!("<text>{}</text>", clean(t, LONG_LINE));
        }
        x += &format!("<text>{}</text>", clean(&self.message, LONG_TEXT));
        if let Some(p) = picture {
            x += &format!("<image src=\"{}\"/>", clean(&file_url(p), 1000));
        }
        x += "</binding></visual>";
        if self.reply.is_some() || !self.buttons.is_empty() {
            x += "<actions>";
            if let Some(hint) = &self.reply {
                x += &format!("<input id=\"reply\" type=\"text\" placeHolderContent=\"{}\"/>", clean(hint, LONG_LINE));
                x += &format!("<action content=\"Send\" arguments=\"reply:{id}\" hint-inputId=\"reply\" activationType=\"background\"/>");
            }
            for (i, b) in self.buttons.iter().enumerate() {
                x += &format!("<action content=\"{}\" arguments=\"press:{id}:{i}\" activationType=\"background\"/>", clean(&b.title, 60));
            }
            x += "</actions>";
        }
        x += match self.sound.as_str() {
            "none" => "<audio silent=\"true\"/>",
            "message" => "<audio src=\"ms-winsoundevent:Notification.IM\"/>",
            "mail" => "<audio src=\"ms-winsoundevent:Notification.Mail\"/>",
            "reminder" => "<audio src=\"ms-winsoundevent:Notification.Reminder\"/>",
            _ => "",
        };
        x + "</toast>"
    }
}

/// A notification of the app itself. `launch`: what a click on it is (see `Used`).
pub fn plain_xml(title: &str, text: &str, launch: &str) -> String {
    format!(
        "<toast launch=\"{}\"><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        clean(launch, 1000),
        clean(title, LONG_LINE),
        clean(text, LONG_TEXT)
    )
}

/// A timer that is over: rings until somebody reacts.
pub fn timer_xml(title: &str, text: &str, name: &str) -> String {
    format!(
        "<toast launch=\"stop:\" scenario=\"alarm\"><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual><actions><action content=\"Stop\" arguments=\"stop:\" activationType=\"background\"/><action content=\"1 more minute\" arguments=\"{}\" activationType=\"background\"/></actions><audio src=\"ms-winsoundevent:Notification.Looping.Alarm2\" loop=\"true\"/></toast>",
        clean(title, LONG_LINE),
        clean(text, LONG_TEXT),
        clean(&format!("again:{name}"), 200)
    )
}

/// Windows allows 64 characters at most, and compares them without regard to case.
pub fn name_of_tag(tag: &str) -> String {
    hex::encode(&Sha256::digest(tag.as_bytes())[..16])
}

/// For XML, with "..." when it is too long.
fn clean(text: &str, long: usize) -> String {
    let short: String = match text.char_indices().nth(long) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.into(),
    };
    let mut out = String::new();
    for c in short.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\n' => out += "&#10;",
            '\t' => out.push(' '),
            // (not allowed in XML at all: the whole notification would be lost)
            c if c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

fn file_url(p: &Path) -> String {
    let mut out = String::from("file:///");
    for b in p.to_string_lossy().replace('\\', "/").bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b':' | b'.' | b'-' | b'_' => out.push(b as char),
            b => out += &format!("%{b:02X}"),
        }
    }
    out
}

/// What was done with a notification, as Windows hands it back.
#[derive(Debug, Clone, PartialEq)]
pub enum Used {
    /// A click on one of Home Assistant's.
    Open(String),
    /// One of its buttons.
    Press(String, usize),
    Reply(String),
    /// A click on the news about a device.
    Device(String),
    /// "1 more minute" for the timer with this name.
    Again(String),
    /// A click on the summary of those that waited.
    Notices,
    /// A click on one about an update.
    Updates,
    /// It only had to go away.
    Stop,
    /// Just a click.
    Nothing,
}

impl Used {
    pub fn read(arguments: &str) -> Used {
        let (what, rest) = arguments.split_once(':').unwrap_or((arguments, ""));
        match what {
            "open" => Used::Open(rest.into()),
            "reply" => Used::Reply(rest.into()),
            "press" => match rest.split_once(':').and_then(|(id, n)| Some((id, n.parse().ok()?))) {
                Some((id, n)) => Used::Press(id.into(), n),
                None => Used::Nothing,
            },
            "device" => Used::Device(rest.into()),
            "updates" => Used::Updates,
            "again" => Used::Again(rest.into()),
            "notices" => Used::Notices,
            "stop" => Used::Stop,
            _ => Used::Nothing,
        }
    }
}

/// For Home Assistant: a pressed button, or a reply.
pub fn answer(seq: u64, id: &str, action: &str, reply: Option<&str>) -> String {
    let mut m = json!({"type": "notification_answer", "seq": seq, "id": id, "action": action});
    if let Some(r) = reply {
        m["reply"] = r.into();
    }
    m.to_string()
}

/// The full address behind `url`. Only web pages: nothing that would start a program.
pub fn page(url: &str, home: &str) -> Option<String> {
    if url.chars().any(|c| c.is_control()) {
        return None;
    }
    if url.starts_with('/') && !url.starts_with("//") {
        return Some(format!("{home}{url}"));
    }
    let l = url.to_ascii_lowercase();
    (l.starts_with("https://") || l.starts_with("http://")).then(|| url.to_string())
}

/// One that came, as the history remembers it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Past {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    pub title: String,
    pub text: String,
    /// Seconds since 1970.
    pub at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<String>,
    /// What each of its buttons is called in Home Assistant.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
    pub seen: bool,
}

/// The last notifications, the newest first.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct History(Vec<Past>);

impl History {
    pub fn load(file: &Path) -> History {
        let read = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok());
        read.unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let new = file.with_extension("new");
        std::fs::write(&new, serde_json::to_string(self)?)?;
        std::fs::rename(new, file)
    }

    pub fn add(&mut self, n: &Notice, at: i64) {
        if let Some(t) = &n.tag {
            self.remove(t);
        }
        let cut = |t: &str| t.chars().take(4000).collect::<String>();
        let past = Past {
            id: n.id.clone(),
            tag: n.tag.clone(),
            title: cut(n.title.as_deref().unwrap_or_default().trim()),
            text: cut(n.message.trim()),
            at,
            url: n.url.clone(),
            room: n.room.clone(),
            actions: n.buttons.iter().map(|b| b.action.clone()).collect(),
            seen: false,
        };
        self.0.insert(0, past);
        self.0.truncate(KEPT);
    }

    pub fn remove(&mut self, tag: &str) {
        self.0.retain(|p| p.tag.as_deref() != Some(tag));
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn get(&self, id: &str) -> Option<&Past> {
        self.0.iter().find(|p| p.id == id)
    }

    pub fn all(&self) -> &[Past] {
        &self.0
    }

    pub fn unseen(&self) -> bool {
        self.0.iter().any(|p| !p.seen)
    }

    pub fn see(&mut self) {
        self.0.iter_mut().for_each(|p| p.seen = true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(v: Value) -> Notice {
        Notice::read(&v).unwrap()
    }

    #[test]
    fn everything_goes_to_windows() {
        let n = notice(json!({
            "id": "a1", "title": "Garage & door", "message": "Open <20> \u{1}minutes\nnow", "reply": "Say \"yes\"",
            "buttons": [{"action": "close", "title": "Close it"}, {"action": "x", "title": "Later"}],
            "sound": "mail", "critical": true, "tag": "Garage", "later": 1,
        }));
        let x = n.xml(Some(Path::new(r"C:\Users\Jörg K\a1.png")), true);
        assert!(x.starts_with("<toast launch=\"open:a1\" scenario=\"urgent\">"));
        assert!(x.contains("<text>Garage &amp; door</text><text>Open &lt;20&gt; minutes&#10;now</text><image src=\"file:///C:/Users/J%C3%B6rg%20K/a1.png\"/>"));
        assert!(x.contains("placeHolderContent=\"Say &quot;yes&quot;\""));
        assert!(x.contains("<action content=\"Later\" arguments=\"press:a1:1\""));
        assert!(x.contains("Notification.Mail"));
        assert!(!n.xml(None, false).contains("urgent"));
        assert_eq!(n.name().len(), 32);
        assert_ne!(n.name(), name_of_tag("garage"));
    }

    #[test]
    fn a_plain_one_has_only_its_text() {
        let n = notice(json!({"id": "a1", "message": "x".repeat(5000), "title": " "}));
        let x = n.xml(None, true);
        assert_eq!(x.matches("<text>").count(), 1);
        assert!(x.len() < 1000 && x.contains("…"));
        assert!(!x.contains("<actions>") && !x.contains("<audio"));
        assert_eq!(n.name(), "a1");
    }

    #[test]
    fn a_strange_id_is_refused() {
        for id in ["", "../../x", "a b"] {
            assert_eq!(Notice::read(&json!({"id": id, "message": "x"})), None);
        }
        assert_eq!(Notice::read(&json!({"id": "a", "message": 7})), None);
    }

    #[test]
    fn what_comes_back_is_understood() {
        assert_eq!(Used::read("open:a1"), Used::Open("a1".into()));
        assert_eq!(Used::read("press:a1:2"), Used::Press("a1".into(), 2));
        assert_eq!(Used::read("reply:a1"), Used::Reply("a1".into()));
        assert_eq!(Used::read("device:lock.x:y"), Used::Device("lock.x:y".into()));
        assert_eq!(Used::read("press:a1"), Used::Nothing);
        assert_eq!(Used::read(""), Used::Nothing);
        assert_eq!(Used::read("again:my: tea"), Used::Again("my: tea".into()));
        assert_eq!(Used::read("stop:"), Used::Stop);
        assert!(timer_xml("T", "x", "a\"&b").contains("arguments=\"again:a&quot;&amp;b\""));
        let a: Value = serde_json::from_str(&answer(3, "a1", "reply", Some("On my way"))).unwrap();
        assert_eq!(a, json!({"type": "notification_answer", "seq": 3, "id": "a1", "action": "reply", "reply": "On my way"}));
    }

    #[test]
    fn only_web_pages_are_opened() {
        let home = "http://home:8123";
        assert_eq!(page("/lovelace/garage", home).as_deref(), Some("http://home:8123/lovelace/garage"));
        assert_eq!(page("HTTPS://example.com", home).as_deref(), Some("HTTPS://example.com"));
        for bad in ["file:///C:/x.exe", "calc.exe", "//server/share", r"\\server\x", "ms-settings:", "https://x\ny", ""] {
            assert_eq!(page(bad, home), None, "{bad}");
        }
    }

    #[test]
    fn the_history_is_short_and_a_tag_is_in_it_once() {
        let mut h = History::default();
        for i in 0..40 {
            h.add(&notice(json!({"id": format!("n{i}"), "message": "x"})), i);
        }
        assert_eq!((h.all().len(), h.all()[0].id.as_str()), (KEPT, "n39"));
        h.add(&notice(json!({"id": "g1", "message": "open", "tag": "garage", "buttons": [{"action": "close", "title": "Close"}]})), 50);
        h.add(&notice(json!({"id": "g2", "message": "closed", "tag": "garage"})), 51);
        assert!(h.get("g1").is_none() && h.get("g2").is_some() && h.unseen());
        h.see();
        assert!(!h.unseen());
        let text = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<History>(&text).unwrap(), h);
        h.remove("garage");
        assert!(h.get("g2").is_none());
    }
}
