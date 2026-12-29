//! A source of rows in memory.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use komrade_review_inbox::{RowSource, RowsStated};

use crate::queue::Queue;

/// A source of rows from what it is told: it states each set it is handed, in turn, and nothing by itself.
///
/// It is what `komrade-dev` and the tests fill the whole inbox with, with no session and no worktree behind it.
/// A clone is the same source, so a test keeps one while review uses another.
#[derive(Clone)]
pub struct MemoryRows {
    stated: Arc<Queue<RowsStated>>,
    working: Arc<AtomicBool>,
    read_again: Arc<AtomicU32>,
}

impl MemoryRows {
    /// A source that states `first` as soon as it is followed.
    pub fn new(first: RowsStated) -> Self {
        let rows = Self::silent();
        rows.state(first);
        rows
    }

    /// A source that has stated nothing yet.
    pub fn silent() -> Self {
        Self {
            stated: Arc::new(Queue::new()),
            working: Arc::default(),
            read_again: Arc::default(),
        }
    }

    /// The source states this set next.
    pub fn state(&self, rows: RowsStated) {
        self.stated.push(rows);
    }

    /// Whether it was told that someone looks, and not since that nobody does.
    pub fn is_working(&self) -> bool {
        self.working.load(Ordering::SeqCst)
    }

    /// How often it was asked to read its rows again.
    pub fn times_read_again(&self) -> u32 {
        self.read_again.load(Ordering::SeqCst)
    }
}

impl RowSource for MemoryRows {
    async fn work(&self) {
        self.working.store(true, Ordering::SeqCst);
    }

    async fn rest(&self) {
        self.working.store(false, Ordering::SeqCst);
    }

    async fn read_again(&self) {
        self.read_again.fetch_add(1, Ordering::SeqCst);
    }

    async fn next(&self) -> RowsStated {
        self.stated.next().await
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use komrade_review::Looked;
    use komrade_review_inbox::{RowId, StatedRow};

    use super::*;

    fn stated(title: &str) -> RowsStated {
        RowsStated {
            as_of: chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap(),
            looked: Looked::Everywhere,
            groups: Vec::new(),
            rows: vec![StatedRow::new(RowId::new("note:1"), title)],
        }
    }

    #[tokio::test]
    async fn a_source_states_each_set_it_is_told_in_turn() {
        let rows = MemoryRows::new(stated("the first"));
        rows.state(stated("the second"));

        assert_eq!(rows.next().await, stated("the first"));
        assert_eq!(rows.next().await, stated("the second"));
    }
}
