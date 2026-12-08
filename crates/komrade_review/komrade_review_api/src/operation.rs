//! Review as a feature of the control plane, and its operations.

use komrade_control_api::{AnyOperation, Feature, Operation};
use komrade_kernel::Repository;
use serde::{Deserialize, Serialize};

use crate::{Inbox, InboxChange};

/// Review, as a feature of the control plane: `/api/review/operations` and `/api/review/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Review;

impl Feature for Review {
    const NAME: &'static str = "review";
    type Operation = ReviewOperation;
    type State = Inbox;
    type Change = InboxChange;
}

/// Every operation of review, as the server reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum ReviewOperation {
    Refresh(Refresh),
    MarkRead(MarkRead),
    MarkUnread(MarkUnread),
}

impl AnyOperation for ReviewOperation {
    const NAMES: &'static [&'static str] = &[Refresh::NAME, MarkRead::NAME, MarkUnread::NAME];
}

/// `refresh`: ask the forge of `repository` now.
///
/// A `repository` of `None` asks every forge: `{ "operation": "refresh" }`.
///
/// It answers once review has asked, and not once the forges answered: what they say comes on the live stream.
/// A forge that has to be asked is asked then, and when someone starts to follow review, and at no other moment.
/// It asks no source of rows: each states its rows itself, when they change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refresh {
    /// The repository whose forge is asked, or every forge when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<Repository>,
}

impl Operation for Refresh {
    type Feature = Review;
    const NAME: &'static str = "refresh";
    type Answer = ();
    type Error = RefreshError;
}

/// Why review did not refresh.
///
/// With `serde`: `{ "error": "unknown-repository", "repository": "github.com/acme/widgets" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum RefreshError {
    /// Review holds no change of the repository, so it knows no forge to ask for it.
    #[error("review knows no repository `{repository}`")]
    UnknownRepository { repository: Repository },
}

/// `mark-read`: set the read mark of a change to `head`, the head commit that was on the screen.
///
/// `{ "operation": "mark-read", "repository": "github.com/acme/widgets", "branch": "feature/one", "head": "9f86d081…" }`
///
/// It answers with the read mark it replaced, or `null`. The read state of the change on the inbox and on the stream
/// of the change follows from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkRead {
    pub repository: Repository,
    pub branch: String,
    pub head: String,
}

impl Operation for MarkRead {
    type Feature = Review;
    const NAME: &'static str = "mark-read";
    type Answer = Option<String>;
    type Error = MarkError;
}

/// `mark-unread`: remove the read mark of a change, so every head of it is unread again.
///
/// It answers with the read mark it removed, or `null`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkUnread {
    pub repository: Repository,
    pub branch: String,
}

impl Operation for MarkUnread {
    type Feature = Review;
    const NAME: &'static str = "mark-unread";
    type Answer = Option<String>;
    type Error = MarkError;
}

/// Why review set no mark.
///
/// With `serde`: `{ "error": "unknown-change", "repository": "github.com/acme/widgets", "branch": "feature/one" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum MarkError {
    /// Review holds no such change: no checkout has its branch, and no forge an open pull request of it.
    /// Or what names it is no branch or no commit.
    #[error("review knows no change `{branch}` of `{repository}`")]
    UnknownChange {
        repository: Repository,
        branch: String,
    },
}
