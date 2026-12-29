//! What a reader is given of the entries after one of them.
//!
//! What is shown and not kept waits in the [`Journal`](crate::Journal), and most of what is kept is in the store alone.
//! So an answer is made of both, and never disagrees with what a follower is shown.

use std::collections::BTreeMap;

use komrade_kernel::JournalId;

use crate::{Entry, EntryNumber, Keeping, KeptEntry, Page};

/// How many entries one answer has at most.
pub const READ_AT_ONCE: usize = 500;

/// Why nothing is read after an entry.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadAfterError {
    #[error("this is the journal `{journal}`, and the entry is one of `{of}`")]
    AnotherJournal { journal: JournalId, of: JournalId },
    /// `newest` is the last one that is shown, if any is.
    #[error("no entry has that number yet")]
    LaterThanNewest { newest: Option<EntryNumber> },
}

/// What the journal gives of the entries after one of them, and what the store has to add.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    /// The last entry to take from the store, whose [`page`](crate::JournalStore::page) after the entry that was asked
    /// for has what is not in `held`. `None` when `held` has all of them.
    pub(crate) from_store_through: Option<EntryNumber>,
    /// The oldest first. The store may have let go of some of them already.
    pub(crate) held: Vec<Entry>,
    pub(crate) keeping: Keeping,
    pub(crate) newest: EntryNumber,
}

/// The entries after one of them, the oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntriesAfter {
    pub entries: Vec<KeptEntry>,
    /// The entries go up to this number: one before it that is not among them is not there. The next question is for what
    /// comes after it.
    pub through: EntryNumber,
    /// The last one that is shown.
    pub newest: EntryNumber,
    /// Whether everything up to `newest` is kept.
    pub keeping: Keeping,
}

impl Reading {
    /// Whether [`answer`](Self::answer) needs a page of the store.
    pub fn needs_store(&self) -> bool {
        self.from_store_through.is_some()
    }

    /// The answer, with the first [`READ_AT_ONCE`] entries that the store has after the one that was asked for, when it
    /// [needs](Self::needs_store) them.
    pub fn answer(self, page: Option<Page>) -> EntriesAfter {
        let Self {
            from_store_through,
            held,
            keeping,
            newest,
        } = self;
        let kept = page.map(|page| page.entries).unwrap_or_default();
        // The store may have more by now than was shown when this was asked.
        let of_the_store = |entry: &KeptEntry| Some(entry.number()) <= from_store_through;
        let kept = kept.into_iter().filter(of_the_store);
        let held = held.into_iter().map(|it| KeptEntry::Entry(Box::new(it)));
        let entries = kept.chain(held).map(|it| (it.number(), it));
        let entries: BTreeMap<_, _> = entries.collect();
        let entries: Vec<_> = entries.into_values().take(READ_AT_ONCE).collect();
        let last = entries.last().map(KeptEntry::number);
        let is_full = entries.len() == READ_AT_ONCE;
        EntriesAfter {
            through: last.filter(|_| is_full).unwrap_or(newest),
            entries,
            newest,
            keeping,
        }
    }
}
