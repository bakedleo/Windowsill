//! Theme and colour schemes: every colour the app draws with, computed from one seed colour.
//! Each icon of the pack has a scheme built on a colour of its own; "default" uses the Windows
//! accent colour on neutral greys. Text keeps a contrast of at least 4.5:1.

use crate::core::icon::{icon_style, ICONS};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ThemeMode {
    Light,
    Dark,
    /// Light or dark, whichever Windows apps use. Also anything a newer version wrote.
    #[default]
    #[serde(other)]
    Windows,
}

/// The scheme with the Windows accent colour.
pub const DEFAULT_SCHEME: &str = "default";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "Stored")]
pub struct Appearance {
    pub theme: ThemeMode,
    /// Id of an icon of the pack.
    pub icon: String,
    /// "default" or the id of the icon whose colours to use; only when `match_icon` is off.
    pub scheme: String,
    pub match_icon: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance { theme: ThemeMode::Windows, icon: ICONS[0].id.into(), scheme: ICONS[0].id.into(), match_icon: true }
    }
}

/// What a settings file may have.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Stored {
    theme: ThemeMode,
    icon: Option<String>,
    scheme: Option<String>,
    match_icon: Option<bool>,
    /// 0.1.0 had only this: "windows" or "windowsill".
    colors: Option<String>,
}

impl From<Stored> for Appearance {
    fn from(s: Stored) -> Self {
        let usual = Appearance::default();
        let windows = s.colors.as_deref() == Some("windows");
        Appearance {
            theme: s.theme,
            icon: s.icon.unwrap_or(usual.icon),
            scheme: s.scheme.unwrap_or(if windows { DEFAULT_SCHEME.into() } else { usual.scheme }),
            match_icon: s.match_icon.unwrap_or(!windows),
        }
    }
}

impl Appearance {
    pub fn is_dark(&self, windows_is_dark: bool) -> bool {
        match self.theme {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::Windows => windows_is_dark,
        }
    }

    /// The seed colour of the scheme in use; None for the Windows accent colour.
    pub fn seed(&self) -> Option<u32> {
        let id = if self.match_icon { icon_style(&self.icon).id } else { self.scheme.as_str() };
        ICONS.iter().find(|i| i.id == id).map(|i| i.seed)
    }
}

/// The colours of one theme and scheme, 0xRRGGBB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: u32,
    pub card: u32,
    pub card_hover: u32,
    pub border: u32,
    pub hover: u32,
    pub pressed: u32,
    pub line: u32,
    pub text: u32,
    pub text_dim: u32,
    pub text_faint: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub ok: u32,
    pub warn: u32,
    pub err: u32,
}

/// The palette for a seed colour (None: neutral greys with `windows_accent`).
pub fn palette(seed: Option<u32>, dark: bool, windows_accent: u32) -> Palette {
    let accent = accent_of(seed.unwrap_or(windows_accent), dark);
    let tint = |base: u32, t: f32| match seed {
        Some(_) => mix(base, accent, t),
        None => base,
    };
    let mut p = if dark {
        Palette {
            dark,
            bg: tint(0x1e1e1e, 0.07),
            card: tint(0x2a2a2a, 0.08),
            card_hover: tint(0x323232, 0.09),
            border: tint(0x1b1b1b, 0.06),
            hover: tint(0x363636, 0.09),
            pressed: tint(0x303030, 0.08),
            line: tint(0x3a3a3a, 0.10),
            text: 0xffffff,
            text_dim: 0xd0d0d0,
            text_faint: 0x9a9a9a,
            accent,
            on_accent: 0x000000,
            ok: 0x6ccb5f,
            warn: 0xfce100,
            err: 0xff99a4,
        }
    } else {
        Palette {
            dark,
            bg: tint(0xf5f5f5, 0.09),
            card: tint(0xfdfdfd, 0.03),
            card_hover: tint(0xf8f8f8, 0.06),
            border: tint(0xe5e5e5, 0.12),
            hover: tint(0xebebeb, 0.12),
            pressed: tint(0xe1e1e1, 0.14),
            line: tint(0xe0e0e0, 0.14),
            text: 0x1a1a1a,
            text_dim: 0x5c5c5c,
            text_faint: 0x767676,
            accent,
            on_accent: 0xffffff,
            ok: 0x0f7b0f,
            warn: 0x9d5d00,
            err: 0xc42b1c,
        }
    };
    let surfaces = [p.bg, p.card, p.card_hover, p.hover];
    let toward = p.text;
    for c in [&mut p.text_dim, &mut p.text_faint, &mut p.accent, &mut p.ok, &mut p.warn, &mut p.err] {
        *c = readable(*c, &surfaces, toward);
    }
    p
}

