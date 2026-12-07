//! What review holds of each forge: the pull requests it last delivered, and how current that is.

use std::collections::BTreeMap;

use komrade_kernel::Repository;

use crate::contracts::FeedError;
use crate::pull_request::PullRequestSummary;
use crate::source::SourceStatus;
use crate::vocabulary::{ForgeHost, PullRequestNumber, Timestamp};

/// What one forge last said of the pull requests that concern me, and how the last question to it ended.
///
/// It is an aggregate root, named by the host of its forge, and [`KnownPullRequestsStore`](crate::KnownPullRequestsStore) keeps it whole
/// from one run to the next: review starts from the root that was kept, so a forge that cannot be asked
/// still shows what it last said, as of the moment it said it.
///
/// It holds one delivery, whole, each pull request once, and none of a repository on another host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownPullRequests {
    host: ForgeHost,
    pull_requests: BTreeMap<(Repository, PullRequestNumber), PullRequestSummary>,
    status: SourceStatus,
}

impl KnownPullRequests {
    /// What the forge of `host` last delivered, and how the last question to it ended: a root as it was kept.
    ///
    /// A summary of a repository on another host is not this forge's, and is left out,
    /// and of two summaries of one pull request the later one stays.
    pub fn new(
        host: ForgeHost,
        pull_requests: impl IntoIterator<Item = PullRequestSummary>,
        status: SourceStatus,
    ) -> Self {
        let mut known = Self {
            host,
            pull_requests: BTreeMap::new(),
            status,
        };
        known.hold(pull_requests);
        known
    }

    /// A forge that has said nothing, in this run or in one before it.
    pub(crate) fn waiting(host: ForgeHost) -> Self {
        Self::new(host, [], SourceStatus::Waiting)
    }

    /// The host of the forge: what names the root.
    pub fn host(&self) -> &ForgeHost {
        &self.host
    }

    /// How the last question to the forge ended, and the moment that what is held is as of.
    pub fn status(&self) -> &SourceStatus {
        &self.status
    }

    /// Every pull request that is held, by repository and then by number.
    pub fn pull_requests(&self) -> impl Iterator<Item = &PullRequestSummary> {
        self.pull_requests.values()
    }

    /// A delivery replaces everything that was held.
    pub(crate) fn delivered(&mut self, pull_requests: Vec<PullRequestSummary>, now: Timestamp) {
        self.hold(pull_requests);
        self.status = SourceStatus::Current { at: now };
    }

    /// A failure keeps what was held, and the moment the forge stopped answering.
    pub(crate) fn failed(&mut self, error: FeedError, now: Timestamp) {
        let since = match &self.status {
            SourceStatus::Old { since, .. } => *since,
            _ => now,
        };
        self.status = SourceStatus::Old { since, error };
    }

    fn hold(&mut self, pull_requests: impl IntoIterator<Item = PullRequestSummary>) {
        self.pull_requests = pull_requests
            .into_iter()
            .filter(|pr| ForgeHost::of(&pr.repository) == self.host)
            .map(|pr| ((pr.repository.clone(), pr.number), pr))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::pull_request::{Checks, FetchSource};
    use crate::vocabulary::{BranchName, CommitId};

    const FORGE: &str = "example.com";
    const ON_THE_FORGE: &str = "example.com/acme/widgets";
    const ON_ANOTHER_FORGE: &str = "elsewhere.example/acme/widgets";

    fn pull_request(repository: &str, number: u64, title: &str) -> PullRequestSummary {
        PullRequestSummary {
            repository: repository.parse().unwrap(),
            number: PullRequestNumber::new(number).unwrap(),
            title: title.to_owned(),
            author: "someone".to_owned(),
            draft: false,
            head: BranchName::new("feature/one").unwrap(),
            head_commit: CommitId::new(&"1".repeat(40)).unwrap(),
            base: BranchName::new("main").unwrap(),
            from_fork: false,
            checks: Checks::default(),
            updated_at: chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap(),
            url: format!("https://{repository}/pull/{number}"),
            concern: None,
            fetch: FetchSource {
                address: format!("https://{repository}.git"),
                head_ref: format!("refs/pull/{number}/head"),
            },
            stack: None,
        }
    }

    #[test]
    fn a_root_holds_each_pull_request_of_its_forge_once_and_none_of_another() {
        let first = pull_request(ON_THE_FORGE, 1, "as it was");
        let again = pull_request(ON_THE_FORGE, 1, "as it is");
        let elsewhere = pull_request(ON_ANOTHER_FORGE, 2, "of another forge");

        let known = KnownPullRequests::new(
            ForgeHost::new(FORGE).unwrap(),
            [first, again.clone(), elsewhere],
            SourceStatus::Waiting,
        );

        assert_eq!(known.pull_requests().collect::<Vec<_>>(), [&again]);
    }
}
