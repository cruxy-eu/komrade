//! The live state of the journal: its last entries.

use std::collections::VecDeque;

use komrade_control_api::AnyOperation;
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
/// `{ "most": 2000, "entries": [ … ] }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tail {
    /// How many entries the daemon holds at most, so that a client lets go of the oldest as the daemon does.
    pub most: usize,
    pub entries: VecDeque<Entry>,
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
            JournalChange::Unknown => {}
        }
    }
}
