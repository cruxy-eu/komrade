use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// What names a question to me: `q-4k2m9x7a`. Whoever asks makes it, at random or of the dialog that asks, so asking a second time asks nothing new,
/// and a daemon that started again gets the same question under the same name.
///
/// Its text is also its serde form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct QuestionId(String);

/// Why a text is no [`QuestionId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "the ID of a question is `q-` and eight characters of `a-z` and `0-9`, as `q-4k2m9x7a`: `{id}`"
)]
pub struct QuestionIdError {
    pub id: String,
}

impl QuestionId {
    /// How many characters come after `q-`.
    pub const LENGTH: usize = 8;

    /// What these are made of.
    pub const CHARACTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789";

    /// Also of the characters alone, as somebody types it.
    pub fn new(id: &str) -> Result<Self, QuestionIdError> {
        let characters = id.strip_prefix("q-").unwrap_or(id);
        let is_known = |c| Self::CHARACTERS.contains(c);
        if characters.len() == Self::LENGTH && characters.chars().all(is_known) {
            Ok(Self(format!("q-{characters}")))
        } else {
            Err(QuestionIdError { id: id.into() })
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for QuestionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for QuestionId {
    type Err = QuestionIdError;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        Self::new(id)
    }
}

impl TryFrom<String> for QuestionId {
    type Error = QuestionIdError;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::new(&id)
    }
}

impl From<QuestionId> for String {
    fn from(id: QuestionId) -> Self {
        id.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_eight_plain_characters_that_may_be_typed_alone() {
        for id in ["q-4k2m9x7a", "4k2m9x7a"] {
            assert_eq!(QuestionId::new(id).unwrap().as_str(), "q-4k2m9x7a");
        }
        let id = QuestionId::new("q-4k2m9x7a").unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), r#""q-4k2m9x7a""#);
        for id in ["", "q-", "q-4k2m9x7", "q-4K2M9X7A", "815", "q-4k2m9x7ab"] {
            assert!(QuestionId::new(id).is_err(), "{id}");
        }
    }
}
