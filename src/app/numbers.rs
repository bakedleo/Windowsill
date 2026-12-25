//! Sensors that show a number: the graph of their last day, and the news when they get too low or too high.

use crate::app::designer::renew;
use crate::app::graph::Graph;
use crate::app::state::App;
use crate::app::ui::s;
use crate::app::{cards, sys, toast};
use crate::{LimitRow, SettingsWindow};
use std::sync::Arc;
use windowsill::core::graph::Day;
use windowsill::core::home::{number, reading, short_name, value};
use windowsill::core::limit::{typed, Limit};
use windowsill::core::pc::is_own;
use windowsill::core::protocol::{self, Device};

/// The integration has answered questions about the last day since this version.
const SINCE: (u64, u64) = (0, 8);
/// Until Home Assistant is asked again: it knows about the time this PC was asleep.
const FRESH_MS: u64 = 10 * 60_000;

/// The last day of a sensor.
pub enum Known {
    Asked,
    /// Home Assistant keeps no history of it.
    Nothing,
    Day(Day),
}

fn seconds() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Whether it is a number at all, even while there is none.
fn counts(d: &Device) -> bool {
    d.kind == "sensor" && (value(d).is_some() || d.unit.is_some())
}

impl App {
    fn answers_history(&self) -> bool {
        self.integration.as_ref().is_some_and(|v| (v.major, v.minor) >= SINCE)
    }

    /// Asks for the last day of the sensor whose page is open, if it is not here yet.
    pub(super) fn want_day(&mut self) {
        let Some(id) = self.page_device().filter(|_| self.is_online() && self.answers_history()) else {
            return;
        };
        let now = sys::mono_ms();
        let fresh = self.days.get(&id).is_some_and(|d| now < d.0 + FRESH_MS);
        if fresh || is_own(&id) || !self.device(&id).is_some_and(|d| counts(&d)) {
            return;
        }
        self.say(protocol::history(&id));
        // (what is known already stays until the answer comes)
        self.days.entry(id).or_insert((now, Known::Asked)).0 = now;
    }

    pub(super) fn day_came(&mut self, id: String, points: Option<Vec<(i64, Option<f64>)>>) {
        let now = seconds();
        let known = match points {
            Some(p) if !p.is_empty() => {
                let mut day = Day::read(&p, now);
                if let Some(d) = self.home.device(&id) {
                    day.add(now, value(&d));
                }
                if day.range(now).is_some() {
                    Known::Day(day)
                } else {
                    Known::Nothing
                }
            }
            _ => Known::Nothing,
        };
        self.days.insert(id, (sys::mono_ms(), known));
    }

    /// For the page that is open.
    pub(super) fn graph(&self) -> Option<Arc<Graph>> {
        let id = self.page_device().filter(|id| !is_own(id))?;
        let d = self.device(&id).filter(counts)?;
        // (a minute is less than a pixel; without this the page would never be the same twice)
        let now = seconds() / 60 * 60 + 60;
        Some(Arc::new(match self.days.get(&id).map(|k| &k.1) {
            Some(Known::Day(day)) => {
                let limit = self.settings.limits.get(&id).copied().unwrap_or_default();
                Graph::Day { day: day.clone(), now, unit: d.unit.clone(), limit, noon: sys::twelve_hours() }
            }
            Some(Known::Nothing) => Graph::Words("Home Assistant has no history of this sensor."),
            Some(Known::Asked) => Graph::Words("Asking for the last 24 hours"),
            None if !self.is_online() => return None,
            None if !self.answers_history() => Graph::Words("For a graph of the last 24 hours, update Windowsill in Home Assistant to 0.8.0."),
            None => Graph::Words("Asking for the last 24 hours"),
        }))
    }

    /// A sensor has told something.
    pub(super) fn number_came(&mut self, id: &str, d: &Device) {
        if let Some((_, Known::Day(day))) = self.days.get_mut(id) {
            day.add(seconds(), value(d));
        }
        // (one that does not answer for a while is not back within its limits)
        let (Some(limit), Some(v)) = (self.settings.limits.get(id).copied(), value(d)) else {
            return;
        };
        let unit = d.unit.as_deref();
        let was = self.beyond.get(id).copied();
        let side = limit.side(v, unit.unwrap_or(""), was);
        match side {
            Some(s) => self.beyond.insert(id.into(), s),
            None => self.beyond.remove(id),
        };
        if let Some(s) = side.filter(|_| side != was) {
            log::info!("a sensor is beyond its limit");
            let text = format!("{} now. {}", reading(d).unwrap_or_default(), limit.words(s, unit));
            toast::plain(&self.name_with_room(id, d), &text, &format!("device:{id}"));
        }
    }

    // ---------------------------------------------------------------- Settings

    pub fn fill_limits(&self, w: &SettingsWindow) {
        let mut rows = vec![];
        for (room, devices) in self.by_room() {
            for (id, d) in devices.iter().filter(|(id, d)| !is_own(id) && counts(d)) {
                let limit = self.settings.limits.get(id).copied().unwrap_or_default();
                let text = |v: Option<f64>| s(&v.map(number).unwrap_or_default());
                let now = value(d).and(reading(d)).map_or("no number at the moment".into(), |r| format!("{r} now"));
                rows.push(LimitRow {
                    id: s(id),
                    name: s(short_name(&d.name, &room)),
                    about: s(&format!("{room}, {now}")),
                    icon: self.icon_image(cards::device_icon(d)),
                    below: text(limit.below),
                    above: text(limit.above),
                    note: s(if self.limit_note.0 == *id { &self.limit_note.1 } else { "" }),
                });
            }
        }
        renew(w.get_limit_rows(), rows, |r| w.set_limit_rows(r));
    }

    /// One of the two numbers was typed.
    pub fn set_limit(&mut self, id: &str, above: bool, text: &str) {
        let mut limit = self.settings.limits.get(id).copied().unwrap_or_default();
        let note = match typed(text) {
            Err(()) => "This is not a number, so it was not saved",
            Ok(v) => {
                *(if above { &mut limit.above } else { &mut limit.below }) = v;
                match (limit.below, limit.above) {
                    (Some(b), Some(a)) if b >= a => "\"Below\" has to be the smaller number, so this was not saved",
                    _ => "",
                }
            }
        };
        self.limit_note = (id.into(), note.into());
        if note.is_empty() && self.settings.limits.get(id).copied().unwrap_or_default() != limit {
            self.put_limit(id, limit);
        }
        self.refresh();
    }

    fn put_limit(&mut self, id: &str, limit: Limit) {
        if limit.is_empty() {
            self.settings.limits.remove(id);
        } else {
            self.settings.limits.insert(id.into(), limit);
        }
        // (no news about what the user has just seen in Settings)
        let d = self.device(id);
        let side = d.as_ref().and_then(|d| limit.side(value(d)?, d.unit.as_deref().unwrap_or(""), None));
        match side {
            Some(s) => self.beyond.insert(id.into(), s),
            None => self.beyond.remove(id),
        };
        self.save();
    }
}
