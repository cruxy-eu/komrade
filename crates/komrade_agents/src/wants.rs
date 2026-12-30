//! What an agent asks me to allow.

use std::fmt;

/// The command that an agent wants to run, or the tool that it wants to use and on what, as its CLI writes that. It is there
/// to be read by me: nothing decides by it. A command may hold a secret, so its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq)]
pub struct WantsToRun(String);

impl WantsToRun {
    /// How many characters of it are held. A hook is told a command of any length, and a report of one that is longer than
    /// a daemon takes would lose the status of its session.
    pub const LONGEST: usize = 8_000;

    /// What is left of [`LONGEST`](Self::LONGEST) to say that it was cut.
    const FOR_THE_REST: usize = 50;

    /// One that is longer than [`LONGEST`](Self::LONGEST) is cut, and says so. That fits in it too, so what was cut stays as
    /// it is when it is read again.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let length = text.chars().count();
        if length <= Self::LONGEST {
            return Self(text);
        }
        let kept = Self::LONGEST - Self::FOR_THE_REST;
        let begins: String = text.chars().take(kept).collect();
        let more = length - kept;
        Self(format!("{begins}\n[… and {more} more characters]"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for WantsToRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WantsToRun({} bytes)", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_that_is_too_long_is_cut_between_characters_and_says_so() {
        let longest = "é".repeat(WantsToRun::LONGEST);
        assert_eq!(WantsToRun::new(longest.clone()).as_str(), longest);
        let cut = WantsToRun::new(format!("{longest}éé"));
        let begins = "é".repeat(WantsToRun::LONGEST - 50);
        let expected = format!("{begins}\n[… and 52 more characters]");
        assert_eq!(cut.as_str(), expected);
        // It is read again from the disk, and by the daemon.
        assert_eq!(WantsToRun::new(cut.as_str()), cut);
    }

    #[test]
    fn no_debug_says_it() {
        let wants = WantsToRun::new("deploy --token SECRET");
        assert_eq!(format!("{wants:?}"), "WantsToRun(21 bytes)");
    }
}
