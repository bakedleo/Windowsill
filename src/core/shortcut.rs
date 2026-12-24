//! The keyboard shortcut that opens the popup, as text ("Ctrl+Alt+H") and as Windows wants it.

pub const ALT: u32 = 1;
pub const CTRL: u32 = 2;
pub const SHIFT: u32 = 4;
pub const WIN: u32 = 8;
const MODS: [(u32, &str); 4] = [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")];
const NAMED: [(u32, &str); 11] = [
    (0x20, "Space"),
    (0x21, "Page Up"),
    (0x22, "Page Down"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2D, "Insert"),
    (0xC0, "`"),
];

/// Modifiers and the virtual key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    pub mods: u32,
    pub key: u32,
}

fn key_name(key: u32) -> Option<String> {
    match key {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(key).map(String::from),
        0x70..=0x87 => Some(format!("F{}", key - 0x6F)),
        _ => NAMED.iter().find(|n| n.0 == key).map(|n| n.1.to_string()),
    }
}

impl Shortcut {
    /// None: such a shortcut would take a key away that is needed for typing, or it has no name here.
    pub fn new(mods: u32, key: u32) -> Option<Shortcut> {
        let spare = (0x7C..=0x87).contains(&key); // F13 to F24
        (key_name(key).is_some() && (spare || mods & (CTRL | ALT | WIN) != 0)).then_some(Shortcut { mods, key })
    }

    pub fn parse(text: &str) -> Option<Shortcut> {
        let mut mods = 0;
        let mut key = None;
        for part in text.split('+') {
            match MODS.iter().find(|m| m.1 == part) {
                Some(m) => mods |= m.0,
                None => key = (1..=255u32).find(|k| key_name(*k).as_deref() == Some(part)),
            }
        }
        Shortcut::new(mods, key?)
    }
}

impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for (_, name) in MODS.iter().filter(|m| self.mods & m.0 != 0) {
            write!(f, "{name}+")?;
        }
        f.write_str(&key_name(self.key).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_as_text() {
        for t in ["Ctrl+Alt+H", "Win+F5", "Ctrl+Shift+Page Up", "F13", "Alt+`"] {
            assert_eq!(Shortcut::parse(t).unwrap().to_string(), t);
        }
        for t in ["", "H", "Shift+H", "Ctrl+", "Ctrl+Alt", "F5"] {
            assert_eq!(Shortcut::parse(t), None, "{t}");
        }
    }
}
