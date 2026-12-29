use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::message::plain_number;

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

/// What names an entry of a journal in the fleet: `entry-7f3a9c-816`, with the ID of its journal and its number there.
///
/// Its text is also its serde form.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct EntryId {
    journal: JournalId,
    number: NonZeroU64,
}

/// Why a text is no [`EntryId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("an entry is named with its journal, as `entry-7f3a9c-816`: `{text}`")]
pub struct EntryIdError {
    pub text: String,
}

impl EntryId {
    pub fn new(journal: JournalId, number: NonZeroU64) -> Self {
        Self { journal, number }
    }

    pub fn journal(&self) -> &JournalId {
        &self.journal
    }

    pub fn number(&self) -> NonZeroU64 {
        self.number
    }
}

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "entry-{}-{}", self.journal, self.number)
    }
}

impl FromStr for EntryId {
    type Err = EntryIdError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let read = || {
            let (journal, number) = text.strip_prefix("entry-")?.split_once('-')?;
            let journal = JournalId::new(journal).ok()?;
            Some(Self::new(journal, plain_number(number)?))
        };
        read().ok_or_else(|| EntryIdError { text: text.into() })
    }
}

impl TryFrom<String> for EntryId {
    type Error = EntryIdError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<EntryId> for String {
    fn from(id: EntryId) -> Self {
        id.to_string()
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

    #[test]
    fn an_entry_is_named_with_its_journal_and_a_number_alone_is_none() {
        let id: EntryId = "entry-7f3a9c-816".parse().unwrap();
        assert_eq!((id.journal().as_str(), id.number().get()), ("7f3a9c", 816));

        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, r#""entry-7f3a9c-816""#);
        assert_eq!(serde_json::from_str::<EntryId>(&json).unwrap(), id);

        for text in [
            "",
            "816",
            "7f3a9c-816",
            "entry-816",
            "entry-7f3a9c-",
            "entry-7f3a9c-0",
            "entry-7f3a9c-0816",
            "entry-7f3a9c-+816",
            "entry-7F3A9C-816",
            "msg-7f3a9c-816",
        ] {
            let refused = text.parse::<EntryId>().unwrap_err();
            assert!(refused.to_string().contains("entry-7f3a9c-816"), "{text}");
        }
    }
}
