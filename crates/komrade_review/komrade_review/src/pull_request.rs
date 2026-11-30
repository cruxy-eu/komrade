//! What a forge says about pull requests, in review's words.

use komrade_kernel::Repository;

use crate::vocabulary::{BranchName, CommitId, PullRequestNumber, Timestamp};

/// What a forge knows of one open pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestSummary {
    pub number: PullRequestNumber,
    pub title: String,
    /// The login that opened it.
    pub author: String,
    pub draft: bool,
    /// The branch it comes from.
    pub head: BranchName,
    /// The commit the forge has for its head.
    pub head_commit: CommitId,
    /// The branch it merges into.
    pub base: BranchName,
    /// Whether its head branch is in another repository.
    pub from_fork: bool,
    pub checks: Checks,
    /// When it last changed on its forge.
    pub updated_at: Timestamp,
    /// Its page on its forge.
    pub url: String,
}

/// How the checks of a pull request stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Checks {
    pub passed: u32,
    pub failed: u32,
    pub running: u32,
}

/// One delivery of a feed: every open pull request of one repository, as its forge has them now.
///
/// It replaces whatever review held of that repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    pub repository: Repository,
    pub pull_requests: Vec<PullRequestSummary>,
}
