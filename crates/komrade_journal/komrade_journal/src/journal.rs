//! The journal itself: it numbers what happened, and holds the last entries.

use std::collections::VecDeque;
use std::fmt;
use std::num::NonZeroUsize;

use crate::{Entry, EntryNumber, Happened, Timestamp};

/// What a journal is configured with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JournalConfig {
    /// `journal.tail`. Default: 2,000 entries.
    pub tail: TailLimit,
}

/// How many entries a journal holds: 1 to [`MOST`](Self::MOST).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TailLimit(NonZeroUsize);

/// What can be wrong with a [`TailLimit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TailLimitError {
    #[error("a journal holds one entry at least")]
    Zero,
    #[error("a journal holds {most} entries at most, and not {entries}")]
    TooMany { entries: usize, most: usize },
}

impl TailLimit {
    /// All that are held go to a follower in one message, of which a client reads 16 MiB: at some 350 bytes for an entry
    /// these are 7 MB.
    pub const MOST: usize = 20_000;

    pub const fn new(entries: usize) -> Result<Self, TailLimitError> {
        match NonZeroUsize::new(entries) {
            None => Err(TailLimitError::Zero),
            Some(_) if entries > Self::MOST => Err(TailLimitError::TooMany {
                entries,
                most: Self::MOST,
            }),
            Some(entries) => Ok(Self(entries)),
        }
    }

    pub const fn get(self) -> usize {
        self.0.get()
    }
}

impl Default for TailLimit {
    fn default() -> Self {
        const DEFAULT: NonZeroUsize = NonZeroUsize::new(2_000).unwrap();
        Self(DEFAULT)
    }
}

impl fmt::Display for TailLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What a journal is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Happened(Happened),
}

/// What a journal wants done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// The entry is in the tail, and whoever follows hears of it.
    Publish(Entry),
}

/// What happened in this run of the daemon, of which the last entries are held.
#[derive(Debug, Clone)]
pub struct Journal {
    config: JournalConfig,
    next: EntryNumber,
    tail: VecDeque<Entry>,
}

impl Journal {
    pub fn new(config: JournalConfig) -> Self {
        Self {
            config,
            next: EntryNumber::FIRST,
            tail: VecDeque::new(),
        }
    }

    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<Output> {
        match input {
            Input::Happened(happened) => vec![Output::Publish(self.enter(happened, now))],
        }
    }

    fn enter(&mut self, happened: Happened, now: Timestamp) -> Entry {
        let entry = Entry {
            number: self.next,
            at: now,
            happened,
        };
        self.next = self.next.next();
        if self.tail.len() == self.config.tail.get() {
            self.tail.pop_front();
        }
        self.tail.push_back(entry.clone());
        entry
    }

    /// The entries that are held, the oldest first.
    pub fn tail(&self) -> impl Iterator<Item = &Entry> {
        self.tail.iter()
    }

    pub fn config(&self) -> JournalConfig {
        self.config
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeDelta, TimeZone, Utc};

    use super::*;
    use crate::{Actor, Kind};

    fn noon() -> Timestamp {
        Utc.with_ymd_and_hms(2026, 12, 28, 12, 0, 0).unwrap()
    }

    fn missed(events: u64) -> Happened {
        Happened {
            actor: Some(Actor::Daemon),
            subject: None,
            kind: Kind::EventsMissed { events },
        }
    }

    fn holding(entries: usize) -> Journal {
        Journal::new(JournalConfig {
            tail: TailLimit::new(entries).unwrap(),
        })
    }

    fn numbers(journal: &Journal) -> Vec<u64> {
        journal
            .tail()
            .map(|entry| entry.number.get().get())
            .collect()
    }

    #[test]
    fn what_happened_gets_the_next_number_and_the_moment_and_is_published() {
        let mut journal = holding(10);

        let first = journal.handle(Input::Happened(missed(1)), noon());
        let second = journal.handle(Input::Happened(missed(2)), noon());

        let entry = |number, happened| Entry {
            number,
            at: noon(),
            happened,
        };
        let entries = [
            entry(EntryNumber::FIRST, missed(1)),
            entry(EntryNumber::FIRST.next(), missed(2)),
        ];
        assert_eq!(first, [Output::Publish(entries[0].clone())]);
        assert_eq!(second, [Output::Publish(entries[1].clone())]);
        assert!(journal.tail().eq(&entries));
        assert_eq!(numbers(&journal), [1, 2]);
    }

    #[test]
    fn the_oldest_entry_goes_when_the_tail_is_full_and_its_number_is_not_given_again() {
        let mut journal = holding(2);

        for events in 1..=4 {
            journal.handle(Input::Happened(missed(events)), noon());
        }

        assert_eq!(numbers(&journal), [3, 4]);
    }

    #[test]
    fn a_clock_that_is_set_back_changes_no_order() {
        let mut journal = holding(10);
        let earlier = noon() - TimeDelta::hours(1);

        journal.handle(Input::Happened(missed(1)), noon());
        journal.handle(Input::Happened(missed(2)), earlier);

        let moments: Vec<_> = journal.tail().map(|entry| entry.at).collect();
        assert_eq!(numbers(&journal), [1, 2]);
        assert_eq!(moments, [noon(), earlier]);
    }

    #[test]
    fn a_tail_holds_one_entry_at_least_and_20_000_at_most() {
        assert_eq!(TailLimit::default().get(), 2_000);
        assert_eq!(TailLimit::new(1).map(TailLimit::get), Ok(1));
        assert_eq!(TailLimit::new(20_000).map(TailLimit::get), Ok(20_000));
        assert_eq!(TailLimit::new(0), Err(TailLimitError::Zero));
        assert_eq!(
            TailLimit::new(20_001),
            Err(TailLimitError::TooMany {
                entries: 20_001,
                most: 20_000
            })
        );
    }
}
