//! What Forgejo says, in the words of review.

use std::collections::BTreeSet;

use komrade_kernel::{ItemNumber, Repository};
use komrade_review::{
    BranchName, ChangeId, CheckCounts, Checks, CommitId, Concern, FetchSource, ForgeHost,
    ForgeItem, IssueState, ItemKind, MergedBranch, MergedDetails, MergedPullRequest,
    PullRequestNumber, PullRequestState, PullRequestSummary, Unmerged, UnmergedState,
};

use crate::answer::{Entries, Issue, Listed, Pull, Review, Status, User};

const OPEN: &str = "open";

/// The `flow` of a pull request that has a branch.
const FROM_A_BRANCH: i64 = 0;

/// The `state` of a review that was asked for and is not given yet.
const ASKED_FOR: &str = "REQUEST_REVIEW";

/// Whom a pull request asks for a review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asks {
    ByName,
    /// It names them and asks a team. Who gave a review stays named, so it may be the team alone: its reviews say it.
    ByNameOrATeam,
    NotByName,
}

/// `entries`, each once: a list that changes while it is read has the same one on two pages.
pub(crate) fn once_each<T, K: Ord>(
    entries: impl IntoIterator<Item = T>,
    key: impl Fn(&T) -> K,
) -> Vec<T> {
    let mut seen = BTreeSet::new();
    let entries = entries.into_iter();
    entries.filter(|entry| seen.insert(key(entry))).collect()
}

/// The ref that a Forgejo keeps the head of a pull request under, in the repository it merges into. It stays where it is
/// once the pull request is merged.
pub(crate) fn head_ref(number: u64) -> String {
    format!("refs/pull/{number}/head")
}

/// The repository that the Forgejo of `host` calls `full_name`.
pub(crate) fn repository(host: &ForgeHost, full_name: &str) -> Option<Repository> {
    format!("{host}/{full_name}").parse().ok()
}

/// Whether two logins are the same one. A Forgejo tells none apart by their case.
fn is_login(login: &str, other: &str) -> bool {
    login.eq_ignore_ascii_case(other)
}

impl Review {
    /// Whether it is one that `login` is asked for by name.
    pub(crate) fn is_asked_of(&self, login: &str) -> bool {
        let user = self.user.as_ref();
        self.state == ASKED_FOR && user.is_some_and(|user| is_login(&user.login, login))
    }
}

impl Issue {
    pub(crate) fn is_open(&self) -> bool {
        self.state == OPEN
    }

    pub(crate) fn was_opened_by(&self, login: &str) -> bool {
        let user = self.user.as_ref();
        user.is_some_and(|user| is_login(&user.login, login))
    }

    /// It as an issue, in `repository`.
    pub(crate) fn into_issue(self, repository: Repository) -> Option<ForgeItem> {
        let state = if self.is_open() {
            IssueState::Open
        } else {
            IssueState::Closed
        };
        Some(ForgeItem {
            repository,
            number: ItemNumber::new(self.number).ok()?,
            title: self.title,
            author: User::login_of(self.user),
            kind: ItemKind::Issue { state },
        })
    }
}

impl Pull {
    pub(crate) fn is_open(&self) -> bool {
        self.state == OPEN
    }

    /// Whom it asks for a review, when it is on the list of those that ask `login` or a team that they are in.
    pub(crate) fn asks(&self, login: &str) -> Asks {
        let mut named = self.requested_reviewers.iter().flatten().flatten();
        let mut teams = self.requested_reviewers_teams.iter().flatten().flatten();
        if !named.any(|user| is_login(&user.login, login)) {
            Asks::NotByName
        } else if teams.next().is_some() {
            Asks::ByNameOrATeam
        } else {
            Asks::ByName
        }
    }

    /// Whether its branch is in no repository but another one than it merges into: a fork, also one that is deleted, or
    /// nowhere, when it was pushed to `refs/for`.
    fn is_from_elsewhere(&self) -> bool {
        self.flow != FROM_A_BRANCH || self.head.repo_id != self.base.repo_id
    }

    /// The name of its branch. `ref` is another one once the branch is deleted.
    fn head_branch(&self) -> Option<BranchName> {
        let name = if self.head.label.is_empty() {
            &self.head.git_ref
        } else {
            &self.head.label
        };
        BranchName::new(name).ok()
    }

    fn base_branch(&self) -> Option<BranchName> {
        BranchName::new(&self.base.git_ref).ok()
    }

