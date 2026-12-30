//! What review holds of each forge: the pull requests it last delivered, and how current that is.

use std::collections::{BTreeMap, BTreeSet};

use komrade_kernel::Repository;

use crate::change::ChangeId;
use crate::contracts::FeedError;
use crate::pull_request::{MergedBranch, MergedPullRequest, PullRequestSummary};
use crate::source::SourceStatus;
use crate::vocabulary::{CommitId, ForgeHost, PullRequestNumber, Timestamp};

/// What one forge last said of the pull requests that concern me, and how the last question to it ended.
///
/// It is an aggregate root, named by the host of its forge, and [`KnownPullRequestsStore`](crate::KnownPullRequestsStore) keeps it whole
/// from one run to the next: review starts from the root that was kept, so a forge that cannot be asked
/// still shows what it last said, as of the moment it said it.
///
/// It holds one delivery, whole, each pull request once, and none of a repository on another host.
/// Next to it, it holds what was merged from the branches that checkouts have or that someone asked
/// about, which no delivery names any more.
#[ddd::aggregate]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownPullRequests {
    host: ForgeHost,
    pull_requests: BTreeMap<(Repository, PullRequestNumber), PullRequestSummary>,
    status: SourceStatus,
    merges: BTreeMap<ChangeId, KnownMerges>,
}

/// What a forge said of the pull requests of one branch, and since when no checkout has the branch, while none does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownMerges {
    pub branch: MergedBranch,
    pub gone_since: Option<Timestamp>,
}

/// What was not known of the merges of a branch, among those that are kept.
#[derive(Debug, Default)]
pub(crate) struct Learned {
    pub(crate) merged: Vec<MergedPullRequest>,
    /// The ones that were held, and have their details now.
    pub(crate) described: Vec<PullRequestNumber>,
    /// The one that was not merged is another one than was held, or stands otherwise.
    pub(crate) unmerged_changed: bool,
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
            merges: BTreeMap::new(),
        };
        known.hold(pull_requests);
        known
    }

    /// The same root, with what was merged from these branches, as it was kept.
    #[must_use]
    pub fn with_merges(mut self, merges: impl IntoIterator<Item = KnownMerges>) -> Self {
        self.merges = merges
            .into_iter()
            .filter(|known| ForgeHost::of(&known.branch.change.repository) == self.host)
            .map(|known| (known.branch.change.clone(), known))
            .collect();
        self
    }

    /// What the forge said of each branch that it named a pull request of, by repository and then by branch.
    pub fn merges(&self) -> impl Iterator<Item = &KnownMerges> {
        self.merges.values()
    }

    /// What the forge said of the branch of `change`, when it named a pull request of it.
    pub(crate) fn merged_from(&self, change: &ChangeId) -> Option<&MergedBranch> {
        self.merges.get(change).map(|known| &known.branch)
    }

    /// The most merged pull requests kept of one branch, next to those that a checkout is at or that someone
    /// waits to hear of.
    pub const KEPT_MERGES: usize = 20;

    /// The forge named pull requests of `branch`. The merges that were held of it stay: a forge names the newest ones
    /// alone, and a merge is never taken back. The one that was not merged is what the forge says it is now.
    ///
    /// The last [`KEPT_MERGES`](Self::KEPT_MERGES) to merge are kept, and every one that was merged at one of
    /// `checked_out`, the commits that checkouts of the branch are at and the ones that someone asks about now.
    ///
    /// One that was held without its [details](MergedPullRequest::details) gets them.
    pub(crate) fn found(
        &mut self,
        branch: MergedBranch,
        checked_out: &BTreeSet<CommitId>,
    ) -> Learned {
        if ForgeHost::of(&branch.change.repository) != self.host {
            return Learned::default();
        }
        let before = self.merges.remove(&branch.change).map(|it| it.branch);
        let unmerged_before = before.as_ref().and_then(|it| it.unmerged.as_ref());
        let unmerged_changed = unmerged_before != branch.unmerged.as_ref();
        let mut held = before.map(|it| it.pull_requests).unwrap_or_default();
        let mut described = Vec::new();
        for merged in held.iter_mut().filter(|it| it.details.is_none()) {
            let same = branch
                .pull_requests
                .iter()
                .find(|it| it.number == merged.number);
            merged.details = same.and_then(|it| it.details.clone());
            described.extend(merged.details.is_some().then_some(merged.number));
        }
        let is_held = |found: &MergedPullRequest| held.iter().any(|it| it.number == found.number);
        let mut kept = held.clone();
        kept.extend(
            branch
                .pull_requests
                .into_iter()
                .filter(|found| !is_held(found)),
        );
        kept.sort_by_key(|merged| std::cmp::Reverse((merged.at, merged.number)));
        let mut newer = 0;
        kept.retain(|merged| {
            newer += 1;
            newer <= Self::KEPT_MERGES || checked_out.contains(&merged.head)
        });
        described.retain(|number| kept.iter().any(|it| it.number == *number));
        let merged = kept.iter().filter(|it| !is_held(it)).cloned().collect();
        if !kept.is_empty() || branch.unmerged.is_some() {
            self.merges.insert(
                branch.change.clone(),
                KnownMerges {
                    branch: MergedBranch {
                        change: branch.change,
                        pull_requests: kept,
                        unmerged: branch.unmerged,
                    },
                    gone_since: None,
                },
            );
        }
        Learned {
            merged,
            described,
            unmerged_changed,
        }
    }

    /// Checkouts have `branches`, and no other: notes since when each other one is gone, and lets go of what was
    /// merged from one that has been gone for `keep`.
    pub(crate) fn follow_checkouts(
        &mut self,
        branches: &BTreeSet<ChangeId>,
        keep: chrono::TimeDelta,
        now: Timestamp,
    ) {
        self.merges.retain(|change, known| {
            if branches.contains(change) {
                known.gone_since = None;
                return true;
            }
            *known.gone_since.get_or_insert(now) + keep > now
        });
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

    /// Whether what was kept is something that the forge delivered. A root is also kept of a forge that failed before it
    /// ever delivered, and that one is not told from one that had nothing to deliver and failed since.
    pub(crate) fn was_delivered(&self) -> bool {
        match self.status {
            SourceStatus::Waiting => false,
            SourceStatus::Current { .. } => true,
            SourceStatus::Old { .. } => !self.pull_requests.is_empty(),
        }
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
