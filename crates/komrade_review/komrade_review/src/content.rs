//! What one change is now, for whoever has it open: the live state of a change.

use crate::changes::StackPlace;
use crate::files::ChangeFiles;
use crate::pull_request::PullRequestSummary;
use crate::source::Source;
use crate::vocabulary::BranchName;

/// Everything review holds of one change that it knows: its live state.
///
/// It is worked out from what review holds, so it is the same whoever asks and whenever.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangeContent {
    pub summary: ChangeSummary,
    /// Its commits and its files, or why they are not there.
    pub files: ChangeFiles,
}

/// What review knows of a change beside its commits and its files: its base, the pull request of its branch,
/// its place in its stack, and how current the forge of its repository is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangeSummary {
    /// The branch it is compared with: the base of its pull request, and what a checkout says of it otherwise.
    pub base: Option<BranchName>,
    /// What its forge last delivered of its pull request. `None` when no forge delivered one for its branch.
    pub pull_request: Option<PullRequestSummary>,
    /// The place of its branch in its stack. A branch that is in no stack has none.
    pub stack: Option<StackPlace>,
    /// The forge of its repository, with how current what it said is. `None` when its host has no forge.
    pub forge: Option<Source>,
}

/// What became of a change that someone follows: one part of its live state, whole, or that it left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeUpdate {
    /// What review knows of it now. It is by far the largest of them, so it is kept apart.
    Summary(Box<ChangeSummary>),
    /// How its commits and its files stand now.
    Files(ChangeFiles),
    /// The change is no longer known: no checkout has its branch, and no forge an open pull request of it.
    Left,
}
