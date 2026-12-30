//! A finished review, and my last verdict on a change.

use komrade_control_api::Operation;
use komrade_kernel::Repository;
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize};

use crate::{DraftError, Review, Timestamp, Words, WrittenText};

/// What I decide about a change with a review. With `serde`: `"approve"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// I say something, and decide nothing.
    Comment,
    /// The change may merge.
    Approve,
    /// It may not, until its author answers.
    RequestChanges,
}

/// `finish-review`: finish my draft with a verdict, on the commits that I had on the screen, which the change may have
/// left since. An approval needs no word and no comment, and the others need one of the two.
///
/// It answers once the review is kept. What was not sent stays so until `take-comments-to-send`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishReview {
    pub repository: Repository,
    pub branch: String,
    /// An ID that the client makes up. The same one again finishes nothing, and is answered with the review that it made.
    pub request: String,
    pub verdict: Verdict,
    /// What I say about the change as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Words>,
    pub head: String,
    /// The commit that `head` is compared with.
    pub base: String,
}

impl Operation for FinishReview {
    type Feature = Review;
    const NAME: &'static str = "finish-review";
    type Answer = FinishedReview;
    type Error = DraftError;
}

/// A review that is finished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishedReview {
    /// Its number among those of the change, from 1, which `review-as-text` takes.
    pub review: u32,
    pub verdict: Verdict,
    pub head: String,
    pub at: Timestamp,
    pub diff: ReviewedDiff,
}

/// Whether the diff that a review was made on is kept.
/// With `serde`, its `state` key names it: `{ "state": "too-large", "most_bytes": 16777216 }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum ReviewedDiff {
    Kept,
    /// It has more bytes than this, the most that are kept. The review is finished all the same.
    TooLarge {
        most_bytes: u64,
    },
}

/// `review-as-text`: a finished review as text for an agent, or my draft without a number. It changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewAsText {
    pub repository: Repository,
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<u32>,
}

impl Operation for ReviewAsText {
    type Feature = Review;
    const NAME: &'static str = "review-as-text";
    type Answer = WrittenText;
    type Error = DraftError;
}

/// My last verdict on a change, with what came after it.
///
/// With `serde`: `{ "verdict": "approve", "head": "9f86d081…", "at": "…", "since": "commits", "new": 2 }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastVerdict {
    pub verdict: Verdict,
    /// The commit that I decided on.
    pub head: String,
    pub at: Timestamp,
    #[serde(flatten)]
    pub since: SinceVerdict,
}

/// The last verdict that a later daemon may say in words of its own, which reads as none: the row or the change stays.
pub(crate) fn known_verdict<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<LastVerdict>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Said {
        Known(LastVerdict),
        NotKnown(IgnoredAny),
    }
    Ok(match Said::deserialize(deserializer)? {
        Said::Known(last) => Some(last),
        Said::NotKnown(IgnoredAny) => None,
    })
}

/// What came after my last verdict, for the head that the stream was followed with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "since", rename_all = "kebab-case")]
pub enum SinceVerdict {
    Nothing,
    Commits {
        /// How many, when that is known. It is not when the branch was pushed again.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new: Option<u32>,
    },
}
