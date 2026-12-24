//! Home Assistant's address as people type or paste it.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub tls: bool,
    pub host: String,
    pub port: u16,
}

/// "homeassistant.local:8123/lovelace/0" and the like. Without http or https in front, a name on the
/// home network means http on port 8123 (how Home Assistant comes), any other name https.
pub fn parse(typed: &str) -> Option<Address> {
    let t = typed.trim();
    let (scheme, rest) = match t.split_once("://") {
        Some((s, r)) => (Some(s.to_ascii_lowercase()), r),
        None => (None, t),
    };
    let place = rest.split(['/', '\\', '?', '#']).next()?.rsplit('@').next()?.trim().to_ascii_lowercase();
    let (host, port) = if let Some(end) = place.strip_prefix('[').and_then(|_| place.find(']')) {
        // [fe80::1]:8123
        let port = match &place[end + 1..] {
            "" => None,
            p => Some(p.strip_prefix(':')?.parse().ok()?),
        };
        (place[..=end].to_string(), port)
    } else {
        match place.split_once(':') {
            Some((h, p)) => (h.to_string(), if p.is_empty() { None } else { Some(p.parse::<u16>().ok()?) }),
            None => (place, None),
        }
    };
    let host = host.trim_end_matches('.').to_string();
    let good = |c: char| c.is_alphanumeric() || "-._".contains(c);
    if host.is_empty() || !(host.starts_with('[') || host.chars().all(good)) || port == Some(0) {
        return None;
    }
    let home = !host.contains('.')
        || host.starts_with('[')
        || host.parse::<std::net::Ipv4Addr>().is_ok()
        || [".local", ".lan", ".home", ".internal", ".home.arpa"].iter().any(|s| host.ends_with(s));
    let (tls, usual) = match scheme.as_deref() {
        Some("https" | "wss") => (true, 443),
        Some("http" | "ws") => (false, 80),
        Some(_) => return None,
        None if home || port == Some(8123) => (false, 8123),
        None => (port != Some(80), 443),
    };
    Some(Address { tls, host, port: port.unwrap_or(usual) })
}

impl Address {
    fn place(&self) -> String {
        if self.port == if self.tls { 443 } else { 80 } {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// For people, and to store.
    pub fn url(&self) -> String {
        format!("{}://{}", if self.tls { "https" } else { "http" }, self.place())
    }

    pub fn ws_url(&self, path: &str) -> String {
        format!("{}://{}{path}", if self.tls { "wss" } else { "ws" }, self.place())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_understood() {
        for (typed, want) in [
            ("homeassistant.local", "http://homeassistant.local:8123"),
            (" homeassistant.local:8123/lovelace/0 ", "http://homeassistant.local:8123"),
            ("192.168.1.20", "http://192.168.1.20:8123"),
            ("192.168.1.20:80", "http://192.168.1.20"),
            ("http://192.168.1.20", "http://192.168.1.20"),
            ("HTTPS://Home.Example.com/", "https://home.example.com"),
            ("home.example.com", "https://home.example.com"),
            ("home.example.com:8443", "https://home.example.com:8443"),
            ("home.example.com:8123", "http://home.example.com:8123"),
            ("https://homeassistant:8123", "https://homeassistant:8123"),
            ("http://user@ha:8123/x?y#z", "http://ha:8123"),
            ("[fe80::1]", "http://[fe80::1]:8123"),
            ("http://[fe80::1]:80", "http://[fe80::1]"),
        ] {
            assert_eq!(parse(typed).map(|a| a.url()).as_deref(), Some(want), "{typed}");
        }
        for bad in ["", "https://", "//", "ftp://x", "a b", "ha:port", "ha:0", "ha:99999", "[::1"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        // what is stored reads back the same
        let a = parse("home.example.com").unwrap();
        assert_eq!(parse(&a.url()), Some(a.clone()));
        assert_eq!(a.ws_url("/api/x"), "wss://home.example.com/api/x");
    }
}
