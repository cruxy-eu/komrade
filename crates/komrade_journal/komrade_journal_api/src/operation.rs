use std::num::NonZeroU64;

use komrade_control_api::{AnyOperation, Operation};
use komrade_kernel::{EntryId, JournalId};
use serde::{Deserialize, Serialize};

use crate::{Entry, Journal, Keeping};

/// Any operation of the journal, as one value: what a server reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum JournalOperation {
    Read(ReadAfter),
}

impl AnyOperation for JournalOperation {
    const NAMES: &'static [&'static str] = &[ReadAfter::NAME];
}

/// `read`: the entries after one of them, the oldest first, 500 at most. It is refused to a session.
///
/// `{ "operation": "read", "after": "entry-7f3a9c-816" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadAfter {
    pub after: EntryId,
}

impl Operation for ReadAfter {
    type Feature = Journal;
    const NAME: &'static str = "read";
    type Answer = EntriesAfter;
    type Error = ReadAfterError;
}

/// Entries that follow one another. They are those that a follower is shown, whether they are kept or not.
///
/// `{ "entries": [ … ], "unreadable": [], "through": "entry-7f3a9c-1316", "newest": "entry-7f3a9c-4813",
/// "keeping": { "is": "kept" } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntriesAfter {
    pub entries: Vec<Entry>,
    /// Those between them that the daemon keeps and cannot read.
    pub unreadable: Vec<UnreadableEntry>,
    /// Every entry up to this one is in this answer, or is not there. What comes after it is the next question.
    pub through: EntryId,
    /// The newest entry. There is no next question once `through` is this one.
    pub newest: EntryId,
    /// Whether all of them are kept. The number of one that is not may be given again, so it is none to go on from.
    pub keeping: Keeping,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadableEntry {
    pub number: NonZeroU64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ReadAfterError {
    #[error("the journal is for the user alone")]
    NotYours,
    #[error("that entry is of the journal `{of}`, and this one is `{journal}`")]
    AnotherJournal { journal: JournalId, of: JournalId },
    /// `newest` is missing before the first entry.
    #[error("the journal has not come that far{}", newest_is(newest.as_ref()))]
    LaterThanNewest {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        newest: Option<EntryId>,
    },
    #[error("the entries could not be read: {reason}")]
    NotRead { reason: String },
}

fn newest_is(newest: Option<&EntryId>) -> String {
    newest.map_or_else(String::new, |it| format!(": its newest entry is `{it}`"))
}
