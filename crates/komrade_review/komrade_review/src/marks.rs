//! What review remembers about me and one change: how far I read it.

use crate::change::ChangeId;
use crate::vocabulary::{CommitId, Timestamp};

/// The marks of one change: the commit I read it up to, and since when the change is gone, while it is.
///
/// It is an aggregate root, named by the change it is about, and [`ChangeMarksStore`](crate::ChangeMarksStore)
/// keeps it whole from one run to the next. It holds no head and no unread: both are worked out from the mark and
/// the heads that the sources and the forges state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeMarks {
    change: ChangeId,
    read: Option<CommitId>,
    gone_since: Option<Timestamp>,
}

impl ChangeMarks {
    /// The marks of `change` as they were kept: the commit I read it up to, and since when it is gone, while it is.
    pub fn new(change: ChangeId, read: Option<CommitId>, gone_since: Option<Timestamp>) -> Self {
        Self {
            change,
            read,
            gone_since,
        }
    }

    /// The change they are about: what names the root.
    pub fn change(&self) -> &ChangeId {
        &self.change
    }

    /// The read mark: the commit I read the change up to, the head I had on the screen.
    pub fn read(&self) -> Option<&CommitId> {
        self.read.as_ref()
    }

    /// The moment since which no checkout has the branch of the change and no forge an open pull request of it.
    /// `None` while the change is known.
    pub fn gone_since(&self) -> Option<Timestamp> {
        self.gone_since
    }

    /// Whether it marks nothing, so there is nothing to keep.
    pub(crate) fn is_empty(&self) -> bool {
        self.read.is_none()
    }

    /// Sets the read mark, and returns the one it replaced.
    pub(crate) fn mark_read(&mut self, head: CommitId) -> Option<CommitId> {
        self.read.replace(head)
    }

    /// Removes the read mark, and returns it.
    pub(crate) fn mark_unread(&mut self) -> Option<CommitId> {
        self.read.take()
    }

    /// The change is gone since `at`, unless it was gone before.
    pub(crate) fn gone(&mut self, at: Timestamp) {
        self.gone_since.get_or_insert(at);
    }

    /// The change is known again.
    pub(crate) fn back(&mut self) {
        self.gone_since = None;
    }
}

/// How I stand with a change, for one of its heads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadState {
    /// The head holds no commit past my read mark.
    Read,
    /// The head holds commits past my read mark, or I never read the change.
    /// `new` is how many commits, when review's clone could count them.
    Unread { new: Option<u32> },
}

/// What review's clone says of the commits from a read mark to a head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitsSince {
    /// The head has this many commits past the mark: none when it is the mark, or a commit before it.
    Counted(u32),
    /// The mark is no ancestor of the head, and the head none of the mark: the branch was pushed again, or rebased,
    /// and a count means nothing.
    NotAnAncestor,
}

/// What review's clone counted from a read mark to the head it fetched: the mark, and what it said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SinceMark {
    pub mark: CommitId,
    pub commits: CommitsSince,
}

impl ReadState {
    /// How I stand with `head`, given my read mark and what the clone counted from that mark to that head.
    pub(crate) fn of(
        head: &CommitId,
        mark: Option<&CommitId>,
        counted: Option<CommitsSince>,
    ) -> Self {
        let Some(mark) = mark else {
            return Self::Unread { new: None };
        };
        if mark == head {
            return Self::Read;
        }
        match counted {
            Some(CommitsSince::Counted(0)) => Self::Read,
            Some(CommitsSince::Counted(new)) => Self::Unread { new: Some(new) },
            Some(CommitsSince::NotAnAncestor) | None => Self::Unread { new: None },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(digit: char) -> CommitId {
        CommitId::new(&digit.to_string().repeat(40)).unwrap()
    }

    #[test]
    fn a_head_is_read_at_the_mark_or_before_it_and_unread_past_it_or_without_one() {
        let (mark, head) = (commit('1'), commit('2'));
        let counted_two = Some(CommitsSince::Counted(2));

        assert_eq!(
            ReadState::of(&head, None, counted_two),
            ReadState::Unread { new: None }
        );
        assert_eq!(ReadState::of(&mark, Some(&mark), None), ReadState::Read);
        assert_eq!(
            ReadState::of(&head, Some(&mark), Some(CommitsSince::Counted(0))),
            ReadState::Read
        );
        assert_eq!(
            ReadState::of(&head, Some(&mark), counted_two),
            ReadState::Unread { new: Some(2) }
        );
        assert_eq!(
            ReadState::of(&head, Some(&mark), Some(CommitsSince::NotAnAncestor)),
            ReadState::Unread { new: None }
        );
        assert_eq!(
            ReadState::of(&head, Some(&mark), None),
            ReadState::Unread { new: None }
        );
    }
}
