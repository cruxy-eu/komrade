//! The scene the scenarios run on.

use chrono::{TimeDelta, TimeZone};
use komrade_kernel::Repository;
use komrade_review::{
    BranchName, BranchesStated, ChangeId, Checks, CommitId, Concern, Delivery, FetchSource,
    ForgeHost, Input, LocalHead, Looked, PullRequestNumber, PullRequestSummary, ReviewConfig,
    SourceId, StatedBranch, Timestamp,
};

pub const DEFAULT_BRANCH: &str = "main";

/// The commit every pull request is at, until a scenario moves one.
pub const HEAD: &str = "1111111111111111111111111111111111111111";

/// The commit a pull request moves to.
pub const NEXT_HEAD: &str = "2222222222222222222222222222222222222222";

/// One source of checkouts, `sessions`, and one forge, `example.com`, with two repositories on it.
pub struct Scene {
    start: Timestamp,
}

impl Scene {
    /// The source of checkouts.
    pub fn sessions() -> SourceId {
        SourceId::new("sessions")
    }

    /// The host of the forge.
    pub fn host() -> ForgeHost {
        ForgeHost::new("example.com").unwrap()
    }

    /// Review with the forge, called `Example`.
    pub fn config() -> ReviewConfig {
        ReviewConfig::new([(Self::host(), "Example".to_owned())])
    }

    pub fn new() -> Self {
        Self {
            start: chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap(),
        }
    }

    pub fn widgets(&self) -> Repository {
        "example.com/acme/widgets".parse().unwrap()
    }

    pub fn gadgets(&self) -> Repository {
        "example.com/acme/gadgets".parse().unwrap()
    }

    /// The moment `minutes` after the scenario started, at 09:00 UTC.
    pub fn at(&self, minutes: i64) -> Timestamp {
        self.start + TimeDelta::minutes(minutes)
    }

    /// A checkout that has `branch` of `repository`, with no base and no head that its source knows.
    pub fn checkout(&self, repository: &Repository, branch: &str) -> StatedBranch {
        StatedBranch {
            change: self.change(repository, branch),
            base: None,
            head: None,
        }
    }

    /// A checkout that has `branch` of `repository` at `commit`, committed at `minutes`, compared with `base`,
    /// in the clone at `/work/<name>/.git`.
    pub fn checkout_at(
        &self,
        repository: &Repository,
        branch: &str,
        base: &str,
        commit: &str,
        minutes: i64,
    ) -> StatedBranch {
        StatedBranch {
            base: Some(BranchName::new(base).unwrap()),
            head: Some(LocalHead {
                commit: CommitId::new(commit).unwrap(),
                at: self.at(minutes),
                source: FetchSource {
                    address: format!("/work/{}/.git", repository.name()),
                    head_ref: format!("refs/heads/{branch}"),
                },
            }),
            ..self.checkout(repository, branch)
        }
    }

    /// The source `sessions` states, at `minutes`, that its checkouts have these branches.
    pub fn stated(&self, minutes: i64, branches: Vec<StatedBranch>) -> Input {
        Input::BranchesStated {
            source: Self::sessions(),
            stated: BranchesStated {
                as_of: self.at(minutes),
                looked: Looked::Everywhere,
                branches,
            },
        }
    }

    /// An open pull request that I opened, from `head` into `base`, both in `repository`, at [`HEAD`].
    pub fn pull_request(
        &self,
        repository: &Repository,
        number: u64,
        head: &str,
        base: &str,
    ) -> PullRequestSummary {
        PullRequestSummary {
            repository: repository.clone(),
            number: PullRequestNumber::new(number).unwrap(),
            title: format!("change {number}"),
            author: "me".into(),
            draft: false,
            head: BranchName::new(head).unwrap(),
            head_commit: CommitId::new(HEAD).unwrap(),
            base: BranchName::new(base).unwrap(),
            from_fork: false,
            checks: Checks::default(),
            updated_at: self.start,
            url: format!("https://{repository}/pull/{number}"),
            concern: Some(Concern::OpenedByMe),
            fetch: FetchSource {
                address: format!("https://{repository}.git"),
                head_ref: format!("refs/pull/{number}/head"),
            },
            stack: None,
        }
    }

    /// A delivery of the forge.
    pub fn delivery(&self, pull_requests: Vec<PullRequestSummary>) -> Delivery {
        Delivery {
            host: Self::host(),
            pull_requests,
        }
    }

    pub fn change(&self, repository: &Repository, branch: &str) -> ChangeId {
        ChangeId {
            repository: repository.clone(),
            branch: BranchName::new(branch).unwrap(),
        }
    }
}
