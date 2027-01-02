//! The live state of the journal: its last entries.

use std::collections::VecDeque;
use std::num::NonZeroU64;

use komrade_kernel::{ForgeHost, JournalId};
use serde::{Deserialize, Serialize};

use crate::{Entry, Timestamp};

/// The live state: the last entries, the oldest first, and what is left at each forge.
///
/// `{ "journal": "7f3a9c", "started": 814, "keeping": { "is": "kept" }, "most": 2000, "entries": [ … ],
/// "budgets": [ … ], "refusals": [ … ] }`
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
    /// What each forge said was left, by the name of its host. Its entry may have left the tail. A forge that never said
    /// it is missing, and so is one that said it only before the tail with which the daemon started. An older daemon has
    /// none.
    #[serde(default)]
    pub budgets: Vec<Budget>,
    /// Until when each forge said last that it refuses, by the name of its host, where it has not answered since. An older
    /// daemon has none.
    #[serde(default)]
    pub refusals: Vec<Refusal>,
}

/// A forge answers nothing until then, as it said last.
///
/// `{ "host": "github.com", "until": "2026-12-28T14:51:53Z" }`
///
/// What was left before says nothing of it. Once `until` is over the forge may answer again, and nothing tells so.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    pub host: ForgeHost,
    pub until: Timestamp,
}

/// What was left at a forge after the last question whose answer said so.
///
/// `{ "host": "github.com", "said_at": "…", "remaining": 4943, "limit": 5000, "resets_at": "2026-12-28T14:51:53Z" }`
///
/// It is what the forge said then: once `resets_at` is over the budget is full again, and nothing tells so.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    pub host: ForgeHost,
    pub said_at: Timestamp,
    pub remaining: u32,
    pub limit: u32,
    pub resets_at: Timestamp,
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
    /// It comes right after the entry that says it.
    BudgetChanged {
        budget: Budget,
    },
    /// It comes right after the entry that says it.
    ForgeRefuses {
        refusal: Refusal,
    },
    /// It answered, whether or not its refusal was over.
    ForgeAnswersAgain {
        host: ForgeHost,
    },
    KeepingChanged {
        keeping: Keeping,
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
            JournalChange::BudgetChanged { budget } => {
                let place = self
                    .budgets
                    .binary_search_by(|it| it.host.cmp(&budget.host));
                match place {
                    Ok(at) => self.budgets[at] = budget,
                    Err(at) => self.budgets.insert(at, budget),
                }
            }
            JournalChange::ForgeRefuses { refusal } => {
                let place = self
                    .refusals
                    .binary_search_by(|it| it.host.cmp(&refusal.host));
                match place {
                    Ok(at) => self.refusals[at] = refusal,
                    Err(at) => self.refusals.insert(at, refusal),
                }
            }
            JournalChange::ForgeAnswersAgain { host } => {
                self.refusals.retain(|it| it.host != host);
            }
            JournalChange::KeepingChanged { keeping } => self.keeping = keeping,
            JournalChange::Unknown => {}
        }
    }
}
