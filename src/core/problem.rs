//! Why an update did not work, in words for people. (The log has the details.)

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// GitHub does not answer, or not as it should.
    Unreachable,
    /// The release has not all of its files yet.
    Incomplete,
    /// Wrong checksum or signature.
    Rejected,
    Other,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Problem {}

impl Problem {
    /// Of an error with a `Problem` as its context; any other is `Other`.
    pub fn of(e: &anyhow::Error) -> Problem {
        e.downcast_ref::<Problem>().copied().unwrap_or(Problem::Other)
    }

    pub fn text(self, app: &str) -> String {
        match self {
            Problem::Unreachable => format!("GitHub can't be reached. {app} tries again later."),
            Problem::Incomplete => format!("This release is not complete yet. {app} tries again later."),
            Problem::Rejected => "The download failed its checks and was thrown away.".into(),
            Problem::Other => "The update could not be installed. The logs say why (About, Logs).".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{anyhow, Context};

    #[test]
    fn found_again_in_an_error() {
        let e = Err::<(), _>(anyhow!("SHA-256 mismatch")).context(Problem::Rejected).context("version 1.2.3").unwrap_err();
        assert_eq!(Problem::of(&e), Problem::Rejected);
        assert!(format!("{e:#}").contains("SHA-256 mismatch"));
        assert_eq!(Problem::of(&anyhow!("disk full")), Problem::Other);
    }

    #[test]
    fn no_technical_words() {
        for p in [Problem::Unreachable, Problem::Incomplete, Problem::Rejected, Problem::Other] {
            let t = p.text("Windowsill");
            assert!(t.ends_with('.') || t.ends_with(')'), "{t}");
            assert!(!t.contains("HTTP") && !t.contains("SHA"), "{t}");
        }
    }
}
