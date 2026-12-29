use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// What tells the journal of a daemon from every other one, and from one that was begun anew: six characters of `a-z`
/// and `0-9`. The number of an entry says something only next to it.
///
/// Its text is also its serde form.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct JournalId(String);

/// Why a text is no [`JournalId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the ID of a journal is six characters of `a-z` and `0-9`: `{id}`")]
pub struct JournalIdError {
    pub id: String,
}

impl JournalId {
    pub const LENGTH: usize = 6;

    /// What an ID is made of.
    pub const CHARACTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789";

    pub fn new(id: &str) -> Result<Self, JournalIdError> {
        if id.len() == Self::LENGTH && id.chars().all(|c| Self::CHARACTERS.contains(c)) {
            Ok(Self(id.to_owned()))
        } else {
            Err(JournalIdError { id: id.into() })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for JournalId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for JournalId {
    type Err = JournalIdError;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::new(id)
    }
}

impl TryFrom<String> for JournalId {
    type Error = JournalIdError;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::new(&id)
    }
}

impl From<JournalId> for String {
    fn from(id: JournalId) -> Self {
        id.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_six_plain_characters() {
        assert_eq!(JournalId::new("7f3a9c").unwrap().to_string(), "7f3a9c");
        for id in ["", "7f3a9", "7f3a9cd", "7F3A9C", "7f3a9-", "7f3a\u{e9}"] {
            assert!(JournalId::new(id).is_err(), "{id}");
        }
    }
}
