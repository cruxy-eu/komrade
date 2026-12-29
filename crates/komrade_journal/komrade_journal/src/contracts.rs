//! Where a journal is kept.
//!
//! The core calls none of it: the edge does.

use std::num::NonZeroU32;

use chrono::TimeDelta;
use komrade_kernel::JournalId;

use crate::{Entry, EntryNumber, Timestamp};

/// The numbers of the oldest and the newest entry that are kept. Some between them may be missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub oldest: EntryNumber,
    pub newest: EntryNumber,
}

/// One entry as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptEntry {
    Entry(Box<Entry>),
    /// It is there, and is nothing that this build reads.
    Unreadable {
        number: EntryNumber,
        /// When it was, when that can be read.
        at: Option<Timestamp>,
        reason: String,
    },
}

impl KeptEntry {
    pub fn number(&self) -> EntryNumber {
        match self {
            Self::Entry(entry) => entry.number,
            Self::Unreadable { number, .. } => *number,
        }
    }

    /// When it was, when that can be read.
    pub fn at(&self) -> Option<Timestamp> {
        match self {
            Self::Entry(entry) => Some(entry.at),
            Self::Unreadable { at, .. } => *at,
        }
    }
}

/// What was kept of a journal, for the next run to go on from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptJournal {
    pub id: JournalId,
    pub span: Span,
    /// The last entries, the oldest first.
    pub tail: Vec<KeptEntry>,
}

/// Entries that follow one another as they are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// The oldest first.
    pub entries: Vec<KeptEntry>,
    pub span: Span,
}

/// How long entries are kept: whichever of the two is over first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keep {
    /// `journal.keep_days`. Default: 90 days.
    pub days: NonZeroU32,
    /// `journal.keep_entries`. Default: 100,000 entries. A number that was not kept counts too.
    pub entries: NonZeroU32,
}

impl Default for Keep {
    fn default() -> Self {
        const DAYS: NonZeroU32 = NonZeroU32::new(90).unwrap();
        const ENTRIES: NonZeroU32 = NonZeroU32::new(100_000).unwrap();
        Self {
            days: DAYS,
            entries: ENTRIES,
        }
    }
}

/// Whether an entry has to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goes {
    Yes,
    /// Nothing says when it was, so it goes with the next one that has to.
    WithTheNext,
    No,
}

impl Keep {
    /// The last entry that has to go at `now`, with all before it, when `newest` is the newest. `oldest_first` is the
    /// number and the moment of each entry from the oldest on, without a moment that cannot be read.
    ///
    /// An entry goes only when every one before it does, so the clock that is set back leaves no hole. The newest one
    /// stays always: the next number follows from it.
    pub fn cut_through(
        self,
        oldest_first: impl IntoIterator<Item = (EntryNumber, Option<Timestamp>)>,
        newest: EntryNumber,
        now: Timestamp,
    ) -> Option<EntryNumber> {
        let since = now.checked_sub_signed(TimeDelta::days(self.days.get().into()));
        let goes = |number: EntryNumber, at: Option<Timestamp>| {
            if number >= newest {
                return Goes::No;
            }
            let is_one_too_many =
                newest.get().get() - number.get().get() >= self.entries.get().into();
            match at {
                _ if is_one_too_many => Goes::Yes,
                None => Goes::WithTheNext,
                Some(at) if since.is_some_and(|since| at < since) => Goes::Yes,
                Some(_) => Goes::No,
            }
        };
        let mut last = None;
        for (number, at) in oldest_first {
            match goes(number, at) {
                Goes::Yes => last = Some(number),
                Goes::WithTheNext => {}
                Goes::No => break,
            }
        }
        last
    }
}

/// What a [cut](JournalStore::cut) left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    /// Nothing that has to go.
    Done,
    /// It took as much as it takes at once, and there may be more.
    MoreMayGo,
}

/// Where a daemon keeps its journal.
pub trait JournalStore: Send + Sync {
    /// What was kept, with the last `tail` entries. `None` before the first one.
    ///
    /// # Errors
    ///
    /// [`JournalStoreError::Unreadable`] when the ID or the last number cannot be read. It is never taken for a journal
    /// that is not there, whose numbers would be given again.
    fn load(
        &self,
        tail: usize,
    ) -> impl Future<Output = Result<Option<KeptJournal>, JournalStoreError>> + Send;

    /// Keeps all of `entries`, each with a later number than the one before it, or none. The first ones make the journal,
    /// as `journal`.
    ///
    /// Whoever does not know whether a call went through makes it again: an entry that is kept already is no error.
    ///
    /// # Errors
    ///
    /// [`JournalStoreError::AnotherJournal`] when `journal` is not the one that is kept, and
    /// [`JournalStoreError::NumberGiven`] when a number is not after that of the newest entry and is not that of the same
    /// entry either. [`JournalStoreError::NotWritable`] names the one of `entries` that can never be kept.
    fn append(
        &self,
        journal: &JournalId,
        entries: &[Entry],
    ) -> impl Future<Output = Result<(), JournalStoreError>> + Send;

