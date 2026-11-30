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

/// `refresh`: look at the checkouts again, and ask the forge of `repository` now.
///
/// A `repository` of `None` asks the forge of every watched repository: `{ "operation": "refresh" }`.
///
/// It answers once review has asked, and not once the forges answered: what they say comes on the live stream.
/// A repository whose host has no forge is not asked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refresh {
    /// The repository whose forge is asked, or every watched repository when there is none.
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
    /// No checkout names the repository, so review holds nothing of it.
    #[error("review knows no repository `{repository}`")]
    UnknownRepository { repository: Repository },
}
