//! Brightness, contrast and gamma of a monitor, and the curve that the graphics driver gets for them.
//! The numbers and the curve are those of NVIDIA Control Panel, also where Windows applies them.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Who changes the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Way {
    /// As NVIDIA Control Panel does. Only on NVIDIA cards.
    Nvidia,
    /// On any card; on NVIDIA's on top of the other.
    Windows,
}

impl Way {
    pub fn read(name: &str) -> Option<Way> {
        match name {
            "nvidia" => Some(Way::Nvidia),
            "windows" => Some(Way::Windows),
            _ => None,
        }
    }
}

/// 50, 50 and 1.00 change nothing. Vibrance is for NVIDIA cards only: 50 as well.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Levels {
    pub brightness: u8,
    pub contrast: u8,
    pub gamma: f32,
    pub vibrance: u8,
}

pub const GAMMA: (f32, f32) = (0.3, 2.8);

impl Default for Levels {
    fn default() -> Self {
        Levels { brightness: 50, contrast: 50, gamma: 1.0, vibrance: 50 }
    }
}

/// Red, green and blue, each from black to white.
pub type Ramp = [[u16; 256]; 3];

/// Windows refuses a curve that is further from the straight line than this, or says yes and does nothing.
const FURTHEST: f32 = 0.49;

pub fn straight() -> Ramp {
    let mut line = [0u16; 256];
    line.iter_mut().enumerate().for_each(|(i, v)| *v = i as u16 * 257);
    [line; 3]
}

impl Levels {
    /// As the driver counts: 100 changes nothing. Brightness and contrast go from 80 to 120, gamma from 30 to 280.
    pub fn counts(&self) -> [u32; 3] {
        let percent = |v: u8| 80 + (v.min(100) as f32 * 0.4).round() as u32;
        let gamma = if self.gamma.is_finite() { self.gamma.clamp(GAMMA.0, GAMMA.1) } else { 1.0 };
        [percent(self.brightness), percent(self.contrast), (gamma * 100.0).round() as u32]
    }

    /// The other way around. None: these cannot be such settings.
    pub fn of_counts([b, c, g]: [u32; 3], vibrance: u8) -> Option<Levels> {
        let percent = |v: u32| (80..=120).contains(&v).then(|| ((v - 80) as f32 * 2.5).round() as u8);
        Some(Levels { brightness: percent(b)?, contrast: percent(c)?, gamma: (30..=280).contains(&g).then_some(g as f32 / 100.0)?, vibrance })
    }

    /// The curve, on top of the one that was there before (such as a calibration).
    pub fn ramp(&self, base: &Ramp) -> Ramp {
        let counts = self.counts();
        if counts == Levels::default().counts() {
            return *base;
        }
        let mut out = *base;
        for (color, was) in out.iter_mut().zip(base) {
            for (i, v) in color.iter_mut().enumerate() {
                let x = i as f32 / 255.0;
                let y = curve(counts, x);
                // (between two steps of the old curve)
                let at = y * 255.0;
                let (low, part) = (at as usize, at.fract());
                let y = was[low] as f32 + (was[(low + 1).min(255)] as f32 - was[low] as f32) * part;
                *v = ((y / 65535.0).clamp(x - FURTHEST, x + FURTHEST).clamp(0.0, 1.0) * 65535.0).round() as u16;
            }
        }
        out
    }

    /// What is asked for: what it does not name stays. None: that is no such thing.
    pub fn changed(self, data: &Value) -> Option<Levels> {
        let mut to = self;
        let percent = |v: &Value| v.as_f64().filter(|v| (0.0..=100.0).contains(v)).map(|v| v.round() as u8);
        if let Some(v) = data.get("brightness") {
            to.brightness = percent(v)?;
        }
        if let Some(v) = data.get("contrast") {
            to.contrast = percent(v)?;
        }
        if let Some(v) = data.get("vibrance") {
            to.vibrance = percent(v)?;
        }
        if let Some(v) = data.get("gamma") {
            to.gamma = hundredths(v.as_f64().map(|v| v as f32).filter(|v| (GAMMA.0 - 0.001..=GAMMA.1 + 0.001).contains(v))?);
        }
        Some(to)
    }
}

/// What a brightness of `x` (0 to 1) becomes. As NVIDIA Control Panel does it: contrast around the middle, then
/// brightness, then gamma.
pub fn curve([brightness, contrast, gamma]: [u32; 3], x: f32) -> f32 {
    let part = |v: u32| v as f32 / 100.0 - 1.0;
    let c = part(contrast);
    let steep = if c > 0.0 { 1.0 / (1.0 - c) } else { 1.0 + c };
    ((x - 0.5) * steep + 0.5 + part(brightness)).clamp(0.0, 1.0).powf(100.0 / gamma.max(1) as f32)
}

pub fn hundredths(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

/// Whether two curves are the same, but for the rounding of a driver.
pub fn alike(a: &Ramp, b: &Ramp) -> bool {
    a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| a.abs_diff(*b) <= 0x180)
}