/// `c` moved toward `toward` until it reads at 4.5:1 on every surface.
fn readable(c: u32, surfaces: &[u32], toward: u32) -> u32 {
    (0..=40).map(|i| mix(c, toward, i as f32 / 40.0)).find(|c| surfaces.iter().all(|s| contrast(*c, *s) >= 4.5)).unwrap_or(toward)
}

/// The seed's hue and chroma at the lightness Windows 11 uses for controls. The Slint widgets
/// do the same with the accent colour they are given, so both match.
fn accent_of(seed: u32, dark: bool) -> u32 {
    let l = to_oklch(if dark { 0x60cdff } else { 0x005fb8 }).0;
    let (_, c, h) = to_oklch(seed);
    from_oklch(l, c, h)
}

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let x = ((a >> s) & 0xff) as f32;
        let y = ((b >> s) & 0xff) as f32;
        ((x + (y - x) * t).round() as u32) << s
    };
    // (as see-through as `a`)
    ch(16) | ch(8) | ch(0) | (a & 0xff00_0000)
}

/// `c`, see-through: `opacity` 1 is all of it. How much shows through is kept in the highest byte, so that
/// a plain 0xRRGGBB is a solid color.
pub fn clear(c: u32, opacity: f32) -> u32 {
    (c & 0xffffff) | (((1.0 - opacity.clamp(0.0, 1.0)) * 255.0).round() as u32) << 24
}

fn linear(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| {
        let v = ((c >> s) & 0xff) as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
}

/// WCAG contrast ratio, 1..=21.
pub fn contrast(a: u32, b: u32) -> f32 {
    let lum = |c| {
        let [r, g, b] = linear(c);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (x, y): (f32, f32) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn to_oklch(c: u32) -> (f32, f32, f32) {
    let [r, g, b] = linear(c);
    let l = (0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_99 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let ll = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let aa = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let bb = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (ll, aa.hypot(bb), bb.atan2(aa))
}

fn from_oklch(l: f32, c: f32, h: f32) -> u32 {
    let (a, b) = (c * h.cos(), c * h.sin());
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let rgb = [4.076_741_7 * l_ - 3.307_711_6 * m + 0.230_969_94 * s, -1.268_438 * l_ + 2.609_757_4 * m - 0.341_319_4 * s, -0.004_196_086 * l_ - 0.703_418_6 * m + 1.707_614_7 * s];
    rgb.iter().fold(0, |acc, v| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (acc << 8) | (v * 255.0).round() as u32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_reads_in_every_scheme_and_theme() {
        let seeds = std::iter::once((DEFAULT_SCHEME, None)).chain(ICONS.iter().map(|i| (i.id, Some(i.seed))));
        for (id, seed) in seeds {
            for dark in [false, true] {
                let p = palette(seed, dark, 0x0078d4);
                for (what, c) in [("text", p.text), ("dim", p.text_dim), ("faint", p.text_faint), ("accent", p.accent), ("ok", p.ok), ("warn", p.warn), ("err", p.err)] {
                    for s in [p.bg, p.card, p.card_hover, p.hover] {
                        assert!(contrast(c, s) >= 4.5, "{id} dark={dark} {what} {c:06x} on {s:06x}: {:.2}", contrast(c, s));
                    }
                }
                assert!(contrast(p.on_accent, p.accent) >= 4.5, "{id} dark={dark}: on accent {:06x}", p.accent);
            }
        }
    }

    #[test]
    fn oklch_round_trip() {
        for c in [0x005fb8, 0x60cdff, 0xd51f46, 0x808080] {
            let (l, ch, h) = to_oklch(c);
            assert!(contrast(from_oklch(l, ch, h), c) < 1.02, "{c:06x}");
        }
    }

    #[test]
    fn schemes_and_settings_of_0_1_0() {
        let read = |t: &str| serde_json::from_str::<Appearance>(t).unwrap();
        assert_eq!(read("{}"), Appearance::default());
        assert_eq!(read(r#"{"theme":"dark","colors":"windowsill"}"#).seed(), Some(ICONS[0].seed));
        let old = read(r#"{"theme":"dark","colors":"windows"}"#);
        assert_eq!((old.theme, old.seed()), (ThemeMode::Dark, None));
        let mut a = Appearance { icon: "honey".into(), ..Default::default() };
        assert_eq!(a.seed(), Some(icon_style("honey").seed));
        a.match_icon = false;
        a.scheme = "ice".into();
        assert_eq!(a.seed(), Some(icon_style("ice").seed));
        assert_eq!(read(&serde_json::to_string(&a).unwrap()), a);
    }

    #[test]
    fn theme_mode() {
        let mut a = Appearance::default();
        assert!(a.is_dark(true) && !a.is_dark(false));
        a.theme = ThemeMode::Light;
        assert!(!a.is_dark(true));
        a.theme = ThemeMode::Dark;
        assert!(a.is_dark(false));
    }
}