    /// It without its checks. `None` when it says something that review has no word for, such as a branch with a
    /// space.
    pub(crate) fn summary(self, host: &ForgeHost, concern: Concern) -> Option<PullRequestSummary> {
        let (head, base) = (self.head_branch()?, self.base_branch()?);
        let from_fork = self.is_from_elsewhere();
        let into = self.base.repo?;
        Some(PullRequestSummary {
            repository: repository(host, &into.full_name)?,
            number: PullRequestNumber::new(self.number).ok()?,
            title: self.title,
            author: User::login_of(self.user),
            draft: self.draft,
            head,
            head_commit: CommitId::new(&self.head.sha).ok()?,
            base,
            from_fork,
            checks: Checks::default(),
            updated_at: self.updated_at,
            url: self.html_url,
            concern: Some(concern),
            fetch: FetchSource {
                address: into.clone_url,
                head_ref: head_ref(self.number),
            },
            stack: None,
        })
    }

    /// It as what has its number in `repository`.
    pub(crate) fn into_item(self, repository: Repository) -> Option<ForgeItem> {
        let state = if self.merged {
            PullRequestState::Merged
        } else if !self.is_open() {
            PullRequestState::Closed
        } else if self.draft {
            PullRequestState::Draft
        } else {
            PullRequestState::Open
        };
        Some(ForgeItem {
            kind: ItemKind::PullRequest {
                state,
                head: self.head_branch()?,
                base: self.base_branch()?,
                from_fork: self.is_from_elsewhere(),
            },
            repository,
            number: ItemNumber::new(self.number).ok()?,
            title: self.title,
            author: User::login_of(self.user),
        })
    }

    /// It as one that was merged, with the commit that its ref is `at`. What it says itself is no use: that is the tip of
    /// its branch, which goes on when somebody pushes to it after the merge.
    pub(crate) fn merged(&self, at: &str) -> Option<MergedPullRequest> {
        Some(MergedPullRequest {
            number: PullRequestNumber::new(self.number).ok()?,
            head: CommitId::new(at).ok()?,
            at: self.merged_at?,
            details: Some(MergedDetails {
                title: self.title.clone(),
                base: self.base_branch()?,
                url: self.html_url.clone(),
            }),
        })
    }

    fn unmerged(&self) -> Option<Unmerged> {
        Some(Unmerged {
            number: PullRequestNumber::new(self.number).ok()?,
            state: if !self.is_open() {
                UnmergedState::Closed
            } else if self.draft {
                UnmergedState::Draft
            } else {
                UnmergedState::Open
            },
            title: self.title.clone(),
            base: self.base_branch()?,
            url: self.html_url.clone(),
        })
    }
}

/// How the checks of a commit stand, by its `statuses`. One that ended in a way that is not known did not end well. A part
/// of them is no count.
pub(crate) fn checks(statuses: &Listed<Status>) -> Checks {
    if statuses.are != Entries::All {
        return Checks::NotSaid;
    }
    let mut counts = CheckCounts::default();
    for status in &statuses.entries {
        match status.status.as_str() {
            "success" | "skipped" => counts.passed += 1,
            "pending" => counts.running += 1,
            _ => counts.failed += 1,
        }
    }
    Checks::Counted(counts)
}

/// The pull requests of one branch, of the ones that its repository has.
pub(crate) struct OfBranch<'a> {
    change: &'a ChangeId,
    of_its_own: Vec<&'a Pull>,
    from_elsewhere: Vec<&'a Pull>,
}

impl<'a> OfBranch<'a> {
    pub(crate) fn of(change: &'a ChangeId, pulls: &'a [Pull]) -> Self {
        let called_so = |pull: &&Pull| pull.head.label == change.branch.as_str();
        let (from_elsewhere, of_its_own) = pulls
            .iter()
            .filter(called_so)
            .partition(|pull| pull.is_from_elsewhere());
        Self {
            change,
            of_its_own,
            from_elsewhere,
        }
    }

    /// Those that were merged. One of a fork is not among them: its branch is only called the same.
    pub(crate) fn merged(&self) -> impl Iterator<Item = &'a Pull> {
        self.of_its_own.iter().copied().filter(|pull| pull.merged)
    }

    /// The branch, with those of its merged ones whose head is known. Of the others, one of a fork counts when the branch
    /// has none of its own: that is how a pull request of a fork shows that I checked out.
    pub(crate) fn with(self, pull_requests: Vec<MergedPullRequest>) -> MergedBranch {
        let counted = if self.of_its_own.is_empty() {
            self.from_elsewhere
        } else {
            self.of_its_own
        };
        let unmerged = counted.into_iter().filter(|pull| !pull.merged);
        let newest = unmerged.max_by_key(|pull| (pull.is_open(), pull.number));
        MergedBranch {
            change: self.change.clone(),
            pull_requests,
            unmerged: newest.and_then(Pull::unmerged),
        }
    }
}
