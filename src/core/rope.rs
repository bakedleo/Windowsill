//! The cables of the Patch Bay: ropes that hang between what they are plugged into, swing, and fall.

pub type Point = (f32, f32);

/// Points of a rope from one end to the other, and of the shorter one to a place where several meet.
const LONG: usize = 15;
const SHORT: usize = 8;
/// Of each step (1/60 second): what is left of the speed, and what gravity adds.
const DAMP: f32 = 0.94;
const FALL: f32 = 0.42;
const ROUNDS: usize = 14;
/// Slower than this it hangs still.
const STILL: f32 = 0.025;
/// How fast an end gets to its new place.
const GLIDE: f32 = 0.3;
/// So much of the way there is before it parts, for the boxes there.
pub const BEFORE: f32 = 0.2;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Dot {
    at: Point,
    was: Point,
    /// It is held here.
    pin: Option<Point>,
}

/// All ropes of one automation. The first leads from what starts it to what it does. Several triggers have one more each,
/// which meet at its beginning. Several actions have a whole one each from there on: it ends there too, or a little
/// further on if there are boxes that count for all of them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Net {
    dots: Vec<Dot>,
    /// Two points, and how far apart they are.
    sticks: Vec<(usize, usize, f32)>,
    ropes: Vec<Vec<usize>>,
    ends: (usize, usize),
    /// There are boxes before it parts.
    boxes: bool,
    /// Longer than the others: for one of several between the same two places.
    slack: f32,
    calm: u32,
    /// Nothing holds it any more, and it falls off the board.
    loose: bool,
    /// A point the mouse holds.
    held: Option<usize>,
}

