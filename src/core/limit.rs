//! Numbers that a sensor should stay between, and when to say that it does not.

use crate::core::home::number;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Limit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub below: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub above: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Below,
    Above,
}

impl Limit {
    pub fn is_empty(&self) -> bool {
        self.below.is_none() && self.above.is_none()
    }

    /// On which side of it a number is. `was`: where the one before it was. A number that has crossed a
    /// limit must come back a little further than that: one that wavers there would be reported all day.
    pub fn side(&self, value: f64, unit: &str, was: Option<Side>) -> Option<Side> {
        let back = |side, limit: f64| match unit {
            _ if was != Some(side) => 0.0,
            "%" => 2.0,
            u if u.starts_with('°') => 0.5,
            _ => limit.abs() * 0.02,
        };
        if self.above.is_some_and(|a| value > a - back(Side::Above, a)) {
            Some(Side::Above)
        } else if self.below.is_some_and(|b| value < b + back(Side::Below, b)) {
            Some(Side::Below)
        } else {
            None
        }
    }

    /// "Above 75°"
    pub fn words(&self, side: Side, unit: Option<&str>) -> String {
        let (word, limit) = match side {
            Side::Above => ("Above", self.above),
            Side::Below => ("Below", self.below),
        };
        format!("{word} {}", crate::core::home::with_unit(&number(limit.unwrap_or(0.0)), unit))
    }
}

/// A limit as typed. Ok(None): the field is empty.
pub fn typed(text: &str) -> Result<Option<f64>, ()> {
    let t = text.trim().trim_end_matches(|c: char| c == '%' || c == '°' || c.is_alphabetic()).trim().replace(',', ".");
    if t.is_empty() && text.trim().is_empty() {
        return Ok(None);
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite() && v.abs() < 1e9).map(Some).ok_or(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_that_wavers_is_reported_once() {
        let l = Limit { below: Some(60.0), above: Some(75.0) };
        let mut was = None;
        let mut said = vec![];
        for v in [70.0, 75.0, 75.1, 74.8, 75.2, 74.4, 75.3, 59.9, 60.4, 60.6] {
            let now = l.side(v, "°F", was);
            if now.is_some() && now != was {
                said.push((v, l.words(now.unwrap(), Some("°F"))));
            }
            was = now;
        }
        assert_eq!(said, [(75.1, "Above 75°".into()), (75.3, "Above 75°".into()), (59.9, "Below 60°".into())]);
        assert_eq!(was, None);
        assert_eq!(Limit::default().side(1e6, "", None), None);
    }

    #[test]
    fn what_is_typed() {
        assert_eq!((typed(""), typed(" 75 "), typed("75,5 °F"), typed("-3%")), (Ok(None), Ok(Some(75.0)), Ok(Some(75.5)), Ok(Some(-3.0))));
        assert_eq!((typed("warm"), typed("7 5"), typed("inf")), (Err(()), Err(()), Err(())));
    }
}
