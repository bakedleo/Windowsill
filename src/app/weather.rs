//! The weather outside, and what is expected.

use crate::app::sheet::{Draw, Maker};
use crate::app::state::App;
use crate::app::sys;
use crate::app::theme::Palette;
use chrono::{DateTime, Local, NaiveDate};
use std::sync::Arc;
use windowsill::core::home::with_unit;
use windowsill::core::protocol::{self, Device, Hour, Weekday};

/// The integration has known the weather since this version.
const SINCE: (u64, u64) = (0, 15);
/// Until Home Assistant is asked again.
const FRESH_MS: u64 = 15 * 60_000;
/// Hours beside each other.
const HOURS: usize = 6;
const HOUR: f32 = 88.0;
const DAY: f32 = 34.0;
const RAIN: u32 = 0x5aa9e6;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Forecast {
    pub hours: Vec<Hour>,
    pub days: Vec<Weekday>,
    /// False: it was asked for, and has not come yet.
    pub here: bool,
}

/// The icon Home Assistant has for it.
pub fn icon(sky: &str) -> &'static str {
    match sky {
        "clear-night" => "weather-night",
        "cloudy" => "weather-cloudy",
        "fog" => "weather-fog",
        "hail" => "weather-hail",
        "lightning" => "weather-lightning",
        "lightning-rainy" => "weather-lightning-rainy",
        "partlycloudy" => "weather-partly-cloudy",
        "pouring" => "weather-pouring",
        "rainy" => "weather-rainy",
        "snowy" => "weather-snowy",
        "snowy-rainy" => "weather-snowy-rainy",
        "sunny" => "weather-sunny",
        "windy" => "weather-windy",
        "windy-variant" => "weather-windy-variant",
        _ => "cloud-alert",
    }
}

/// Whole degrees: nobody plans with tenths.
fn degrees(t: Option<f64>) -> String {
    // (not "-0")
    t.map_or("–".into(), |t| format!("{}°", t.round() as i64))
}

/// "34°"
pub fn now(d: &Device) -> Option<String> {
    d.current.map(|_| degrees(d.current))
}

impl App {
    /// Asks for the forecast of the weather service whose page is open, if it is not here yet.
    pub(super) fn want_forecast(&mut self) {
        let knows = self.integration.as_ref().is_some_and(|v| (v.major, v.minor) >= SINCE);
        let Some(id) = self.page_device().filter(|_| self.is_online() && knows) else {
            return;
        };
        let now = sys::mono_ms();
        if self.forecasts.get(&id).is_some_and(|f| now < f.0 + FRESH_MS) || !self.device(&id).is_some_and(|d| d.kind == "weather") {
            return;
        }
        self.say(protocol::forecast(&id));
        // (what is known already stays until the answer comes)
        self.forecasts.entry(id).or_default().0 = now;
    }

    pub(super) fn forecast_came(&mut self, id: String, hours: Vec<Hour>, days: Vec<Weekday>) {
        let f = Forecast { hours, days, here: true };
        self.forecasts.insert(id, (sys::mono_ms(), Arc::new(f)));
        self.refresh();
    }

    /// For the page that is open.
    pub(super) fn forecast(&self) -> Option<Arc<Forecast>> {
        self.page_device().and_then(|id| self.forecasts.get(&id)).map(|f| f.1.clone())
    }
}

impl Maker {
    /// The sky, the temperature, and the rest of what is known about now.
    pub fn sky(&mut self, p: &Palette, d: &Device, ink: u32, y: f32) -> f32 {
        let mid = self.w / 2.0;
        self.icon(mid - 92.0, y, 84.0, 76.0, icon(d.state.as_deref().unwrap_or("")), 66.0, ink);
        self.text(mid + 4.0, y, 130.0, 76.0, &now(d).unwrap_or_default(), 44.0, 600, p.text);
        self.centered(16.0, y + 78.0, self.w - 32.0, 24.0, &windowsill::core::home::word(d), 16.0, 600, p.text);
        let mut rest = vec![];
        if let Some(h) = d.humidity {
            rest.push(format!("Humidity {}%", h.round()));
        }
        if let Some(v) = d.wind {
            rest.push(format!("Wind {}", with_unit(&format!("{}", v.round()), d.wind_unit.as_deref())));
        }
        self.centered(16.0, y + 102.0, self.w - 32.0, 20.0, &rest.join("   "), 12.0, 400, p.text_dim);
        y + 134.0
    }

