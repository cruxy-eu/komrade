use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// What no other question has that was ever asked: `q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8`. Whoever asks makes it, so asking a
/// second time asks nothing new, and a daemon that started again gets the same question under the same ID.
///
/// I am [shown](Self::short) the beginning of it, and type one, as with a commit in git.
///
/// Its text is also its serde form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct QuestionId(String);

/// Why a text is no [`QuestionId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the ID of a question is `q-` and 32 characters of `a-z` and `0-9`: `{id}`")]
pub struct QuestionIdError {
    pub id: String,
}

impl QuestionId {
    /// How many characters come after `q-`.
    pub const LENGTH: usize = 32;

    /// What these are made of.
    pub const CHARACTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789";

    /// How many of them I am shown.
    const SHOWN: usize = 8;

    pub fn new(id: &str) -> Result<Self, QuestionIdError> {
        let is_known = |c| Self::CHARACTERS.contains(c);
        match id.strip_prefix("q-") {
            Some(characters)
                if characters.len() == Self::LENGTH && characters.chars().all(is_known) =>
            {
                Ok(Self(id.to_owned()))
            }
            _ => Err(QuestionIdError { id: id.into() }),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The beginning of it, `q-4k2m9x7a`, which seldom two have that are open.
    pub fn short(&self) -> &str {
        &self.0[.."q-".len() + Self::SHOWN]
    }

    /// Whether somebody who typed this may mean it: a beginning of it, also without the `q-`.
    pub fn begins_with(&self, typed: &str) -> bool {
        let characters = typed.strip_prefix("q-").unwrap_or(typed);
        self.0["q-".len()..].starts_with(characters)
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

    const ID: &str = "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8";

    #[test]
    fn an_id_is_all_of_its_characters() {
        let id = QuestionId::new(ID).unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), format!("\"{ID}\""));
        for id in ["", "q-4k2m9x7a", &ID[2..], &ID[1..], &ID.to_uppercase()] {
            assert!(QuestionId::new(id).is_err(), "{id}");
        }
        assert!(QuestionId::new(&format!("{ID}9")).is_err());
    }

    #[test]
    fn i_am_shown_a_beginning_of_an_id_and_type_one() {
        let id = QuestionId::new(ID).unwrap();
        assert_eq!(id.short(), "q-4k2m9x7a");
        for typed in ["q-4k2m9x7a", "4k2m9x7a", "q-4k", ID] {
            assert!(id.begins_with(typed), "{typed}");
        }
        for typed in ["q-k2m9", "4k2m9x7b", "Q-4k", &format!("{ID}9")] {
            assert!(!id.begins_with(typed), "{typed}");
        }
    }
}
