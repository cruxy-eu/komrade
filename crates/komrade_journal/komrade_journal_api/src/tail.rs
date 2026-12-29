//! The live state of the journal: its last entries.

use std::collections::VecDeque;
use std::num::NonZeroU64;

use komrade_control_api::AnyOperation;
use komrade_kernel::JournalId;
use serde::{Deserialize, Serialize};

use crate::Entry;

/// Any operation of the journal. There is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum JournalOperation {}

impl AnyOperation for JournalOperation {
    const NAMES: &'static [&'static str] = &[];
}

/// The live state: the last entries, the oldest first.
///
/// `{ "journal": "7f3a9c", "started": 814, "keeping": { "is": "kept" }, "most": 2000, "entries": [ … ] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tail {
    /// Which journal this is. A number means something only next to it.
    pub journal: JournalId,
    /// The number of the first entry of this run of the daemon. Somebody who followed an earlier run may have seen this
    /// number, and later ones, on other entries: those were not kept.
    pub started: NonZeroU64,
    pub keeping: Keeping,
    /// How many entries the daemon holds at most, so that a client lets go of the oldest as the daemon does.
    pub most: usize,
    pub entries: VecDeque<Entry>,
}

/// Whether what happens now is kept.
///
/// `{ "is": "not-kept", "reason": "the disk is full" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Keeping {
    Kept,
    /// It is shown all the same, and is gone when the daemon stops, unless it is kept again before that.
    NotKept {
        reason: String,
    },
    #[serde(other)]
    Unknown,
}

/// What one part of the live state is now.
///
/// `{ "change": "entry-added", "entry": { … } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum JournalChange {
    EntryAdded {
        entry: Box<Entry>,
    },
    KeepingChanged {
        keeping: Keeping,
    },
    /// The daemon had to let these go before it showed them, because its archive took too long, or could never keep them.
    /// It comes before the entry after them.
    EntriesMissing {
        from: NonZeroU64,
        through: NonZeroU64,
    },
    /// A change of a later version. What it says is not known, and the entries are current without it.
    #[serde(other)]
    Unknown,
}

impl Tail {
    /// Takes in `change`: nothing of one that is [`Unknown`](JournalChange::Unknown), and no entry a second time.
    pub fn apply(&mut self, change: JournalChange) {
        match change {
            JournalChange::EntryAdded { entry } => {
                if self
                    .entries
                    .back()
                    .is_some_and(|last| last.number >= entry.number)
                {
                    return;
                }
                self.entries.push_back(*entry);
                let too_many = self.entries.len().saturating_sub(self.most);
                self.entries.drain(..too_many);
            }
            JournalChange::KeepingChanged { keeping } => self.keeping = keeping,
            JournalChange::EntriesMissing { .. } | JournalChange::Unknown => {}
        }
    }
}
