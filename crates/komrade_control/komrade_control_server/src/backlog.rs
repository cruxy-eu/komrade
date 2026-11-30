//! The changes that one follower has yet to get: when its backlog is full, and which revision it has.
//!
//! The module decides and never waits: whoever serves the stream hands it every change, and takes what is next.

use std::collections::VecDeque;

use komrade_control_api::Revision;

use crate::configuration::StreamBacklog;

/// The changes that one follower has yet to get, as many as its backlog holds.
///
/// A follower that falls further behind would miss changes, so the backlog drops what it held,
/// and the follower gets a resync next: the whole state again.
/// A change whose revision is not later than the one the follower has is in what it holds already, and is dropped.
#[derive(Debug)]
pub(crate) struct Backlog<T> {
    capacity: usize,
    changes: VecDeque<(Revision, T)>,
    /// Whether the backlog overflowed since the follower last took what is next.
    overflowed: bool,
    /// The revision of the last snapshot or resync that the follower got. `None` before its snapshot.
    has: Option<Revision>,
}

/// What a follower gets next.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next<T> {
    /// One change, with the revision it left.
    Change(Revision, T),
    /// The whole state again: the follower fell behind.
    Resync,
}

impl<T> Backlog<T> {
    pub(crate) fn new(backlog: StreamBacklog) -> Self {
        Self {
            capacity: backlog.changes(),
            changes: VecDeque::new(),
            overflowed: false,
            has: None,
        }
    }

    /// A change of the feature, which left `revision`.
    pub(crate) fn push(&mut self, revision: Revision, change: T) {
        if self.has.is_some_and(|has| revision <= has) {
            return;
        }
        if self.changes.len() == self.capacity {
            self.changes.clear();
            self.overflowed = true;
        }
        self.changes.push_back((revision, change));
    }

    /// What the follower gets next, or `None` when it has everything.
    pub(crate) fn next(&mut self) -> Option<Next<T>> {
        if self.overflowed {
            self.overflowed = false;
            return Some(Next::Resync);
        }
        self.changes
            .pop_front()
            .map(|(revision, change)| Next::Change(revision, change))
    }

    /// The follower got the whole state at `revision`: every change up to it is in what it holds.
    pub(crate) fn synced(&mut self, revision: Revision) {
        self.has = Some(revision);
        self.changes.retain(|(change, _)| *change > revision);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAPACITY: usize = 2;

    fn backlog() -> Backlog<&'static str> {
        Backlog::new(StreamBacklog::new(CAPACITY).expect("a backlog"))
    }

    #[test]
    fn a_follower_gets_the_changes_in_the_order_they_came() {
        let mut backlog = backlog();
        backlog.synced(Revision::new(1));
        backlog.push(Revision::new(2), "second");
        backlog.push(Revision::new(3), "third");

        assert_eq!(
            backlog.next(),
            Some(Next::Change(Revision::new(2), "second"))
        );
        assert_eq!(
            backlog.next(),
            Some(Next::Change(Revision::new(3), "third"))
        );
        assert_eq!(backlog.next(), None);
    }

    #[test]
    fn a_change_that_the_snapshot_holds_already_is_dropped() {
        let mut backlog = backlog();
        // The server follows the feature before it takes the snapshot, so the snapshot may hold these.
        backlog.push(Revision::new(2), "second");
        backlog.push(Revision::new(3), "third");

        backlog.synced(Revision::new(2));

        assert_eq!(
            backlog.next(),
            Some(Next::Change(Revision::new(3), "third"))
        );
        assert_eq!(backlog.next(), None);
    }

    #[test]
    fn a_change_that_is_not_later_than_what_the_follower_has_is_dropped() {
        let mut backlog = backlog();
        backlog.synced(Revision::new(5));

        backlog.push(Revision::new(5), "fifth");

        assert_eq!(backlog.next(), None);
    }

    #[test]
    fn a_follower_that_falls_behind_a_full_backlog_gets_a_resync() {
        let mut backlog = backlog();
        backlog.synced(Revision::new(1));
        backlog.push(Revision::new(2), "second");
        backlog.push(Revision::new(3), "third");

        backlog.push(Revision::new(4), "fourth");

        assert_eq!(backlog.next(), Some(Next::Resync));
        // The resync holds every change until it is taken, so what came in the meantime goes once it is.
        backlog.synced(Revision::new(4));
        assert_eq!(backlog.next(), None);
    }

    #[test]
    fn a_change_after_the_resync_comes_after_it() {
        let mut backlog = backlog();
        backlog.synced(Revision::new(1));
        for (revision, change) in [(2, "second"), (3, "third"), (4, "fourth")] {
            backlog.push(Revision::new(revision), change);
        }
        assert_eq!(backlog.next(), Some(Next::Resync));
        // The resync is taken at the fourth revision, and the fifth change comes after that.
        backlog.push(Revision::new(5), "fifth");

        backlog.synced(Revision::new(4));

        assert_eq!(
            backlog.next(),
            Some(Next::Change(Revision::new(5), "fifth"))
        );
        assert_eq!(backlog.next(), None);
    }
}
