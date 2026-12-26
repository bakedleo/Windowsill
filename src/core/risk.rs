//! What asks first: a click in the wrong place should not unlock a door.

use crate::core::protocol::{Action, Device};

/// "unlocking", for "Ask before unlocking". None: nothing about this device is risky.
pub fn risk(d: &Device) -> Option<&'static str> {
    match (d.kind.as_str(), d.class.as_deref().unwrap_or("")) {
        ("lock", _) => Some("unlocking"),
        ("cover", "garage" | "gate" | "door") => Some("opening"),
        // (this PC's own)
        ("button", "sleep") => Some("sleep"),
        ("button", "hibernating") => Some("hibernating"),
        ("button", "restarting") => Some("restarting"),
        ("button", "shutting down") => Some("shutting down"),
        ("button", "signing out") => Some("signing out"),
        _ => None,
    }
}

/// The question before doing something risky, and the word on its button.
pub fn question(d: &Device, name: &str, action: &Action) -> Option<(String, &'static str)> {
    match (risk(d)?, action) {
        ("unlocking", Action::Press("unlock" | "open")) => Some((format!("Unlock {name}?"), "Unlock")),
        ("opening", Action::Press("open") | Action::Level(1..)) => Some((format!("Open {name}?"), "Open")),
        ("sleep", Action::Press("run")) => Some(("Put this PC to sleep?".into(), "Sleep")),
        ("hibernating", Action::Press("run")) => Some(("Hibernate this PC?".into(), "Hibernate")),
        ("restarting", Action::Press("run")) => Some(("Restart this PC?".into(), "Restart")),
        ("shutting down", Action::Press("run")) => Some(("Shut this PC down?".into(), "Shut Down")),
        ("signing out", Action::Press("run")) => Some(("Sign out of Windows?".into(), "Sign Out")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_risky_way_asks() {
        let d = |kind: &str, class: &str| Device { kind: kind.into(), class: Some(class.into()), ..Default::default() };
        let q = |d: &Device, a: &'static str| question(d, "X", &Action::Press(a)).map(|q| q.0);
        assert_eq!(q(&d("lock", ""), "unlock").as_deref(), Some("Unlock X?"));
        assert_eq!(q(&d("lock", ""), "lock"), None);
        assert_eq!(q(&d("cover", "garage"), "open").as_deref(), Some("Open X?"));
        assert_eq!(q(&d("cover", "garage"), "close"), None);
        assert_eq!(q(&d("cover", "blind"), "open"), None);
        // its slider opens it too
        let to = |class: &str, l: u8| question(&d("cover", class), "X", &Action::Level(l)).is_some();
        assert_eq!((to("garage", 40), to("garage", 0), to("blind", 40)), (true, false, false));
        assert_eq!(q(&d("button", "restart"), "run"), None);
    }
}
