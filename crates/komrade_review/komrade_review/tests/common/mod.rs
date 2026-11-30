//! The fleet of the tests: one machine, a forge at `example.com`, and the repository `acme/widgets` on it.

use chrono::TimeZone;
use komrade_kernel::Repository;
use komrade_review::{
    BranchName, ChangeId, Checkout, CheckoutId, CheckoutState, Checks, CommitId, DiffState, Input,
    Instant, LocalChange, MachineName, PullRequestNumber, PullRequestSummary,
};

pub const FORGE: &str = "example.com";
pub const WIDGETS: &str = "example.com/acme/widgets";
pub const GADGETS: &str = "example.com/acme/gadgets";
pub const MACHINE: &str = "laptop";
pub const DEFAULT_BRANCH: &str = "main";

/// The moment that is `minutes` after the tests' first one.
pub fn at(minutes: u32) -> Instant {
    chrono::Utc
        .with_ymd_and_hms(2026, 11, 30, 9, minutes, 0)
        .unwrap()
}

/// A worktree of [`MACHINE`] at `/work/<worktree>`, with `branch` of `repository` checked out.
pub fn checkout(repository: &str, worktree: &str, branch: &str) -> Checkout {
    Checkout {
        machine: MachineName::new(MACHINE).unwrap(),
        worktree: format!("/work/{worktree}").into(),
        repository: repository.parse::<Repository>().unwrap(),
        branch: BranchName::new(branch).unwrap(),
        project: None,
        session: None,
        started_from: None,
    }
}

pub fn widgets() -> Repository {
    WIDGETS.parse().unwrap()
}

pub fn change(repository: &str, branch: &str) -> ChangeId {
    ChangeId {
        repository: repository.parse().unwrap(),
        branch: BranchName::new(branch).unwrap(),
    }
}

/// The checkout of [`MACHINE`] at `/work/<name>`.
pub fn worktree(name: &str) -> CheckoutId {
    CheckoutId {
        machine: MachineName::new(MACHINE).unwrap(),
        worktree: format!("/work/{name}").into(),
    }
}

/// Git's side read the checkout at `/work/<worktree_name>`.
pub fn read(worktree_name: &str, state: CheckoutState) -> Input {
    Input::LocalChangesChanged(LocalChange {
        checkout: worktree(worktree_name),
        state,
    })
}

/// What git says of a branch that is one pushed commit ahead of `base`, at the commit numbered `commit`.
pub fn state(base: &str, commit: u64) -> CheckoutState {
    CheckoutState {
        base: BranchName::new(base).unwrap(),
        head_commit: commit_id(commit),
        ahead: 1,
        unpushed: 0,
        uncommitted: false,
        diff: DiffState::new(&format!("{commit:x}")).unwrap(),
    }
}

/// The commit numbered `commit`, written as a whole hash.
pub fn commit_id(commit: u64) -> CommitId {
    CommitId::new(&format!("{commit:040x}")).unwrap()
}

/// An open pull request of a branch of the repository itself, from `head` into `base`.
pub fn pull_request(number: u64, head: &str, base: &str) -> PullRequestSummary {
    PullRequestSummary {
        number: PullRequestNumber::new(number).unwrap(),
        title: format!("change {number}"),
        author: "someone".into(),
        draft: false,
        head: BranchName::new(head).unwrap(),
        head_commit: commit_id(number),
        base: BranchName::new(base).unwrap(),
        from_fork: false,
        checks: Checks::default(),
        updated_at: at(0),
        url: format!("https://{FORGE}/pull/{number}"),
    }
}
