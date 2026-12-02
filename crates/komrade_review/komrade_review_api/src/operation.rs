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
}

impl AnyOperation for ReviewOperation {
    const NAMES: &'static [&'static str] = &[Refresh::NAME];
}

/// `refresh`: ask the forge of `repository` now.
///
/// A `repository` of `None` asks every forge: `{ "operation": "refresh" }`.
///
/// It answers once review has asked, and not once the forges answered: what they say comes on the live stream.
/// A forge that has to be asked is asked then, and when someone starts to follow review, and at no other moment.
/// It reads no worktree and no session again: the sessions state their checkouts themselves, when they change.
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
