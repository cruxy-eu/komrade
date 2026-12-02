//! What review holds of each forge: the pull requests it last delivered, and how current that is.

use std::collections::BTreeMap;

use komrade_kernel::Repository;

use crate::contracts::FeedError;
use crate::pull_request::PullRequestSummary;
use crate::vocabulary::{ForgeHost, PullRequestNumber, Timestamp};

/// How current what a forge said is. The inbox shows it on the groups of the forge's repositories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgeStatus {
    /// The forge has not answered in this run.
    Asking,
    /// The last delivery arrived at this moment.
    Current { at: Timestamp },
    /// The forge cannot be asked, since this moment, for this reason. What it said last stays.
    Old { since: Timestamp, error: FeedError },
}

/// What one forge last said of the pull requests that concern me, and how the last question ended.
#[derive(Debug, Clone)]
pub(crate) struct KnownPullRequests {
    pull_requests: BTreeMap<(Repository, PullRequestNumber), PullRequestSummary>,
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
    /// A summary of a repository on another host is not this forge's, and is left out.
    pub(crate) fn delivered(
        &mut self,
        host: &ForgeHost,
        pull_requests: Vec<PullRequestSummary>,
        now: Timestamp,
    ) {
        self.pull_requests = pull_requests
            .into_iter()
            .filter(|pr| ForgeHost::of(&pr.repository) == *host)
            .map(|pr| ((pr.repository.clone(), pr.number), pr))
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

    /// Every pull request that is held, by repository and then by number.
    pub(crate) fn pull_requests(&self) -> impl Iterator<Item = &PullRequestSummary> {
        self.pull_requests.values()
    }
}
