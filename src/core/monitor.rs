//! Finds the chosen monitor again. Windows' short names (\\.\DISPLAY2) are handed out anew when
//! monitors come and go, after sleep or a restart, so the monitor's own id is kept as well.

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MonitorId {
    /// \\.\DISPLAY2
    pub device: String,
    /// \\?\DISPLAY#DELA0B1#5&2d1a&0&UID4353#{...}: the model, then where it is plugged in.
    /// Empty when Windows gives none.
    pub id: String,
    pub primary: bool,
}

/// The model part of an id.
fn model(id: &str) -> Option<&str> {
    id.split('#').nth(1).filter(|m| !m.is_empty())
}

/// The chosen monitor's place in `all`. None: it is not connected now, or none was chosen.
pub fn find(all: &[MonitorId], device: &str, id: &str) -> Option<usize> {
    if id.is_empty() {
        // from an older version, or a monitor without an id
        return all.iter().position(|m| !device.is_empty() && m.device == device);
    }
    if let Some(i) = all.iter().position(|m| m.id.eq_ignore_ascii_case(id)) {
        return Some(i);
    }
    // the same model in another socket (or after a driver update)
    let same: Vec<usize> = (0..all.len()).filter(|&i| model(id).is_some() && model(&all[i].id).map(|m| m.eq_ignore_ascii_case(model(id).unwrap_or(""))).unwrap_or(false)).collect();
    let second: Vec<usize> = same.iter().copied().filter(|&i| !all[i].primary).collect();
    match (same.as_slice(), second.as_slice()) {
        ([i], _) | (_, [i]) => Some(*i),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(n: u32, id: &str, primary: bool) -> MonitorId {
        MonitorId { device: format!(r"\\.\DISPLAY{n}"), id: id.into(), primary }
    }
    const DELL: &str = r"\\?\DISPLAY#DELA0B1#5&2d1a&0&UID4353#{e6f07b5f}";
    const DELL2: &str = r"\\?\DISPLAY#DELA0B1#5&2d1a&0&UID4357#{e6f07b5f}";
    const LG: &str = r"\\?\DISPLAY#GSM5B08#5&2d1a&0&UID4355#{e6f07b5f}";

    #[test]
    fn found_by_its_id_whatever_its_short_name() {
        let all = [mon(1, LG, true), mon(2, DELL, false)];
        assert_eq!(find(&all, r"\\.\DISPLAY2", DELL), Some(1));
        // after sleep the names are others: DISPLAY2 is not the chosen one now
        let all = [mon(2, LG, true), mon(5, DELL, false)];
        assert_eq!(find(&all, r"\\.\DISPLAY2", DELL), Some(1));
        // off: not another one that has its old name
        assert_eq!(find(&[mon(2, LG, true)], r"\\.\DISPLAY2", DELL), None);
    }

    #[test]
    fn same_model_in_another_socket() {
        assert_eq!(find(&[mon(1, LG, true), mon(2, DELL2, false)], "", DELL), Some(1));
        // two alike: the one that is not the primary, when that is clear
        let all = [mon(1, DELL2, true), mon(2, &DELL.replace("4353", "4399"), false)];
        assert_eq!(find(&all, "", DELL), Some(1));
        let all = [mon(1, LG, true), mon(2, DELL2, false), mon(3, &DELL.replace("4353", "4399"), false)];
        assert_eq!(find(&all, "", DELL), None);
    }

    #[test]
    fn older_settings_and_the_primary() {
        let all = [mon(1, LG, true), mon(2, DELL, false)];
        assert_eq!(find(&all, r"\\.\DISPLAY2", ""), Some(1));
        assert_eq!(find(&all, r"\\.\DISPLAY9", ""), None);
        assert_eq!(find(&all, "", ""), None);
        assert_eq!(find(&[mon(1, "", true)], "", "odd"), None);
    }
}
