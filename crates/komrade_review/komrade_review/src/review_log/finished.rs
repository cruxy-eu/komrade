//! The reviews that I finished about a change: what each says for good, and which comments it is made of.

use std::collections::BTreeSet;

use super::{CommentId, ReplyBy, ReviewLog, ReviewLogError};
use crate::commits::CommitRange;
use crate::stamp::Words;
use crate::vocabulary::{DiffState, Timestamp};

/// The number of a finished review in the log of its change, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReviewId(pub u32);

/// What I decide about a change with a review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Verdict {
    /// I say something, and decide nothing.
    Comment,
    /// The change may merge.
    Approve,
    /// It may not, until its author answers.
    RequestChanges,
}

/// The diff that a review was made on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewedDiff {
    /// It is a [kept diff](crate::KeptDiff).
    Kept(DiffState),
    /// It had so many bytes, which is more than is kept. The commits of the review still name it.
    TooLarge { bytes: usize },
}

impl ReviewedDiff {
    /// The state of the diff that has to be kept for it.
    pub fn state(&self) -> Option<&DiffState> {
        match self {
            Self::Kept(state) => Some(state),
            Self::TooLarge { .. } => None,
        }
    }
}

/// What I say about a change at one moment. It never changes.
///
/// That a comment of it is sent, and that its thread is resolved, are no part of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedReview {
    pub id: ReviewId,
    pub verdict: Verdict,
    /// What I say about the change as a whole.
    pub words: Option<Words>,
    /// The commits whose diff I had on the screen.
    pub on: CommitRange,
    pub diff: ReviewedDiff,
    /// What I wrote since the review before: comments, and replies of mine.
    pub comments: BTreeSet<CommentId>,
    pub finished_at: Timestamp,
}

/// Whether the [seen mark](crate::ChangeMarks::seen) of the last review was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarkOfTheLast {
    #[default]
    Kept,
    /// It is not known to be, so the next start sets it.
    Owed,
}

/// Why my draft was not finished.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FinishError {
    /// Whoever acts on it would have nothing to act on.
    #[error("only an approval says enough without a word. Write one, or put a stamp on the code")]
    SaysNothing,
}

impl ReviewLog {
    /// The finished reviews, the first one first.
    pub fn reviews(&self) -> impl DoubleEndedIterator<Item = &FinishedReview> {
        self.reviews.values()
    }

    pub fn last_review(&self) -> Option<&FinishedReview> {
        self.reviews.values().next_back()
    }

    /// The finished review that `comment` is of. One of the draft is of none.
    pub fn review_of(&self, comment: CommentId) -> Option<&FinishedReview> {
        self.reviews().find(|it| it.comments.contains(&comment))
    }

    /// The states of the diffs that have to be kept for its reviews.
    pub fn diffs(&self) -> impl Iterator<Item = &DiffState> {
        self.reviews().filter_map(|it| it.diff.state())
    }

    /// Which commits I have seen by finishing, while it is not known that the seen mark was kept.
    pub fn owed_seen_mark(&self) -> Option<&CommitRange> {
        match self.mark_of_the_last {
            MarkOfTheLast::Kept => None,
            MarkOfTheLast::Owed => self.last_review().map(|it| &it.on),
        }
    }

    /// The seen mark is kept, or I set it otherwise since.
    pub(crate) fn seen_mark_is_kept(&mut self) {
        self.mark_of_the_last = MarkOfTheLast::Kept;
    }

    /// What of mine is in the draft.
    fn drafted(&self) -> BTreeSet<CommentId> {
        let mine = self.mine();
        mine.filter(|it| self.review_of(*it).is_none()).collect()
    }

    /// The number of everything that I wrote.
    fn mine(&self) -> impl Iterator<Item = CommentId> {
        self.threads().flat_map(|thread| {
            let replies = thread.replies.iter();
            let replies = replies.filter(|it| matches!(it.by, ReplyBy::Me { .. }));
            std::iter::once(thread.comment.id).chain(replies.map(|it| it.id))
        })
    }

    /// Whether the draft can be finished so.
    pub fn may_finish(&self, verdict: Verdict, words: Option<&Words>) -> Result<(), FinishError> {
        match verdict {
            Verdict::Comment | Verdict::RequestChanges
                if words.is_none() && self.drafted().is_empty() =>
            {
                Err(FinishError::SaysNothing)
            }
            Verdict::Comment | Verdict::RequestChanges | Verdict::Approve => Ok(()),
        }
    }

    /// Finishes the draft. What I write from here on is of the next one.
    pub fn finish(
        &mut self,
        verdict: Verdict,
        words: Option<Words>,
        (on, diff): (CommitRange, ReviewedDiff),
        now: Timestamp,
    ) -> Result<FinishedReview, FinishError> {
        self.may_finish(verdict, words.as_ref())?;
        self.last_review += 1;
        let review = FinishedReview {
            id: ReviewId(self.last_review),
            verdict,
            words,
            on,
            diff,
            comments: self.drafted(),
            finished_at: now,
        };
        self.reviews.insert(review.id, review.clone());
        self.mark_of_the_last = MarkOfTheLast::Owed;
        Ok(review)
    }

    /// A reply of mine that waits has the number `now` instead of `was`.
    pub(super) fn is_numbered_anew(&mut self, was: CommentId, now: CommentId) {
        for review in self.reviews.values_mut() {
            if review.comments.remove(&was) {
                review.comments.insert(now);
            }
        }
    }

    pub(super) fn check_reviews(&self) -> Result<(), ReviewLogError> {
        let mine: BTreeSet<CommentId> = self.mine().collect();
        let mut of_one = BTreeSet::new();
        for review in self.reviews() {
            let was_handed_out = (1..=self.last_review).contains(&review.id.0);
            let has_its_own = review
                .comments
                .iter()
                .all(|it| mine.contains(it) && of_one.insert(*it));
            if !was_handed_out || !has_its_own {
                return Err(ReviewLogError::Review { review: review.id });
            }
        }
        match (self.mark_of_the_last, self.last_review()) {
            (MarkOfTheLast::Owed, None) => Err(ReviewLogError::OwedByNone),
            (MarkOfTheLast::Owed | MarkOfTheLast::Kept, _) => Ok(()),
        }
    }
}
