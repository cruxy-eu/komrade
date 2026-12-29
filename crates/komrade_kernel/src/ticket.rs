use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A ticket, by the key that its tracker uses: `SHOP-41`, or `#12`. Which tracker that is, nobody says, and nothing is
/// looked up.
///
/// Its text is also its serde form.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TicketKey(String);

/// Why a text is no [`TicketKey`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "the key of a ticket is 1 to {} letters, digits and signs without a space, as `SHOP-41` or `#12`",
    TicketKey::LONGEST
)]
pub struct TicketKeyError;

impl TicketKey {
    pub const LONGEST: usize = 64;

    pub fn new(key: &str) -> Result<Self, TicketKeyError> {
        // It is printed in a line of komrade, so nothing in it may change how that reads.
        let is_visible = key.bytes().all(|it| it.is_ascii_graphic());
        match (1..=Self::LONGEST).contains(&key.len()) && is_visible {
            true => Ok(Self(key.to_owned())),
            false => Err(TicketKeyError),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TicketKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for TicketKey {
    type Err = TicketKeyError;

    fn from_str(key: &str) -> Result<Self, Self::Err> {
        Self::new(key)
    }
}

impl TryFrom<String> for TicketKey {
    type Error = TicketKeyError;

    fn try_from(key: String) -> Result<Self, Self::Error> {
        Self::new(&key)
    }
}

impl From<TicketKey> for String {
    fn from(key: TicketKey) -> Self {
        key.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_one_word_as_any_tracker_writes_it() {
        for key in ["SHOP-41", "#12", "acme/widgets#12", &"a".repeat(64)] {
            let read = TicketKey::new(key).unwrap();
            assert_eq!(serde_json::to_string(&read).unwrap(), format!("\"{key}\""));
        }
        for key in [
            "",
            "SHOP 41",
            "SHOP-41\n",
            "\u{202e}14-POHS",
            &"a".repeat(65),
        ] {
            assert!(TicketKey::new(key).is_err(), "{key:?}");
        }
    }
}
