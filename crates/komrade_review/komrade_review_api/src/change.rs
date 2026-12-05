//! A change as a subject of review: what names one, and its content as live state.
//!
//! A client that looks at one change follows its stream, and that is how review learns which change someone
//! looks at. What the change is arrives on that stream: a snapshot, and then each part of it that changed, whole.

use komrade_control_api::Subject;
use komrade_kernel::Repository;
use serde::{Deserialize, Serialize};

use crate::{PullRequest, Review, Source};

/// A change of review, as a subject of the control plane: `/api/review/subjects/change/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change;

impl Subject for Change {
    type Feature = Review;
    const KIND: &'static str = "change";
    type Name = ChangeName;
    type State = ChangeContent;
    type Change = ContentChange;
}

/// What names a change: its repository and its branch, as the `branch` attachment of a row says them.
///
/// A change is known while a row of the inbox names its branch.
/// As the query of its stream: `?repository=github.com%2Facme%2Fwidgets&branch=feature%2Fone`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ChangeName {
    pub repository: Repository,
    pub branch: String,
}

/// The live state of a change: everything review holds of it, for the one who has it open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeContent {
    /// What the inbox says of it. Its keys are keys of the content itself.
    #[serde(flatten)]
    pub summary: ChangeSummary,
}

/// What the inbox says of a change: the pull request of its branch, the branch it is compared with, its place in
/// its stack, and how current the forge of its repository is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSummary {
    /// The branch it is compared with: the base of its pull request when it has one,
    /// and what the source of its row knows otherwise. `null` when nobody knows one.
    pub base: Option<String>,
    /// What its forge last said of its pull request. `null` when no forge delivered one for its branch.
    pub pull_request: Option<PullRequest>,
    /// The place of its branch in its stack. `null` for a branch that is in no stack.
    pub stack: Option<StackPlace>,
    /// The forge of its repository, as the source of the inbox it is, with how current what it said is.
    /// `null` when the host of the repository has no forge.
    pub forge: Option<Source>,
}

/// The place of a branch in its stack: `1` of `4` is the branch nearest to the trunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackPlace {
    pub position: u32,
    /// How many branches the stack has.
    pub size: u32,
    /// What names the stack on its forge, when the forge keeps it as one.
    pub id: Option<String>,
}

/// What one part of a change is now: a message of the stream of a change.
///
/// With `serde`, its `change` key names it: `{ "change": "left" }`.
/// A change says the whole of its part, so one that repeats what a client holds changes nothing when it is applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum ContentChange {
    /// What the inbox says of the change now: its pull request, or that it has none, and how old that is.
    /// It is by far the larger of the two, so it is kept apart.
    PullRequestChanged(Box<ChangeSummary>),
    /// No row of the inbox names its branch any more.
    /// Nothing comes after it until a row names the branch again, and then each part comes whole.
    Left,
}

impl ChangeContent {
    /// Takes in what one part is now. A change that left holds nothing any more.
    pub fn apply(&mut self, change: ContentChange) {
        match change {
            ContentChange::PullRequestChanged(summary) => self.summary = *summary,
            ContentChange::Left => *self = Self::default(),
        }
    }
}
