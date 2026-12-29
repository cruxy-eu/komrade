use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// What I call a question by: `q-4k2m9x7a`, the beginning of its [`QuestionKey`], short enough to be typed. Of all that were
/// ever asked, two may have the same one.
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

/// What no other question has that was ever asked: the 32 characters of `q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8`. Whoever asks
/// makes it, so asking a second time asks nothing new, and a daemon that started again gets the same question under the same
/// key.
///
/// Its text is also its serde form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct QuestionKey(String);

/// Why a text is no [`QuestionKey`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the key of a question is `q-` and 32 characters of `a-z` and `0-9`: `{key}`")]
pub struct QuestionKeyError {
    pub key: String,
}

impl QuestionKey {
    /// How many characters come after `q-`.
    pub const LENGTH: usize = 32;

    pub fn new(key: &str) -> Result<Self, QuestionKeyError> {
        let is_known = |c| QuestionId::CHARACTERS.contains(c);
        match key.strip_prefix("q-") {
            Some(characters)
                if characters.len() == Self::LENGTH && characters.chars().all(is_known) =>
            {
                Ok(Self(key.to_owned()))
            }
            _ => Err(QuestionKeyError { key: key.into() }),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// What I call it by.
    pub fn id(&self) -> QuestionId {
        QuestionId(self.0[.."q-".len() + QuestionId::LENGTH].to_owned())
    }
}

impl fmt::Display for QuestionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for QuestionKey {
    type Err = QuestionKeyError;

    fn from_str(key: &str) -> Result<Self, Self::Err> {
        Self::new(key)
    }
}

impl TryFrom<String> for QuestionKey {
    type Error = QuestionKeyError;

    fn try_from(key: String) -> Result<Self, Self::Error> {
        Self::new(&key)
    }
}

impl From<QuestionKey> for String {
    fn from(key: QuestionKey) -> Self {
        key.0
    }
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

    #[test]
    fn a_key_begins_with_the_id_that_i_type() {
        let text = "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8";
        let key = QuestionKey::new(text).unwrap();
        assert_eq!(key.id(), QuestionId::new("q-4k2m9x7a").unwrap());
        assert_eq!(serde_json::to_string(&key).unwrap(), format!("\"{text}\""));
        for key in [
            "",
            "q-4k2m9x7a",
            &text[2..],
            &text[1..],
            &text.to_uppercase(),
        ] {
            assert!(QuestionKey::new(key).is_err(), "{key}");
        }
        assert!(QuestionKey::new(&format!("{text}9")).is_err());
    }
}