fn far(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn between(a: Point, b: Point, t: f32) -> Point {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn mean(all: &[Point]) -> Point {
    let n = all.len().max(1) as f32;
    (all.iter().map(|p| p.0).sum::<f32>() / n, all.iter().map(|p| p.1).sum::<f32>() / n)
}

/// Where the first rope begins and ends.
fn homes(whens: &[Point], thens: &[Point], boxes: bool) -> (Point, Point) {
    let (a, b) = (mean(whens), mean(thens));
    let from = if whens.len() == 1 { a } else { between(a, b, 0.24) };
    let to = match (thens.len(), boxes) {
        (1, _) => b,
        (_, false) => from,
        _ => {
            let at = between(from, b, BEFORE);
            (at.0, at.1 + 20.0)
        }
    };
    (from, to)
}

impl Net {
    /// Straight between its ends; it falls into place from there.
    pub fn new(whens: &[Point], thens: &[Point], slack: f32, boxes: bool) -> Net {
        let mut n = Net { ends: (whens.len(), thens.len()), boxes, slack, ..Default::default() };
        if whens.is_empty() || thens.is_empty() {
            return n;
        }
        let (a, b) = homes(whens, thens, boxes);
        let trunk = n.rope(a, b, LONG, None, None);
        let (first, last) = (trunk[0], trunk[LONG - 1]);
        n.ropes.push(trunk);
        if whens.len() > 1 {
            for w in whens {
                let r = n.rope(*w, a, SHORT, None, Some(first));
                n.ropes.push(r);
            }
        }
        if thens.len() > 1 {
            for t in thens {
                let r = n.rope(b, *t, LONG, Some(last), None);
                n.ropes.push(r);
            }
        }
        for (i, at) in n.pins().into_iter().zip(whens.iter().chain(thens)) {
            n.dots[i].pin = Some(*at);
        }
        n.fit();
        n
    }

    fn rope(&mut self, a: Point, b: Point, n: usize, first: Option<usize>, last: Option<usize>) -> Vec<usize> {
        let mut all = vec![];
        for i in 0..n {
            let there = if i == 0 {
                first
            } else if i + 1 == n {
                last
            } else {
                None
            };
            all.push(there.unwrap_or_else(|| {
                let at = between(a, b, i as f32 / (n - 1) as f32);
                self.dots.push(Dot { at, was: at, pin: None });
                self.dots.len() - 1
            }));
        }
        self.sticks.extend(all.windows(2).map(|w| (w[0], w[1], 0.0)));
        all
    }

    /// The points that are plugged in: first the triggers, then the actions.
    fn pins(&self) -> Vec<usize> {
        let (w, t) = self.ends;
        let Some(trunk) = self.ropes.first() else { return vec![] };
        let mut out = if w == 1 { vec![trunk[0]] } else { self.ropes[1..=w].iter().map(|r| r[0]).collect() };
        if t == 1 {
            out.push(trunk[LONG - 1]);
        } else {
            out.extend(self.ropes[self.ropes.len() - t..].iter().map(|r| r[r.len() - 1]));
        }
        out
    }

    /// The rope that ends at this trigger or action, and whether it is its first point.
    pub fn rope_of(&self, left: bool, end: usize) -> usize {
        match (left, self.ends) {
            (true, (1, _)) | (false, (_, 1)) => 0,
            (true, _) => 1 + end,
            (false, (_, t)) => self.ropes.len() - t + end,
        }
    }

    /// As long as they have to be for the places they are plugged in.
    fn fit(&mut self) {
        let at: Vec<Point> = self.pins().iter().map(|i| self.dots[*i].at).collect();
        if at.len() != self.ends.0 + self.ends.1 {
            return;
        }
        let (whens, thens) = at.split_at(self.ends.0);
        let (a, b) = homes(whens, thens, self.boxes);
        // (where it parts it does not hang)
        if self.ends.1 > 1 && !self.loose {
            let (first, last) = (self.ropes[0][0], self.ropes[0][LONG - 1]);
            for (i, to) in [(first, a), (last, b)] {
                self.dots[i].pin = Some(to);
            }
        }
        let mut lengths = vec![];
        for (n, r) in self.ropes.iter().enumerate() {
            let (from, to) = match n {
                0 => (a, b),
                n if self.ends.0 > 1 && n <= self.ends.0 => (whens[n - 1], a),
                n => (b, thens[n - (self.ropes.len() - self.ends.1)]),
            };
            let long = match far(from, to) {
                z if z < 1.0 => 0.0,
                z if n == 0 && self.ends.1 > 1 => z * 1.004,
                z if n > 0 && n <= self.ends.0 && self.ends.0 > 1 => z * 1.02 + 3.0,
                z => z * 1.045 + 14.0,
            };
            let each = (long + if long > 0.0 { self.slack } else { 0.0 }) / (r.len() - 1) as f32;
            lengths.extend(std::iter::repeat_n(each, r.len() - 1));
        }
        for (s, l) in self.sticks.iter_mut().zip(lengths) {
            s.2 = l;
        }
    }

    /// Its ends are here now. False: it has another number of them.
    pub fn plug(&mut self, whens: &[Point], thens: &[Point], boxes: bool) -> bool {
        if self.ends != (whens.len(), thens.len()) {
            return false;
        }
        for (i, at) in self.pins().into_iter().zip(whens.iter().chain(thens)) {
            if self.dots[i].pin != Some(*at) {
                self.dots[i].pin = Some(*at);
                self.calm = 0;
            }
        }
        if std::mem::replace(&mut self.boxes, boxes) != boxes {
            self.fit();
            self.calm = 0;
        }
        true
    }

    /// The mouse has this end, or what is nearest to it.
    pub fn hold_end(&mut self, left: bool, end: usize, at: Point) {
        let i = self.pins().get(if left { end } else { self.ends.0 + end }).copied();
        if let Some(i) = i {
            self.dots[i].pin = Some(at);
            (self.dots[i].at, self.dots[i].was) = (at, at);
            self.calm = 0;
        }
    }

    /// The mouse pulls at it here. None: it lets go.
    pub fn hold(&mut self, at: Option<Point>) {
        let Some(at) = at else {
            if let Some(i) = self.held.take() {
                self.dots[i].pin = None;
                self.calm = 0;
            }
            return;
        };
        let near = |d: &(usize, &Dot)| d.1.pin.is_none();
        let i = self.held.or_else(|| self.dots.iter().enumerate().filter(near).min_by(|a, b| far(a.1.at, at).total_cmp(&far(b.1.at, at))).map(|d| d.0));
        if let Some(i) = i {
            self.held = Some(i);
            self.dots[i].pin = Some(at);
            self.calm = 0;
        }
    }

    /// Nothing holds it any more.
    pub fn drop(&mut self) {
        self.dots.iter_mut().for_each(|d| d.pin = None);
        (self.loose, self.held, self.calm) = (true, None, 0);
    }

    pub fn moves(&self) -> bool {
        self.calm < 12
    }

    /// 1/60 of a second.
    pub fn step(&mut self) {
        let mut most = 0.0f32;
        let damp = if self.loose { 0.995 } else { DAMP };
        let mut moved = false;
        for (n, d) in self.dots.iter_mut().enumerate() {
            match d.pin {
                Some(p) => {
                    let to = if far(d.at, p) < 0.4 { p } else { between(d.at, p, if self.held == Some(n) { 0.6 } else { GLIDE }) };
                    moved |= to != d.at;
                    (d.was, d.at) = (to, to);
                }
                None => {
                    let v = ((d.at.0 - d.was.0) * damp, (d.at.1 - d.was.1) * damp);
                    d.was = d.at;
                    d.at = (d.at.0 + v.0, d.at.1 + v.1 + FALL);
                }
            }
        }
        if moved {
            self.fit();
        }
        for _ in 0..ROUNDS {
            for (a, b, long) in &self.sticks {
                let (p, q) = (self.dots[*a], self.dots[*b]);
                let z = far(p.at, q.at).max(0.001);
                let o = (z - long) / z;
                let (x, y) = ((q.at.0 - p.at.0) * o, (q.at.1 - p.at.1) * o);
                let (wp, wq) = match (p.pin.is_some(), q.pin.is_some()) {
                    (true, true) => continue,
                    (true, false) => (0.0, 1.0),
                    (false, true) => (1.0, 0.0),
                    _ => (0.5, 0.5),
                };
                self.dots[*a].at = (p.at.0 + x * wp, p.at.1 + y * wp);
                self.dots[*b].at = (q.at.0 - x * wq, q.at.1 - y * wq);
            }
        }
        for d in &self.dots {
            most = most.max(far(d.at, d.was));
        }
        self.calm = if most < STILL && !moved { self.calm + 1 } else { 0 };
    }

    /// Lets it hang still at once.
    pub fn settle(&mut self) {
        for _ in 0..260 {
            self.step();
            if !self.moves() {
                break;
            }
        }
        self.dots.iter_mut().for_each(|d| d.was = d.at);
        self.calm = 100;
    }

    /// The points of each rope.
    pub fn ropes(&self) -> impl Iterator<Item = Vec<Point>> + '_ {
        (0..self.ropes.len()).map(|n| self.points(n))
    }

    pub fn points(&self, rope: usize) -> Vec<Point> {
        self.ropes.get(rope).map(|r| r.iter().map(|i| self.dots[*i].at).collect()).unwrap_or_default()
    }

    /// The place so far along a rope (0 to 1).
    pub fn on(&self, rope: usize, t: f32) -> Point {
        let Some(r) = self.ropes.get(rope) else { return (0.0, 0.0) };
        let f = t.clamp(0.0, 1.0) * (r.len() - 1) as f32;
        let i = (f as usize).min(r.len() - 2);
        between(self.dots[r[i]].at, self.dots[r[i + 1]].at, f - i as f32)
    }

    /// The nearest place on it: how far away that is, the rope, and how far along it.
    pub fn near(&self, at: Point) -> Option<(f32, usize, f32)> {
        let mut best: Option<(f32, usize, f32)> = None;
        for (n, r) in self.ropes.iter().enumerate() {
            for (i, w) in r.windows(2).enumerate() {
                let (a, b) = (self.dots[w[0]].at, self.dots[w[1]].at);
                let z = far(a, b).max(0.001).powi(2);
                let t = (((at.0 - a.0) * (b.0 - a.0) + (at.1 - a.1) * (b.1 - a.1)) / z).clamp(0.0, 1.0);
                let d = far(between(a, b, t), at);
                if best.is_none_or(|o| d < o.0) {
                    best = Some((d, n, (i as f32 + t) / (r.len() - 1) as f32));
                }
            }
        }
        best
    }

    /// How far down it is.
    pub fn low(&self) -> f32 {
        self.dots.iter().map(|d| d.at.1).fold(0.0, f32::max)
    }

    /// How high its highest point is.
    pub fn high(&self) -> f32 {
        self.dots.iter().map(|d| d.at.1).fold(f32::MAX, f32::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hangs_between_two_places() {
        let mut n = Net::new(&[(100.0, 50.0)], &[(500.0, 200.0)], 0.0, false);
        n.settle();
        assert!(!n.moves());
        let r = n.points(0);
        assert_eq!((r[0], r[14]), ((100.0, 50.0), (500.0, 200.0)));
        // below the straight line, but not far
        let sag = n.on(0, 0.5).1 - 125.0;
        assert!((20.0..110.0).contains(&sag), "{sag}");
        assert_eq!(n.near(n.on(0, 0.3)).map(|x| (x.0 < 0.01, x.1, (x.2 - 0.3).abs() < 0.02)), Some((true, 0, true)));
        assert!((n.low(), n.high()) > (200.0, 0.0));
    }

    #[test]
    fn several_meet() {
        let whens = [(100.0, 50.0), (100.0, 130.0)];
        let thens = [(500.0, 50.0), (500.0, 130.0), (500.0, 210.0)];
        let mut n = Net::new(&whens, &thens, 0.0, true);
        n.settle();
        assert_eq!(n.ropes().count(), 6);
        for (i, w) in whens.iter().enumerate() {
            assert_eq!(n.points(n.rope_of(true, i))[0], *w);
        }
        for (i, t) in thens.iter().enumerate() {
            assert_eq!(n.points(n.rope_of(false, i)).last(), Some(t));
        }
        assert_eq!(n.on(1, 1.0), n.on(0, 0.0));
        assert_eq!(n.on(4, 0.0), n.on(0, 1.0));
        let (a, b) = (n.on(0, 0.0), n.on(0, 1.0));
        assert!(a.0 > 130.0 && (40.0..90.0).contains(&(b.0 - a.0)), "{a:?} {b:?}");
        // without boxes each has a whole cable of its own
        assert!(n.plug(&whens, &thens, false));
        n.settle();
        assert!(far(n.on(0, 0.0), n.on(0, 1.0)) < 0.5);
        let sag = n.on(3, 0.5).1 - between(n.on(3, 0.0), thens[0], 0.5).1;
        assert!(sag > 15.0, "{sag}");
    }

    #[test]
    fn swings_and_falls() {
        let mut n = Net::new(&[(100.0, 50.0)], &[(500.0, 50.0)], 0.0, false);
        n.settle();
        // an end glides to its new place
        assert!(n.plug(&[(100.0, 50.0)], &[(500.0, 200.0)], false) && n.moves());
        assert!(!n.plug(&[(100.0, 50.0), (100.0, 90.0)], &[(500.0, 200.0)], false));
        n.step();
        assert!((90.0..110.0).contains(&n.points(0)[14].1));
        n.settle();
        // it can be pulled at, and goes back
        let was = n.on(0, 0.5);
        n.hold(Some((was.0, was.1 - 60.0)));
        (0..40).for_each(|_| n.step());
        assert!(n.on(0, 0.5).1 < was.1 - 30.0);
        n.hold(None);
        n.settle();
        assert!(far(n.on(0, 0.5), was) < 4.0);
        n.drop();
        (0..120).for_each(|_| n.step());
        assert!(n.high() > 900.0);
        assert!(Net::new(&[], &[(1.0, 1.0)], 0.0, false).ropes().next().is_none());
    }
}