/// A name for a monitor that lasts: its model with its serial number, wherever it is plugged in. Without one:
/// its model and where it is plugged in, from the id Windows has for it.
pub fn key(id: &str, device: &str, serial: Option<&str>) -> String {
    let mut parts = id.split('#').skip(1);
    let text = match (parts.next(), parts.next(), serial) {
        (Some(model), _, Some(serial)) if !model.is_empty() => {
            // (the number itself is nobody's business)
            let mark = serial.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
            format!("{model}_{mark:08x}")
        }
        (Some(model), Some(place), _) if !model.is_empty() => format!("{model}_{place}"),
        _ => device.to_string(),
    };
    let text: String = text.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    text.split('_').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_")
}

/// The serial number in what a monitor tells about itself (EDID).
pub fn serial(edid: &[u8]) -> Option<String> {
    if edid.len() < 128 || edid[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let text = edid[54..126].chunks(18).find(|d| d[..5] == [0, 0, 0, 0xff, 0]).map(|d| {
        let t: String = d[5..].iter().take_while(|b| **b != 10).map(|b| *b as char).collect();
        t.trim().to_string()
    });
    let number = u32::from_le_bytes([edid[12], edid[13], edid[14], edid[15]]);
    // (many makers leave a filler in one of them, so both count)
    let known = |t: &String| t.chars().any(|c| c.is_ascii_alphanumeric() && c != '0');
    match (text.filter(known), number) {
        (None, 0 | 0x0101_0101 | u32::MAX) => None,
        (t, n) => Some(format!("{} {n}", t.unwrap_or_default())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_curve_goes_up_and_stays_where_windows_takes_it() {
        let base = straight();
        assert_eq!(Levels::default().ramp(&base), base);
        for brightness in [0, 50, 100] {
            for contrast in [0, 50, 100] {
                for gamma in [0.3, 1.0, 2.8, f32::NAN] {
                    let r = Levels { brightness, contrast, gamma, vibrance: 50 }.ramp(&base);
                    assert!(r[0].windows(2).all(|w| w[0] <= w[1]));
                    assert!(r[1].iter().enumerate().all(|(i, v)| (*v as i32 - i as i32 * 257).abs() <= 0x8000));
                }
            }
        }
        let middle = |l: Levels| l.ramp(&base)[2][128];
        let normal = Levels::default();
        assert!(middle(Levels { brightness: 70, ..normal }) > middle(normal) && middle(Levels { gamma: 1.5, ..normal }) > middle(normal));
        let steep = Levels { contrast: 80, ..normal }.ramp(&base);
        assert!(steep[0][40] < base[0][40] && steep[0][210] > base[0][210]);
    }

    #[test]
    fn a_monitor_is_known_wherever_it_is_plugged_in() {
        let mut edid = vec![0u8; 128];
        edid[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        assert_eq!((serial(&edid), serial(&edid[..100])), (None, None));
        edid[72..85].copy_from_slice(&[0, 0, 0, 0xff, 0, b'A', b'B', b'7', 10, 32, 32, 32, 32]);
        let one = serial(&edid);
        assert_eq!(one.as_deref(), Some("AB7 0"));
        let at = |place: &str| key(&format!(r"\\?\DISPLAY#GSM5B7F#{place}#{{x}}"), "", one.as_deref());
        assert_eq!(at("5&1&0&UID1"), at("5&2&0&UID9"));
        assert!(at("a").starts_with("gsm5b7f_") && !at("a").contains("ab7"));
    }

    #[test]
    fn as_the_driver_counts() {
        let l = Levels { brightness: 40, contrast: 65, gamma: 1.5, vibrance: 80 };
        assert_eq!((l.counts(), Levels::default().counts()), ([96, 106, 150], [100, 100, 100]));
        assert_eq!((Levels::of_counts([96, 106, 150], 80), Levels::of_counts([79, 100, 100], 50)), (Some(l), None));
        assert_eq!((curve([100, 100, 100], 0.3), curve([100, 120, 100], 0.5), curve([80, 100, 100], 0.1)), (0.3, 0.5, 0.0));
    }

    #[test]
    fn what_is_asked_for() {
        let now = Levels { brightness: 60, contrast: 40, gamma: 1.2, vibrance: 50 };
        assert_eq!(now.changed(&json!({"contrast": 65, "gamma": 1.234})), Some(Levels { brightness: 60, contrast: 65, gamma: 1.23, vibrance: 50 }));
        assert_eq!((now.changed(&json!({"contrast": 101})), now.changed(&json!({"gamma": "x"})), now.changed(&json!({"gamma": 9}))), (None, None, None));
    }

    #[test]
    fn monitors_have_lasting_names() {
        assert_eq!(key(r"\\?\DISPLAY#DELA0B1#5&2d1a&0&UID4353#{e6f0}", r"\\.\DISPLAY2", None), "dela0b1_5_2d1a_0_uid4353");
        assert_eq!(key("", r"\\.\DISPLAY2", None), "display2");
    }
}
