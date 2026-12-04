//! Revisions and runs: which state of a feature someone saw, and in which life of the daemon.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Which state of a feature someone saw.
///
/// A feature has one counter, and every change of its live state takes the next number.
/// Each of its [subjects](crate::Subject) has a counter of its own.
/// A revision means something in the [run](RunId) that gave it, and in no other.
///
/// With `serde`, it is its number: `41`.
///
/// ```
/// use komrade_control_api::Revision;
///
/// let seen = Revision::new(41);
/// assert_eq!(seen.next(), Revision::new(42));
/// assert!(seen.next() > seen);
/// ```
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Revision(u64);

impl Revision {
    /// The revision of a feature before its first change.
    pub const INITIAL: Self = Self(0);

    pub const fn new(number: u64) -> Self {
        Self(number)
    }

    pub const fn number(self) -> u64 {
        self.0
    }

    /// The revision that the next change takes.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

/// Writes the number: `41`.
impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// One life of a daemon, from its start to its stop.
///
/// The daemon makes the ID once, from randomness, when it starts, and no file holds it.
/// A snapshot names the run, so a client learns of a restart when a message names another one,
/// and compares revisions of one run alone.
///
/// With `serde`, it is 16 lowercase hex digits: `"9f86d081884c7d65"`.
///
/// ```
/// use komrade_control_api::RunId;
///
/// let run: RunId = "9f86d081884c7d65".parse()?;
/// assert_eq!(run, RunId::from_random_bits(0x9f86_d081_884c_7d65));
/// assert_eq!(run.to_string(), "9f86d081884c7d65");
/// # Ok::<(), komrade_control_api::RunIdError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunId(u64);

/// The number of hex digits of a [`RunId`].
const RUN_ID_DIGITS: usize = 16;

impl RunId {
    /// The run whose ID is `bits`, which the daemon takes from the randomness of the system.
    pub const fn from_random_bits(bits: u64) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u64 {
        self.0
    }
}

/// Writes the ID as 16 lowercase hex digits: `9f86d081884c7d65`.
impl fmt::Display for RunId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:0width$x}", self.0, width = RUN_ID_DIGITS)
    }
}

/// Why a text is no [`RunId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunIdError {
    /// The text is not 16 lowercase hex digits.
    #[error("a run ID is 16 lowercase hex digits, and not `{text}`")]
    Malformed { text: String },
}

impl FromStr for RunId {
    type Err = RunIdError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let malformed = || RunIdError::Malformed {
            text: text.to_owned(),
        };
        let lowercase_hex = text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        if text.len() != RUN_ID_DIGITS || !lowercase_hex {
            return Err(malformed());
        }
        u64::from_str_radix(text, 16)
            .map(Self)
            .map_err(|_| malformed())
    }
}

impl TryFrom<String> for RunId {
    type Error = RunIdError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<RunId> for String {
    fn from(run: RunId) -> Self {
        run.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_id_keeps_its_leading_zeros() {
        let run = RunId::from_random_bits(0x2a);

        assert_eq!(run.to_string(), "000000000000002a");
        assert_eq!("000000000000002a".parse(), Ok(run));
    }

    #[test]
    fn a_run_id_is_sixteen_lowercase_hex_digits() {
        for text in [
            "",
            "9f86d081884c7d6",
            "9f86d081884c7d659",
            "9F86D081884C7D65",
            "+f86d081884c7d65",
            "9f86d081884c7d6g",
        ] {
            assert_eq!(
                text.parse::<RunId>(),
                Err(RunIdError::Malformed {
                    text: text.to_owned()
                }),
                "{text}"
            );
        }
    }
}
