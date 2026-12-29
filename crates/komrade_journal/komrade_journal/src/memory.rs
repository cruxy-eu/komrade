//! The journal of a daemon in memory, for tests and for `komrade-dev`.

use std::collections::BTreeMap;
use std::ops::Bound;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use komrade_kernel::JournalId;

use crate::contracts::{
    CUT_AT_ONCE, Cut, JournalStore, JournalStoreError, Keep, KeptEntry, KeptJournal, Page, Span,
};
use crate::{Entry, EntryNumber, Timestamp};

/// A [`JournalStore`] that forgets everything when its last clone is dropped. A clone is the same store.
#[derive(Debug, Clone, Default)]
pub struct MemoryJournalStore {
    kept: Arc<Mutex<Option<Kept>>>,
}

#[derive(Debug, Clone)]
struct Kept {
    id: JournalId,
    entries: BTreeMap<EntryNumber, KeptEntry>,
}

impl MemoryJournalStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Has the entry `number` be nothing that this build reads from now on.
    pub fn make_unreadable(&self, number: EntryNumber) {
        if let Some(kept) = self.kept().as_mut() {
            let reason = "a test made it so".to_owned();
            let unreadable = KeptEntry::Unreadable { number, reason };
            kept.entries.insert(number, unreadable);
        }
    }

    fn kept(&self) -> MutexGuard<'_, Option<Kept>> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Kept {
    fn span(&self) -> Option<Span> {
        let (oldest, _) = self.entries.first_key_value()?;
        let (newest, _) = self.entries.last_key_value()?;
        Some(Span {
            oldest: *oldest,
            newest: *newest,
        })
    }

    fn append(&mut self, entry: &Entry) -> Result<(), JournalStoreError> {
        let number = entry.number;
        let kept = KeptEntry::Entry(Box::new(entry.clone()));
        let is_next = self.span().is_none_or(|span| number > span.newest);
        if is_next {
            self.entries.insert(number, kept);
        } else if self.entries.get(&number) != Some(&kept) {
            return Err(JournalStoreError::NumberGiven { number });
        }
        Ok(())
    }
}

impl JournalStore for MemoryJournalStore {
    async fn load(&self, tail: usize) -> Result<Option<KeptJournal>, JournalStoreError> {
        Ok(self.kept().as_ref().and_then(|kept| {
            let before = kept.entries.len().saturating_sub(tail);
            Some(KeptJournal {
                id: kept.id.clone(),
                span: kept.span()?,
                tail: kept.entries.values().skip(before).cloned().collect(),
            })
        }))
    }

    async fn append(
        &self,
        journal: &JournalId,
        entries: &[Entry],
    ) -> Result<(), JournalStoreError> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut kept = self.kept();
        let mut next = kept.clone().unwrap_or_else(|| Kept {
            id: journal.clone(),
            entries: BTreeMap::new(),
        });
        if next.id != *journal {
            return Err(JournalStoreError::AnotherJournal {
                kept: next.id,
                journal: journal.clone(),
            });
        }
        for entry in entries {
            next.append(entry)?;
        }
        *kept = Some(next);
        Ok(())
    }

    async fn page(
        &self,
        after: Option<EntryNumber>,
        most: usize,
    ) -> Result<Option<Page>, JournalStoreError> {
        Ok(self.kept().as_ref().and_then(|kept| {
            let from = after.map_or(Bound::Unbounded, Bound::Excluded);
            let entries = kept.entries.range((from, Bound::Unbounded));
            Some(Page {
                entries: entries.take(most).map(|(_, it)| it.clone()).collect(),
                span: kept.span()?,
            })
        }))
    }

    async fn cut(&self, keep: Keep, now: Timestamp) -> Result<Cut, JournalStoreError> {
        let mut kept = self.kept();
        let Some(kept) = kept.as_mut() else {
            return Ok(Cut::Done);
        };
        let Some(span) = kept.span() else {
            return Ok(Cut::Done);
        };
        let piece = kept.entries.iter().take(CUT_AT_ONCE);
        let piece = piece.map(|(number, entry)| match entry {
            KeptEntry::Entry(entry) => (*number, Some(entry.at)),
            KeptEntry::Unreadable { .. } => (*number, None),
        });
        let Some(last) = keep.cut_through(piece, span.newest, now) else {
            return Ok(Cut::Done);
        };
        let before = kept.entries.len();
        kept.entries.retain(|number, _| *number > last);
        Ok(if before - kept.entries.len() == CUT_AT_ONCE {
            Cut::MoreMayGo
        } else {
            Cut::Done
        })
    }
}
