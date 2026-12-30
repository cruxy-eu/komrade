//! The reviews that I finished about a change: what each says for good, and which comments it is made of.

use std::collections::BTreeSet;
use std::fmt;

use komrade_kernel::RequestId;

use super::{CommentId, ReplyBy, ReviewLog, ReviewLogError, Thread, for_agent};
use crate::commits::CommitRange;
use crate::stamp::Words;
use crate::vocabulary::{CommitId, DiffState, Timestamp};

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
    /// It had more bytes than this, which were the most that were kept then. The commits of the review still name it, and
    /// review's clone keeps those.
    TooLarge { most_bytes: usize },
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
    /// What I finished it with. Asked again with the same, it is this review and no second one.
    pub request: RequestId,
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

/// What I decided about a change last, and on which commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastVerdict {
    pub verdict: Verdict,
    pub head: CommitId,
    pub at: Timestamp,
}

/// Why my draft was not finished.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FinishError {
    /// Whoever acts on it would have nothing to act on.
    #[error("only an approval says enough without a word. Write one, or put a stamp on the code")]
    SaysNothing,
    /// It finished a review that says something else, or that was made on other commits.
    #[error("the request `{request}` was used already")]
    RequestUsed { request: RequestId },
}

/// A review as text. Its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq)]
pub struct ReviewText(String);

impl ReviewText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ReviewText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ReviewText({} bytes)", self.0.len())
    }
}

impl ReviewLog {
    /// The finished reviews, the first one first.
    pub fn reviews(&self) -> impl DoubleEndedIterator<Item = &FinishedReview> {
        self.reviews.values()
    }

    pub fn last_review(&self) -> Option<&FinishedReview> {
        self.reviews.values().next_back()
    }

    /// The review that was finished with `request`, or none.
    ///
    /// # Errors
    ///
    /// [`FinishError::RequestUsed`] when that one is not what is asked for now.
    pub fn finished_with(
        &self,
        request: &RequestId,
        (verdict, words, on): (Verdict, Option<&Words>, &CommitRange),
    ) -> Result<Option<&FinishedReview>, FinishError> {
        let Some(finished) = self.reviews().find(|it| it.request == *request) else {
            return Ok(None);
        };
        let is_the_same =
            finished.verdict == verdict && finished.words.as_ref() == words && finished.on == *on;
        match is_the_same {
            true => Ok(Some(finished)),
            false => Err(FinishError::RequestUsed {
                request: request.clone(),
            }),
        }
    }

    pub fn last_verdict(&self) -> Option<LastVerdict> {
        self.last_review().map(|it| LastVerdict {
            verdict: it.verdict,
            head: it.on.head.clone(),
            at: it.finished_at,
        })
    }

    /// The review `id`, or the draft without one, as an agent reads it. None when there is no such review, or nothing in
    /// the draft. `title` is what the change is called.
    pub fn as_text(&self, id: Option<ReviewId>, title: &str) -> Option<ReviewText> {
        let review = match id {
            Some(id) => Some(self.reviews.get(&id)?),
            None => None,
        };
        let comments = review.map_or_else(|| self.drafted(), |it| it.comments.clone());
        if review.is_none() && comments.is_empty() {
            return None;
        }
        let threads: Vec<&Thread> = self.threads().collect();
        Some(ReviewText(for_agent::review_text(
            title, review, &comments, &threads,
        )))
    }

    /// The finished review that `comment` is of. One of the draft is of none.
    pub fn review_of(&self, comment: CommentId) -> Option<&FinishedReview> {
        self.reviews().find(|it| it.comments.contains(&comment))
    }

    /// The states of the diffs that have to be kept for its reviews.
    pub fn diffs(&self) -> impl Iterator<Item = &DiffState> {
        self.reviews().filter_map(|it| it.diff.state())
    }

    /// The heads of its reviews whose diff was too large to keep: it can be read in review's clone alone.
    pub fn heads_without_diff(&self) -> impl Iterator<Item = &CommitId> {
        self.reviews().filter_map(|it| match it.diff {
            ReviewedDiff::Kept(_) => None,
            ReviewedDiff::TooLarge { .. } => Some(&it.on.head),
        })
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

    /// Finishes the draft. What I write from here on is of the next one. A `request` that finished one before is answered
    /// with that one.
    pub fn finish(
        &mut self,
        request: RequestId,
        verdict: Verdict,
        words: Option<Words>,
        (on, diff): (CommitRange, ReviewedDiff),
        now: Timestamp,
    ) -> Result<FinishedReview, FinishError> {
        if let Some(finished) = self.finished_with(&request, (verdict, words.as_ref(), &on))? {
            return Ok(finished.clone());
        }
        self.may_finish(verdict, words.as_ref())?;
        self.last_review += 1;
        let review = FinishedReview {
            id: ReviewId(self.last_review),
            request,
            verdict,
            words,
            on,
            diff,
            comments: self.drafted(),
            finished_at: now,
        };
        self.reviews.insert(review.id, review.clone());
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
        let mut requests = BTreeSet::new();
        for review in self.reviews() {
            let was_handed_out = (1..=self.last_review).contains(&review.id.0);
            let has_its_own = review
                .comments
                .iter()
                .all(|it| mine.contains(it) && of_one.insert(*it));
            if !was_handed_out || !has_its_own || !requests.insert(&review.request) {
                return Err(ReviewLogError::Review { review: review.id });
            }
        }
        Ok(())
    }
}
