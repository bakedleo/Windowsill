//! The graph on the page of a sensor.

use crate::app::paint::G;
use crate::app::text::{self, font, Align};
use crate::app::theme::Palette;
use chrono::{DateTime, Local, TimeDelta, Timelike};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::HDC;
use windowsill::core::appearance::mix;
use windowsill::core::graph::{scale, Day, DAY};
use windowsill::core::home::{number, with_unit};
use windowsill::core::limit::Limit;

pub const HEIGHT: f32 = 176.0;

/// What there is to show for a sensor.
#[derive(Debug, Clone, PartialEq)]
pub enum Graph {
    /// Why there is none (yet).
    Words(&'static str),
    Day {
        day: Day,
        now: i64,
        unit: Option<String>,
        limit: Limit,
        noon: bool,
    },
}

fn clock(t: i64, noon: bool, minutes: bool) -> String {
    let Some(t) = DateTime::from_timestamp(t, 0).map(|t| t.with_timezone(&Local)) else {
        return String::new();
    };
    let how = match (noon, minutes) {
        (true, true) => "%-I:%M %p",
        (true, false) => "%-I %p",
        (false, _) => "%H:%M",
    };
    t.format(how).to_string()
}

/// Midnight, six, noon and six within the last day.
fn hours(now: i64) -> Vec<i64> {
    let Some(t) = DateTime::from_timestamp(now, 0).map(|t| t.with_timezone(&Local)) else {
        return vec![];
    };
    let whole = t - TimeDelta::seconds((t.minute() * 60 + t.second()) as i64);
    (0..24).map(|h| whole - TimeDelta::hours(h)).filter(|t| t.hour() % 6 == 0).map(|t| t.timestamp()).collect()
}

/// `mouse`: where it is, from left to right, while it is over the graph.
#[allow(clippy::too_many_arguments)]
pub fn paint(g: &G, dc: HDC, r: RECT, s: f32, p: &Palette, color: u32, graph: &Graph, mouse: Option<i32>) {
    let px = |v: f32| (v * s).round() as i32;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    g.round_rect(r.left, r.top, w, h, 14.0 * s, p.card, 255);
    let small = font(12.0, 400, s);
    let line = |top: i32, high: i32| RECT { left: r.left + px(14.0), right: r.right - px(14.0), top, bottom: top + high };
    let Graph::Day { day, now, unit, limit, noon } = graph else {
        if let Graph::Words(words) = graph {
            let room = w - px(40.0);
            let lines = text::wrap(words, small, room, 3);
            let top = r.top + (h - lines.len() as i32 * px(18.0)) / 2;
            for (i, l) in lines.iter().enumerate() {
                text::draw(dc, line(top + i as i32 * px(18.0), px(18.0)), l, small, p.text_dim, Align::Center);
            }
        }
        return;
    };
    let Some(range) = day.range(*now) else { return };
    let (low, high) = scale(range, unit.as_deref().unwrap_or(""));
    let (left, top, wide, tall) = (r.left + px(14.0), r.top + px(40.0), w - px(28.0), h - px(40.0) - px(32.0));
    let across = |t: i64| left + ((t - now + DAY) as f64 / DAY as f64 * wide as f64).round() as i32;
    let down = |v: f64| top + ((high - v) / (high - low) * tall as f64).round() as i32;
    let one = s.max(1.0).floor() as i32;

    let faint = mix(p.card, p.text_faint, 0.35);
    for t in hours(*now) {
        let x = across(t);
        g.round_rect(x, top, one, tall, 0.0, faint, 255);
        let half = px(26.0);
        // (it would stick out at the side)
        if x - half >= r.left && x + half <= r.right {
            text::draw(
                dc,
                RECT { left: x - half, right: x + half, top: r.bottom - px(26.0), bottom: r.bottom - px(8.0) },
                &clock(t, *noon, false),
                small,
                p.text_dim,
                Align::Center,
            );
        }
    }
    let base = (top + tall) as f32;
    for l in day.lines(*now, (low, high)) {
        let at: Vec<(f32, f32)> = l.iter().map(|(x, y)| (left as f32 + x * wide as f32, top as f32 + y * tall as f32)).collect();
        g.area(&at, base, color, 46);
        g.curve(&at, color, 2.0 * s);
    }
    for v in [limit.below, limit.above].into_iter().flatten().filter(|v| *v > low && *v < high) {
        g.round_rect(left, down(v), wide, one, 0.0, 0xe0633a, 200);
    }

    text::draw(dc, line(r.top + px(10.0), px(20.0)), "Last 24 hours", small, p.text_dim, Align::Left);
    let with = |v: f64| with_unit(&number(v), unit.as_deref());
    let time = mouse.map(|x| now - DAY + ((x - left) as f64 / wide.max(1) as f64 * DAY as f64) as i64).filter(|t| (now - DAY..=*now).contains(t));
    let right = match time.map(|t| (t, day.at(t))) {
        Some((t, v)) => {
            let x = across(t);
            g.round_rect(x, top, one, tall, 0.0, p.text_dim, 255);
            if let Some(v) = v {
                g.circle(x as f32, down(v) as f32, 4.5 * s, p.text);
            }
            format!("{} at {}", v.map_or("Nothing".into(), with), clock(t, *noon, true))
        }
        None if range.0 == range.1 => with(range.0),
        None => format!("{} to {}", with(range.0), with(range.1)),
    };
    text::draw(dc, line(r.top + px(10.0), px(20.0)), &right, font(12.0, 600, s), p.text, Align::Right);
}

/// Only the line, over all of `r`.
pub fn curve(g: &G, r: RECT, s: f32, color: u32, graph: &Graph, area: bool) {
    let Graph::Day { day, now, unit, .. } = graph else { return };
    let Some(range) = day.range(*now) else { return };
    let ends = scale(range, unit.as_deref().unwrap_or(""));
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32 - 3.0 * s);
    let base = r.bottom as f32;
    for l in day.lines(*now, ends) {
        let at: Vec<(f32, f32)> = l.iter().map(|(x, y)| (r.left as f32 + x * w, r.top as f32 + 1.5 * s + y * h)).collect();
        if area {
            g.area(&at, base, color, 52);
        }
        g.curve(&at, color, 2.0 * s);
    }
}
