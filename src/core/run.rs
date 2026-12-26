//! Goes through the actions of an automation (auto.rs), one after the other, into the blocks and out of them.

use crate::core::auto::Part;

struct Level {
    steps: Vec<Part>,
    at: usize,
    /// These are the actions of a repeat, for the so many-th time.
    round: Option<(Part, u32)>,
}

pub struct Walk {
    levels: Vec<Level>,
}

#[derive(Debug, PartialEq)]
pub enum Next {
    Do(Part),
    /// A repeat begins anew. (One that never ends should not hold up everything else.)
    Round,
    End,
}

impl Walk {
    pub fn new(steps: Vec<Part>) -> Walk {
        Walk { levels: vec![Level { steps, at: 0, round: None }] }
    }

    /// These come next.
    pub fn insert(&mut self, steps: Vec<Part>) {
        self.levels.push(Level { steps, at: 0, round: None });
    }

    /// `met`: whether all of these conditions are met now.
    pub fn next(&mut self, met: &mut dyn FnMut(&[Part]) -> bool) -> Next {
        loop {
            let Some(l) = self.levels.last_mut() else { return Next::End };
            let Some(p) = l.steps.get(l.at).cloned() else {
                if let Some((p, n)) = &mut l.round {
                    let more = match p.is.as_str() {
                        "while" => met(&p.ifs),
                        "until" => !met(&p.ifs),
                        _ => (*n as f64) < p.number.unwrap_or(1.0),
                    };
                    if more {
                        *n = n.saturating_add(1);
                        l.at = 0;
                        return Next::Round;
                    }
                }
                self.levels.pop();
                continue;
            };
            l.at += 1;
            if p.off {
                continue;
            }
            match p.kind.as_str() {
                "if" => {
                    let steps = if met(&p.ifs) { p.then } else { p.other };
                    self.insert(steps);
                }
                "choose" => {
                    let i = p.options.iter().position(|o| met(&o.ifs));
                    self.insert(i.map_or(p.other, |i| p.options[i].then.clone()));
                }
                "repeat" => {
                    let begins = match p.is.as_str() {
                        "while" => met(&p.ifs),
                        "until" => true,
                        _ => p.number.unwrap_or(1.0) >= 1.0,
                    };
                    // (without anything to do it would go round and round for nothing)
                    if begins && p.then.iter().any(|p| !p.off) {
                        self.levels.push(Level { steps: p.then.clone(), at: 0, round: Some((p, 1)) });
                    }
                }
                // (to Windows this is two things)
                "output" | "input" if p.is == "all" => self.insert(["not_calls", "calls"].map(|is| Part { is: is.into(), ..p.clone() }).to_vec()),
                "stop" => {
                    self.levels.clear();
                    return Next::End;
                }
                _ => return Next::Do(p),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::auto::Opt;

    fn p(kind: &str) -> Part {
        Part { kind: kind.into(), ..Default::default() }
    }

    /// The kinds that are done. A condition is met if its kind is in `yes`.
    fn go(steps: Vec<Part>, yes: &[&str]) -> Vec<String> {
        let mut w = Walk::new(steps);
        let mut out = vec![];
        for _ in 0..50 {
            match w.next(&mut |c| c.iter().all(|c| yes.contains(&c.kind.as_str()))) {
                Next::Do(p) => out.push(format!("{}{}", p.kind, p.is)),
                Next::Round => out.push("-".into()),
                Next::End => return out,
            }
        }
        out
    }

    #[test]
    fn blocks() {
        let fork = Part { ifs: vec![p("x")], then: vec![p("a")], other: vec![p("b")], ..p("if") };
        assert_eq!(go(vec![fork.clone(), p("c")], &["x"]), ["a", "c"]);
        assert_eq!(go(vec![fork.clone(), p("c")], &[]), ["b", "c"]);
        let opt = |c: &str, a: &str| Opt { ifs: vec![p(c)], then: vec![p(a)] };
        let choose = Part { options: vec![opt("x", "a"), opt("y", "b")], other: vec![p("c")], ..p("choose") };
        assert_eq!(go(vec![choose.clone()], &["x", "y"]), ["a"]);
        assert_eq!(go(vec![choose.clone()], &["y"]), ["b"]);
        assert_eq!(go(vec![choose], &[]), ["c"]);
        let off = Part { off: true, ..p("a") };
        assert_eq!(go(vec![off, Part { is: "all".into(), ..p("output") }], &[]), ["outputnot_calls", "outputcalls"]);
        // Stop ends all of it
        assert_eq!(go(vec![Part { then: vec![p("a"), p("stop")], ..p("if") }, p("b")], &[]), ["a"]);
    }

    #[test]
    fn again_and_again() {
        let repeat = |is: &str, n: f64| Part { is: is.into(), number: Some(n), ifs: vec![p("x")], then: vec![p("a")], ..p("repeat") };
        assert_eq!(go(vec![repeat("times", 3.0), p("b")], &[]), ["a", "-", "a", "-", "a", "b"]);
        assert_eq!(go(vec![repeat("while", 0.0), p("b")], &[]), ["b"]);
        assert_eq!(go(vec![repeat("until", 0.0), p("b")], &["x"]), ["a", "b"]);
        assert_eq!(go(vec![repeat("while", 0.0)], &["x"]).len(), 50);
        assert_eq!(go(vec![Part { then: vec![], ..repeat("while", 0.0) }], &["x"]).len(), 0);
    }
}
