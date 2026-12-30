//! A finished review, as the document of its log keeps it.

use chrono::{DateTime, Utc};
use komrade_review::{
    CommitId, CommitRange, DiffState, FinishedReview, ReviewId, ReviewedDiff, Verdict,
};
use serde::{Deserialize, Serialize};

use super::{KeptReviewLogError, KeptWords, comments, not_a_log, numbers, request};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KeptReview {
    id: u32,
    request: String,
    verdict: KeptVerdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    words: Option<KeptWords>,
    base: String,
    head: String,
    diff: KeptReviewedDiff,
    comments: Vec<u32>,
    finished_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptVerdict {
    Comment,
    Approve,
    RequestChanges,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptReviewedDiff {
    /// The state of a diff that is kept in a row of its own.
    Kept(String),
    /// It had more bytes than this.
    TooLarge(usize),
}

impl KeptReview {
    pub(super) fn of(review: FinishedReview) -> Self {
        Self {
            id: review.id.0,
            request: review.request.as_str().to_owned(),
            verdict: match review.verdict {
                Verdict::Comment => KeptVerdict::Comment,
                Verdict::Approve => KeptVerdict::Approve,
                Verdict::RequestChanges => KeptVerdict::RequestChanges,
            },
            words: review.words.as_ref().map(KeptWords::of),
            base: review.on.base.to_string(),
            head: review.on.head.to_string(),
            diff: match review.diff {
                ReviewedDiff::Kept(state) => KeptReviewedDiff::Kept(state.as_str().to_owned()),
                ReviewedDiff::TooLarge { most_bytes } => KeptReviewedDiff::TooLarge(most_bytes),
            },
            comments: numbers(&review.comments),
            finished_at: review.finished_at,
        }
    }

    pub(super) fn into_review(self) -> Result<FinishedReview, KeptReviewLogError> {
        let commit = |id: &str| CommitId::new(id).map_err(|_| not_a_log("a commit has no ID"));
        Ok(FinishedReview {
            id: ReviewId(self.id),
            request: request(&self.request)?,
            verdict: match self.verdict {
                KeptVerdict::Comment => Verdict::Comment,
                KeptVerdict::Approve => Verdict::Approve,
                KeptVerdict::RequestChanges => Verdict::RequestChanges,
            },
            words: self.words.map(KeptWords::into_words).transpose()?,
            on: CommitRange {
                base: commit(&self.base)?,
                head: commit(&self.head)?,
            },
            diff: match self.diff {
                KeptReviewedDiff::Kept(state) => {
                    let state = DiffState::new(&state);
                    ReviewedDiff::Kept(state.map_err(|_| not_a_log("a diff has no state"))?)
                }
                KeptReviewedDiff::TooLarge(most_bytes) => ReviewedDiff::TooLarge { most_bytes },
            },
            comments: comments(&self.comments),
            finished_at: self.finished_at,
        })
    }
}
