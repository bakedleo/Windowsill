//! The look of the popup: a color for every kind of device, tiles that stand out a little, and hardly any
//! glow. The four numbers are the user's choice from the look tuner; the formulas are the tuner's.

use crate::app::cards;
use crate::app::theme::Palette;
use crate::app::tiles::is_active;
use windowsill::core::appearance::{clear, contrast, mix};
use windowsill::core::pc::is_own;
use windowsill::core::protocol::Device;

const WHITE: u32 = 0xffffff;
pub const INK: u32 = 0x12181a;

/// How strong the colors are, how bright it all is, how much what is on glows, and how far tiles stand out.
const COLOR: f32 = 0.75;
const BRIGHT: f32 = 0.25;
const GLOW: f32 = 0.15;
const DEPTH: f32 = 0.50;
/// The two colors of what is warm.
const WARM: (u32, u32) = (0xff9a4d, 0xe8602f);
const COLD: (u32, u32) = (0x6cc6ff, 0x2f7fdc);
const OPEN: (u32, u32) = (0xffa85c, 0xe0633a);
const GREEN: (u32, u32) = (0x8be28f, 0x2a9f5e);
const TEAL: (u32, u32) = (0x5fe3d0, 0x1b9aa8);
const INDIGO: (u32, u32) = (0xa9b8ff, 0x5c6ad8);
const PURPLE: (u32, u32) = (0xc79bff, 0x8052dc);
const CORAL: (u32, u32) = (0xff9d8a, 0xdf5767);
const PINK: (u32, u32) = (0xff9cc0, 0xd2517f);
const BLUE: (u32, u32) = (0x7fb8ff, 0x436fdc);
const YELLOW: (u32, u32) = (0xffc857, 0xf09a2a);

/// The line of a graph: the color of the device, as far as it is seen well on a card.
pub fn graph(p: &Palette, id: &str, d: &Device) -> u32 {
    let (light, deep) = hues(p, id, d);
    tone(if p.dark { light } else { mix(deep, 0x000000, 0.1) })
}

/// The colors of a device: from the lighter to the deeper one.
pub fn hues(p: &Palette, id: &str, d: &Device) -> (u32, u32) {
    let state = d.state.as_deref().unwrap_or("");
    match d.kind.as_str() {
        "light" => match d.color.as_deref().and_then(cards::rgb).filter(|_| d.can_color && d.kelvin.is_none()) {
            Some(c) => (mix(c, WHITE, 0.2), mix(c, 0x000000, 0.12)),
            None => YELLOW,
        },
        "climate" => match d.mode.as_deref().unwrap_or(state) {
            "cool" | "dry" | "fan_only" => COLD,
            _ => WARM,
        },
        "lock" if matches!(state, "unlocked" | "open" | "jammed") => OPEN,
        "lock" => GREEN,
        "fan" | "vacuum" => TEAL,
        "humidifier" => BLUE,
        "media_player" | "volume" => PURPLE,
        "scene" | "script" => CORAL,
        "camera" | "event" => INDIGO,
        "weather" => match state {
            "sunny" | "partlycloudy" | "exceptional" => YELLOW,
            "clear-night" => INDIGO,
            _ => BLUE,
        },
        cards::MACRO => PINK,
        "sensor" | "binary_sensor" => match d.class.as_deref().unwrap_or("") {
            "temperature" | "heat" | "smoke" | "gas" | "carbon_monoxide" | "problem" | "safety" => CORAL,
            "humidity" | "moisture" | "cold" | "water" => BLUE,
            "door" | "window" | "opening" | "garage_door" | "lock" | "tamper" => OPEN,
            "motion" | "occupancy" | "presence" | "sound" | "vibration" => PURPLE,
            "battery" | "battery_charging" | "carbon_dioxide" | "aqi" => GREEN,
            "power" | "energy" | "illuminance" | "light" | "voltage" | "current" => YELLOW,
            _ => TEAL,
        },
        "cover" | "valve" | "select" | "input_select" | "number" | "input_number" => INDIGO,
        _ if is_own(id) => (p.accent, mix(p.accent, 0x000000, 0.2)),
        _ => TEAL,
    }
}

/// The colors of the popup itself, with the tint of the chosen color scheme.
pub fn popup(p: &Palette) -> Palette {
    let base = if p.dark { mix(0x0f1518, 0x36444c, BRIGHT) } else { mix(0xdfe5e8, 0xf4f7f8, BRIGHT) };
    // (without a scheme the background is a plain gray)
    let plain = grey(p.bg) & 0xff;
    let tint = |s: u32| ((base >> s & 0xff) as i32 + (p.bg >> s & 0xff) as i32 - plain as i32).clamp(0, 255) as u32;
    let bg = tint(16) << 16 | tint(8) << 8 | tint(0);
    let card = if p.dark { mix(bg, WHITE, 0.055 + 0.05 * BRIGHT) } else { mix(bg, WHITE, 0.75) };
    let to = |k: f32| mix(card, p.text, k);
    Palette { bg, card, card_hover: to(0.05), hover: to(0.09), pressed: to(0.05), line: mix(bg, p.text, if p.dark { 0.16 } else { 0.10 }), ..*p }
}

fn grey(c: u32) -> u32 {
    let v = (0.3 * (c >> 16 & 0xff) as f32 + 0.59 * (c >> 8 & 0xff) as f32 + 0.11 * (c & 0xff) as f32).round() as u32;
    v << 16 | v << 8 | v
}