    /// The `most` oldest entries of `journal` after `after`, or from the oldest on. `None` when nothing was ever kept.
    ///
    /// # Errors
    ///
    /// [`JournalStoreError::AnotherJournal`] when `journal` is not the one that is kept.
    fn page(
        &self,
        journal: &JournalId,
        after: Option<EntryNumber>,
        most: usize,
    ) -> impl Future<Output = Result<Option<Page>, JournalStoreError>> + Send;

    /// Lets the oldest entries of `journal` go that `keep` does not keep at `now`, a piece at a time, so that whoever
    /// writes next does not wait for long.
    ///
    /// # Errors
    ///
    /// As for [`page`](Self::page).
    fn cut(
        &self,
        journal: &JournalId,
        keep: Keep,
        now: Timestamp,
    ) -> impl Future<Output = Result<Cut, JournalStoreError>> + Send;
}

/// How many entries a [cut](JournalStore::cut) lets go at once.
pub const CUT_AT_ONCE: usize = 500;

/// Why the journal was not read or kept.
///
/// Only [`Unavailable`](Self::Unavailable) is worth trying again: with any other one the store says the same the next time.
/// After [`NotWritable`](Self::NotWritable) the other entries can be kept without the one that it names.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JournalStoreError {
    #[error("the journal could not be read or written where it is kept: {reason}")]
    Unavailable { reason: String },
    #[error("what is kept of the journal cannot be read: {reason}")]
    Unreadable { reason: String },
    #[error("the journal `{kept}` is kept there, and not `{journal}`")]
    AnotherJournal { kept: JournalId, journal: JournalId },
    #[error("the entry {number} is not kept, because its number was given before")]
    NumberGiven { number: EntryNumber },
    #[error("the entry {number} can never be kept: {reason}")]
    NotWritable { number: EntryNumber, reason: String },
}

/// Every store of the journal, as one trait: what it keeps in a daemon's archive.
pub trait JournalStores: Send + Sync {
    type JournalStore: JournalStore;

    fn journal(&self) -> &Self::JournalStore;
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    fn number(number: u64) -> EntryNumber {
        EntryNumber::new(number.try_into().unwrap())
    }

    fn keeping(days: u32, entries: u32) -> Keep {
        Keep {
            days: days.try_into().unwrap(),
            entries: entries.try_into().unwrap(),
        }
    }

    /// Through which number a cut goes, of the entries 1 to the last one of `ages`, each so many days old. There is one.
    fn cut_through(keep: Keep, ages: &[Option<i64>]) -> Option<u64> {
        let entries = (1..).zip(ages).map(|(of, age)| {
            let at = age.map(|days| NOW.with_timezone(&Utc) - TimeDelta::days(days));
            (number(of), at)
        });
        let newest = number(ages.len().try_into().unwrap());
        let last = keep.cut_through(entries, newest, NOW)?;
        Some(last.get().get())
    }

    #[test]
    fn what_is_too_old_or_one_too_many_goes_and_never_the_newest() {
        let [old, new] = [Some(91), Some(1)];
        let by_age = keeping(90, 100);
        assert_eq!(cut_through(by_age, &[old, old, new, new]), Some(2));
        assert_eq!(cut_through(by_age, &[Some(90), new]), None);
        assert_eq!(cut_through(by_age, &[old, old, old]), Some(2));

        let by_number = keeping(90, 2);
        assert_eq!(cut_through(by_number, &[new, new]), None);
        assert_eq!(cut_through(by_number, &[new, new, new, new]), Some(2));
        assert_eq!(cut_through(by_number, &[old, old, old, new]), Some(3));
    }

    #[test]
    fn of_no_entries_none_goes() {
        assert_eq!(keeping(1, 1).cut_through([], number(7), NOW), None);
    }

    #[test]
    fn an_entry_goes_only_when_every_one_before_it_does() {
        let [old, new, damaged] = [Some(91), Some(1), None];
        let by_age = keeping(90, 100);
        // The clock was set back between the first and the second.
        assert_eq!(cut_through(by_age, &[new, old, old, new]), None);
        assert_eq!(cut_through(by_age, &[old, damaged, old, new]), Some(3));
        assert_eq!(cut_through(by_age, &[old, damaged, new, new]), Some(1));
        assert_eq!(cut_through(keeping(90, 1), &[damaged, damaged]), Some(1));
        assert_eq!(cut_through(keeping(u32::MAX, 100), &[old, new]), None);
    }
}
