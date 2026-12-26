//! Notifications that Home Assistant sends: what they can have, what is done with them, and the short
//! history of them.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

/// How many the history keeps.
pub const KEPT: usize = 30;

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
    /// "mdi:weather-pouring"
    pub icon: Option<String>,
    pub sound: String,
    pub critical: bool,
    /// It stays, and later ones with its tag only change it. With `ring` such a change is worth a sound.
    pub live: bool,
    pub ring: bool,
    /// Percent, and the words below the bar.
    pub progress: Option<f64>,
    pub progress_left: Option<String>,
    pub progress_right: Option<String>,
    /// Only a silent change (worked out here).
    #[serde(skip)]
    pub update: bool,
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
        if n.id.is_empty() || n.id.len() > 64 || !n.id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        n.buttons.truncate(5);
        n.progress = n.progress.filter(|p| p.is_finite()).map(|p| p.clamp(0.0, 100.0));
        Some(n)
    }
}

/// What was done with a notification.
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
    /// A click on one about what this PC shares.
    ThisPc,
    /// The background service is to be updated.
    ServiceUpdate,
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
            "this-pc" => Used::ThisPc,
            "service-update" => Used::ServiceUpdate,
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
    /// Of the app itself: what a click on it is (see `Used::read`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub launch: String,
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
            ..Past::default()
        };
        self.put(past);
    }

    /// A silent change of a live one: it stays where it is, and read or not.
    pub fn update(&mut self, n: &Notice, at: i64) {
        let Some(i) = self.0.iter().position(|p| p.tag.is_some() && p.tag == n.tag) else {
            return self.add(n, at);
        };
        let old = self.0[i].clone();
        self.add(n, old.at);
        let mut new = self.0.remove(0);
        new.seen = old.seen;
        self.0.insert(i.min(self.0.len()), new);
    }

    /// One of the app itself. Returns its id.
    pub fn add_own(&mut self, title: &str, text: &str, launch: &str, at: i64) -> String {
        let n = self.0.iter().filter(|p| p.at == at).count();
        let id = format!("own{at}x{n}");
        self.put(Past { id: id.clone(), title: title.into(), text: text.into(), at, launch: launch.into(), ..Past::default() });
        id
    }

    fn put(&mut self, p: Past) {
        self.0.insert(0, p);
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

    /// Returns whether that is news.
    pub fn see_one(&mut self, id: &str) -> bool {
        self.0.iter_mut().find(|p| p.id == id && !p.seen).map(|p| p.seen = true).is_some()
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
        let own = h.add_own("Front door", "Unlocked", "device:lock.x", 60);
        assert_eq!(h.get(&own).map(|p| Used::read(&p.launch)), Some(Used::Device("lock.x".into())));
        assert_ne!(h.add_own("Back door", "Unlocked", "", 60), own);
        assert!(h.see_one(&own) && !h.see_one(&own) && h.unseen());
        h.remove("garage");
        assert!(h.get("g2").is_none());
    }
}
