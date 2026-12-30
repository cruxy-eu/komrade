//! What review remembers about me and one change: how far I read it, what of it I have seen, and which files I viewed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use komrade_review_diff::{NewSince, PatchHash};

use crate::change::ChangeId;
use crate::commits::CommitRange;
use crate::review_log::ReviewId;
use crate::vocabulary::{CommitId, Timestamp};

/// The marks of one change: the commit I read it up to, the state of it that I have seen, the files of it that I viewed,
/// and since when the change is gone, while it is.
///
/// It is an aggregate root, named by the change it is about, and [`ChangeMarksStore`](crate::ChangeMarksStore)
/// keeps it whole from one run to the next. It holds no head and no unread: both are worked out from the mark and
/// the heads that the sources and the forges state. It holds no diff either: a seen mark names commits.
#[ddd::aggregate]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeMarks {
    change: ChangeId,
    read: Option<CommitId>,
    seen: Option<CommitRange>,
    reviewed: Option<ReviewId>,
    viewed: BTreeMap<String, PatchHash>,
    gone_since: Option<Timestamp>,
}

impl ChangeMarks {
    /// The marks of `change` as they were kept: the commit I read it up to, and since when it is gone, while it is.
    pub fn new(change: ChangeId, read: Option<CommitId>, gone_since: Option<Timestamp>) -> Self {
        Self {
            change,
            read,
            seen: None,
            reviewed: None,
            viewed: BTreeMap::new(),
            gone_since,
        }
    }

    /// The same, with the seen mark that was kept.
    #[must_use]
    pub fn with_seen(mut self, seen: Option<CommitRange>) -> Self {
        self.seen = seen;
        self
    }

    /// The same, with the last review that was kept with them.
    #[must_use]
    pub fn with_reviewed(mut self, reviewed: Option<ReviewId>) -> Self {
        self.reviewed = reviewed;
        self
    }

    /// The same, with the viewed marks that were kept: the path of each file, and the hash of the patch that it had.
    #[must_use]
    pub fn with_viewed(mut self, viewed: BTreeMap<String, PatchHash>) -> Self {
        self.viewed = viewed;
        self
    }

    /// The change they are about: what names the root.
    pub fn change(&self) -> &ChangeId {
        &self.change
    }

    /// The read mark: the commit I read the change up to, the head I had on the screen.
    pub fn read(&self) -> Option<&CommitId> {
        self.read.as_ref()
    }

    /// The seen mark: the head that I looked through, and the commit it was compared with then.
    pub fn seen(&self) -> Option<&CommitRange> {
        self.seen.as_ref()
    }

    /// The last finished review that set the seen mark. A later one in the review log still has to. It stays when I take the
    /// mark back, so that no start sets it again.
    pub fn reviewed(&self) -> Option<ReviewId> {
        self.reviewed
    }

    /// The viewed marks: the path of each file that I viewed, and the hash of the patch that it had then. A file whose
    /// patch has another one now is not viewed any more.
    pub fn viewed(&self) -> &BTreeMap<String, PatchHash> {
        &self.viewed
    }

    /// The moment since which review knows that no checkout has the branch of the change and no forge an open pull request
    /// of it. `None` while the change is there, or nobody can tell.
    pub fn gone_since(&self) -> Option<Timestamp> {
        self.gone_since
    }

    /// Whether there is nothing to keep.
    pub(crate) fn is_empty(&self) -> bool {
        self.read.is_none()
            && self.seen.is_none()
            && self.reviewed.is_none()
            && self.viewed.is_empty()
    }

    /// Sets the read mark, and returns the one it replaced.
    pub(crate) fn mark_read(&mut self, head: CommitId) -> Option<CommitId> {
        self.read.replace(head)
    }

    /// Removes the read mark, and returns it.
    pub(crate) fn mark_unread(&mut self) -> Option<CommitId> {
        self.read.take()
    }

    /// Sets the seen mark, and returns the one it replaced.
    pub(crate) fn mark_seen(&mut self, seen: CommitRange) -> Option<CommitRange> {
        self.seen.replace(seen)
    }

    /// The seen mark is as `review` left it, or as a later one did: the number never goes down.
    pub(crate) fn note_reviewed(&mut self, review: ReviewId) {
        self.reviewed = self.reviewed.max(Some(review));
    }

    /// Removes the seen mark, and returns it.
    pub(crate) fn unmark_seen(&mut self) -> Option<CommitRange> {
        self.seen.take()
    }

    /// Marks the file at `path` as viewed while it has `patch`.
    pub(crate) fn mark_viewed(&mut self, path: String, patch: PatchHash) {
        self.viewed.insert(path, patch);
    }

    /// Removes the viewed mark of the file at `path`, and returns the hash of the patch that it had then.
    pub(crate) fn unmark_viewed(&mut self, path: &str) -> Option<PatchHash> {
        self.viewed.remove(path)
    }

    /// The change is gone since then, or is there.
    pub(crate) fn note_gone(&mut self, gone_since: Option<Timestamp>) {
        self.gone_since = gone_since;
    }
}

/// Whether I viewed a file of a change as it is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewState {
    Viewed,
    /// I never marked it as viewed, or its patch changed since.
    NotViewed,
}

impl ViewState {
    /// How I stand with a file that has `patch`, given the hash that its viewed mark keeps, when it has one.
    pub(crate) fn of(mark: Option<&PatchHash>, patch: &PatchHash) -> Self {
        if mark == Some(patch) {
            Self::Viewed
        } else {
            Self::NotViewed
        }
    }
}

/// How I stand with the files of a change at the head that review holds: what is new in them, and which I viewed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileMarks {
    pub since: SinceSeen,
    /// The paths of the files that I viewed as they are now.
    pub viewed: BTreeSet<String>,
}

/// What of the files of a change is new since my last look.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SinceSeen {
    /// Everything: the change has no seen mark.
    #[default]
    NeverSeen,
    /// Everything too: it has a seen mark, and review's clone lost what that names.
    Lost,
    /// It is being worked out.
    Comparing,
    /// How each file stands, in the order of the diff, and which files left the change.
    Compared(Arc<NewSince>),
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

/// What came after my last verdict, for one of the heads of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinceVerdict {
    Nothing,
    /// So many commits when the clone could count them. It cannot when the branch was pushed again.
    Commits {
        new: Option<u32>,
    },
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

/// What review's clone counted to the head it fetched, from my read mark or the commit of my last verdict.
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