/// A color as strong as chosen.
pub fn tone(c: u32) -> u32 {
    mix(grey(c), c, (0.15 + COLOR).min(1.0))
}

/// How a tile and what is on it are drawn.
#[derive(Clone, Copy)]
pub struct Look {
    pub back: u32,
    pub glow: Option<u32>,
    pub text: u32,
    pub dim: u32,
    /// What the icon stands on, and the icon.
    pub disc: u32,
    pub icon: u32,
    /// A button, and the one that is chosen with the words on it.
    pub key: u32,
    pub chosen: (u32, u32),
    /// A slider: all of it, and up to where it is.
    pub track: u32,
    pub fill: u32,
}

/// `c` moved toward `to` until it can be told from `on`.
fn until(c: u32, to: u32, on: u32, least: f32) -> u32 {
    (0..=20).map(|i| mix(c, to, i as f32 / 20.0)).find(|c| contrast(on, *c) >= least).unwrap_or(to)
}

/// The color of a word that is a control, on a surface of this color.
pub fn word(p: &Palette, (a, b): (u32, u32), on: u32) -> u32 {
    if p.dark {
        until(tone(a), WHITE, on, 5.0)
    } else {
        until(tone(b), 0x000000, on, 4.8)
    }
}

/// The palette with another color for what is chosen.
pub fn in_its_color(p: &Palette, c: u32) -> Palette {
    Palette { accent: c, on_accent: if contrast(WHITE, c) >= 4.5 { WHITE } else { INK }, ..*p }
}

/// The back of a button on a card.
pub fn key(p: &Palette) -> u32 {
    clear(p.text, if p.dark { 0.10 } else { 0.07 })
}

pub fn look(p: &Palette, (a, b): (u32, u32), active: bool, usable: bool) -> Look {
    let (a, b) = (tone(a), tone(b));
    let night = 1.0 - BRIGHT;
    if active && usable {
        // (as deep on a light popup as on a dark one)
        let base = if p.dark { p.card } else { 0x30383c };
        let back = until(mix(mix(base, mix(a, b, 0.6), 0.3 + 0.7 * COLOR), 0x000000, 0.42 * night), 0x000000, WHITE, 4.0);
        return Look {
            back,
            glow: Some(b),
            text: WHITE,
            dim: mix(back, WHITE, 0.84),
            disc: mix(b, a, 0.35),
            icon: WHITE,
            key: mix(back, 0x000000, 0.22),
            chosen: (0xf1f5f5, INK),
            track: mix(back, 0x000000, 0.3),
            fill: 0xf1f5f5,
        };
    }
    let back = mix(p.card, b, if p.dark { 0.13 } else { 0.08 } * COLOR);
    let disc = mix(back, b, if p.dark { 0.32 } else { 0.22 } * COLOR);
    let chosen = mix(mix(p.card, b, 0.35 + 0.6 * COLOR), 0x000000, 0.25 * night);
    let icon = mix(p.text_dim, a, 0.25 + 0.75 * COLOR);
    let look = Look {
        back,
        glow: None,
        text: p.text,
        dim: p.text_dim,
        disc,
        icon: if p.dark { icon } else { until(b, 0x000000, disc, 3.2) },
        key: mix(back, p.text, 0.09),
        chosen: (chosen, if contrast(WHITE, chosen) >= 3.6 { WHITE } else { INK }),
        track: mix(back, p.text, 0.14),
        fill: if p.dark { mix(p.text_dim, a, 0.3 + 0.7 * COLOR) } else { until(b, 0x000000, back, 3.0) },
    };
    if usable {
        return look;
    }
    Look { back: p.card, text: p.text_faint, dim: p.text_faint, disc: mix(p.card, p.text, 0.06), icon: mix(p.text_faint, p.card, 0.35), ..look }
}

/// How a surface stands out: its color at the top and at the bottom, the light on its upper edge, and the
/// shadow: how far down, how wide, how dark.
pub struct Relief {
    pub top: u32,
    pub bottom: u32,
    pub edge: u32,
    pub shadow: (f32, f32, f32),
}

pub fn relief(p: &Palette, c: u32) -> Relief {
    let k = if p.dark { 1.0 } else { 0.45 };
    Relief {
        top: mix(c, WHITE, 0.13 * DEPTH),
        bottom: mix(c, 0x000000, 0.16 * DEPTH * k),
        edge: clear(WHITE, 0.2 * DEPTH),
        shadow: (1.0 + 3.0 * DEPTH, 2.0 + 7.0 * DEPTH, 0.5 * DEPTH * k),
    }
}

/// The glow around a tile: how wide and how strong.
pub const HALO: (f32, f32) = (6.0 + 34.0 * GLOW, 0.15 + 0.75 * GLOW);

/// Faint light on the background behind a tile that is on.
#[derive(Clone, Copy, PartialEq)]
pub struct Light {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub color: u32,
    pub k: f32,
}

pub fn light(p: &Palette, id: &str, d: &Device, x: f32, y: f32, small: bool) -> Option<Light> {
    let on = d.available && is_active(d);
    on.then(|| Light { x, y, r: 170.0, color: tone(hues(p, id, d).1), k: if small { 0.6 } else { 0.8 } * GLOW })
}

/// How large an icon is on what it stands on.
pub const ICON: f32 = 0.61;