    pub fn forecast(&mut self, p: &Palette, f: &Forecast, ink: u32, mut y: f32) -> f32 {
        let (x, w) = (16.0, self.w - 32.0);
        if f.hours.is_empty() && f.days.is_empty() {
            let words = if f.here { "There is no forecast from this service." } else { "Asking for the forecast" };
            self.centered(x, y, w, 24.0, words, 12.0, 400, p.text_dim);
            return y + 32.0;
        }
        let card = |m: &mut Maker, y: f32, h: f32| m.put(x, y, w, h, Draw::Box { color: p.card, border: None, radius: 14.0, hot: None }, None);
        let clock = if sys::twelve_hours() { "%-I %p" } else { "%H:%M" };
        // (the page may stay open for longer than an hour)
        let over = Local::now().timestamp() - 3600;
        let hours: Vec<&Hour> = f.hours.iter().filter(|h| h.at > over).take(HOURS).collect();
        if !hours.is_empty() {
            card(self, y, HOUR);
            let each = (w - 12.0) / HOURS as f32;
            for (i, h) in hours.iter().enumerate() {
                let at = x + 6.0 + i as f32 * each;
                let when = DateTime::from_timestamp(h.at, 0).map(|t| t.with_timezone(&Local).format(clock).to_string()).unwrap_or_default();
                self.centered(at, y + 9.0, each, 18.0, &when, 11.0, 400, p.text_dim);
                self.icon(at, y + 28.0, each, 28.0, icon(&h.sky), 23.0, ink);
                self.centered(at, y + 58.0, each, 20.0, &degrees(h.temp), 13.0, 600, p.text);
            }
            y += HOUR + 8.0;
        }
        let today = Local::now().date_naive();
        let days: Vec<(NaiveDate, &Weekday)> = f.days.iter().filter_map(|d| Some((d.day.parse().ok()?, d))).filter(|d| d.0 >= today).collect();
        if !days.is_empty() {
            card(self, y, DAY * days.len() as f32 + 12.0);
            for (i, (day, d)) in days.iter().enumerate() {
                let top = y + 6.0 + i as f32 * DAY;
                let name = if *day == today { "Today".to_string() } else { day.format("%A").to_string() };
                self.text(x + 14.0, top, 96.0, DAY, &name, 13.0, if *day == today { 600 } else { 400 }, p.text);
                self.icon(x + 106.0, top, 30.0, DAY, icon(&d.sky), 21.0, ink);
                // (a small chance is not worth a number)
                if let Some(r) = d.rain.filter(|r| *r >= 10.0) {
                    self.text(x + 142.0, top, 44.0, DAY, &format!("{}%", r.round()), 12.0, 400, RAIN);
                }
                self.centered(x + w - 100.0, top, 44.0, DAY, &degrees(d.low), 13.0, 400, p.text_dim);
                self.centered(x + w - 54.0, top, 44.0, DAY, &degrees(d.high), 13.0, 600, p.text);
            }
            y += DAY * days.len() as f32 + 20.0;
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sky_has_an_icon() {
        let all = ["clear-night", "cloudy", "exceptional", "fog", "hail", "lightning", "lightning-rainy", "partlycloudy", "pouring", "rainy", "snowy", "snowy-rainy", "sunny", "windy", "windy-variant"];
        for sky in all {
            assert_eq!(windowsill::core::glyph::known(Some(icon(sky)), "none"), icon(sky), "{sky}");
        }
        assert_eq!((degrees(Some(-0.3)).as_str(), degrees(Some(33.6)).as_str(), degrees(None).as_str()), ("0°", "34°", "–"));
    }
}
