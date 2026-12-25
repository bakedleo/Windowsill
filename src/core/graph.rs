//! The last 24 hours of a sensor: what Home Assistant remembers, what came since, and the line through it.

/// Seconds.
pub const DAY: i64 = 86_400;
/// A sensor that says nothing new for this long has kept its number: no slope there.
const STILL: i64 = 600;

/// Times are seconds since 1970, the oldest first. None: from then on there was no number.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Day(Vec<(i64, Option<f64>)>);

impl Day {
    /// As it comes from Home Assistant: seconds ago, and the number.
    pub fn read(points: &[(i64, Option<f64>)], now: i64) -> Day {
        let mut all: Vec<_> = points.iter().map(|(ago, v)| (now - ago, *v)).collect();
        all.sort_by_key(|p| p.0);
        Day(all)
    }

    /// Something new.
    pub fn add(&mut self, at: i64, value: Option<f64>) {
        if self.0.last().is_some_and(|p| p.1 == value || p.0 > at) {
            return;
        }
        self.0.push((at, value));
        // (the last one before the day began says how it began)
        let old = self.0.iter().take_while(|p| p.0 <= at - DAY).count();
        self.0.drain(..old.saturating_sub(1));
    }

    /// The number at some time.
    pub fn at(&self, time: i64) -> Option<f64> {
        self.0.iter().take_while(|p| p.0 <= time).last()?.1
    }

    fn since(&self, now: i64) -> impl Iterator<Item = (i64, Option<f64>)> + '_ {
        let start = now - DAY;
        let before = self.0.iter().take_while(|p| p.0 <= start).count().saturating_sub(1);
        self.0[before..].iter().map(move |p| (p.0.max(start), p.1))
    }

    /// The lowest and the highest number of the day. None: there was none.
    pub fn range(&self, now: i64) -> Option<(f64, f64)> {
        self.since(now).filter_map(|p| p.1).fold(None, |r: Option<(f64, f64)>, v| Some(r.map_or((v, v), |(a, b)| (a.min(v), b.max(v)))))
    }

    /// Lines through a field of 1 by 1, from left to right; 0 is its top. `low`, `high`: its bottom and top.
    pub fn lines(&self, now: i64, (low, high): (f64, f64)) -> Vec<Vec<(f32, f32)>> {
        let spot = |t: i64, v: f64| (((t - now + DAY) as f64 / DAY as f64) as f32, ((high - v) / (high - low)) as f32);
        let mut out = vec![];
        let mut line: Vec<(f32, f32)> = vec![];
        let mut last: Option<(i64, f64)> = None;
        for (t, v) in self.since(now) {
            if let Some((was, old)) = last {
                match v {
                    Some(_) if t - was > STILL => line.push(spot(t - STILL, old)),
                    Some(_) => {}
                    None => line.push(spot(t, old)),
                }
            }
            match v {
                Some(v) => line.push(spot(t, v)),
                None => out.push(std::mem::take(&mut line)),
            }
            last = v.map(|v| (t, v));
        }
        if let Some((_, v)) = last {
            line.push(spot(now, v));
        }
        out.push(line);
        out.retain(|l| l.len() > 1);
        out
    }
}

/// What the graph goes from and to: a little more than the numbers do, and never so little that a
/// tenth of a degree looks like a mountain.
pub fn scale((low, high): (f64, f64), unit: &str) -> (f64, f64) {
    let least = match unit {
        "%" => 8.0,
        u if u.starts_with('°') => 4.0,
        _ => (high.abs() * 0.04).max(1e-3),
    };
    let mid = (low + high) / 2.0;
    let half = ((high - low) * 0.6).max(least / 2.0);
    (mid - half, mid + half)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000;

    fn day() -> Day {
        Day::read(&[(DAY, Some(10.0)), (DAY / 2, Some(20.0)), (3600, None), (1800, Some(15.0))], NOW)
    }

    #[test]
    fn it_knows_every_time_of_the_day() {
        let d = day();
        assert_eq!(d.range(NOW), Some((10.0, 20.0)));
        assert_eq!((d.at(NOW - DAY / 2 - 1), d.at(NOW - DAY / 2), d.at(NOW - 3000), d.at(NOW)), (Some(10.0), Some(20.0), None, Some(15.0)));
        assert_eq!(d.at(NOW - 2 * DAY), None);
        assert_eq!(Day::default().range(NOW), None);
        assert_eq!(Day::read(&[(5, None)], NOW).range(NOW), None);
    }

    #[test]
    fn a_gap_ends_the_line() {
        let l = day().lines(NOW, (10.0, 20.0));
        assert_eq!(l.len(), 2);
        assert_eq!(l[0][0], (0.0, 1.0));
        // level until shortly before the change
        assert!((l[0][1].0 - (0.5 - 600.0 / 86400.0)).abs() < 1e-4 && l[0][1].1 == 1.0);
        assert_eq!(l[0][2], (0.5, 0.0));
        assert_eq!((l[0].len(), l[1].last()), (4, Some(&(1.0, 0.5))));
        assert!(Day::default().lines(NOW, (0.0, 1.0)).is_empty());
    }

    #[test]
    fn it_goes_on_and_forgets() {
        let mut d = day();
        d.add(NOW + 10, Some(15.0));
        d.add(NOW - 2000, Some(99.0));
        d.add(NOW + 60, Some(16.0));
        assert_eq!((d.at(NOW + 70), d.0.len()), (Some(16.0), 5));
        // a day later only the last one before it is left
        d.add(NOW + 60 + DAY, Some(17.0));
        assert_eq!(d.0, [(NOW + 60, Some(16.0)), (NOW + 60 + DAY, Some(17.0))]);
        assert_eq!(d.range(NOW + 100 + DAY), Some((16.0, 17.0)));
    }

    #[test]
    fn small_changes_stay_small() {
        assert_eq!(scale((70.0, 70.0), "°F"), (68.0, 72.0));
        assert_eq!(scale((60.0, 80.0), "°F"), (58.0, 82.0));
        let (a, b) = scale((0.0, 0.0), "W");
        assert!(a < b);
    }
}
