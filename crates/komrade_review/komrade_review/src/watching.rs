//! Watching: what review holds of the forge of each repository, and how current that is.

use std::collections::BTreeMap;

use crate::contracts::FeedError;
use crate::pull_request::{Delivery, PullRequestSummary};
use crate::vocabulary::{BranchName, PullRequestNumber, Timestamp};

/// How current the forge's side of a repository is. It says nothing of git's side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgeStatus {
    /// No forge is set up for the host of the repository: git's side is all there is.
    NoForge,
    /// The repository is watched, and no delivery has arrived yet.
    Asking,
    /// The last delivery arrived at this moment.
    Current { at: Timestamp },
    /// The forge cannot be asked, since this moment, for this reason. What it said last stays.
    Old { since: Timestamp, error: FeedError },
}

/// What the forge of one watched repository last said, and how the last question ended.
#[derive(Debug, Clone)]
pub(crate) struct KnownPullRequests {
    pull_requests: BTreeMap<PullRequestNumber, PullRequestSummary>,
    status: ForgeStatus,
}

impl KnownPullRequests {
    pub(crate) fn asking() -> Self {
        Self {
            pull_requests: BTreeMap::new(),
            status: ForgeStatus::Asking,
        }
    }

    pub(crate) fn status(&self) -> &ForgeStatus {
        &self.status
    }

    /// A delivery replaces everything that was held.
    pub(crate) fn delivered(&mut self, delivery: Delivery, now: Timestamp) {
        self.pull_requests = delivery
            .pull_requests
            .into_iter()
            .map(|pr| (pr.number, pr))
            .collect();
        self.status = ForgeStatus::Current { at: now };
    }

    /// A failure keeps what was held, and the moment the forge stopped answering.
    pub(crate) fn failed(&mut self, error: FeedError, now: Timestamp) {
        let since = match &self.status {
            ForgeStatus::Old { since, .. } => *since,
            _ => now,
        };
        self.status = ForgeStatus::Old { since, error };
    }

    /// The pull request of a branch of this repository, when there is one.
    ///
    /// Two open pull requests can come from one branch, into two bases; the one with the lowest number is the change's.
    pub(crate) fn of_branch(&self, branch: &BranchName) -> Option<&PullRequestSummary> {
        self.of_own_branches().find(|pr| pr.head == *branch)
    }

    /// The pull requests whose head branch is in this repository, by number.
    pub(crate) fn of_own_branches(&self) -> impl Iterator<Item = &PullRequestSummary> {
        self.pull_requests.values().filter(|pr| !pr.from_fork)
    }
}
