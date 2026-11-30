//! The fleet the scenarios run in, and the outline of an inbox they compare.

use std::fmt;

use chrono::{SecondsFormat, TimeDelta, TimeZone};
use komrade_kernel::{MachineName, Repository};
use komrade_review::{
    BranchName, ChangeId, Checkout, CheckoutId, CheckoutState, Checks, CommitId, DiffState, Entry,
    ForgeStatus, Inbox, Input, LocalChange, PullRequestNumber, PullRequestSummary, Reason,
    Timestamp,
};

pub const DEFAULT_BRANCH: &str = "main";

/// The commit every branch is at, until a scenario moves one.
pub const HEAD: &str = "1111111111111111111111111111111111111111";

/// The commit a branch moves to.
pub const NEXT_HEAD: &str = "2222222222222222222222222222222222222222";

/// The state of the diff of every checkout.
const DIFF: &str = "d1ff";

/// One machine, a forge, and two repositories on that forge, with the worktrees of the machine under `/work`.
pub struct Fleet {
    machine: MachineName,
    start: Timestamp,
}

impl Fleet {
    /// The host of the one forge.
    pub const FORGE: &'static str = "example.com";

    pub fn new() -> Self {
        Self {
            machine: MachineName::new("laptop").unwrap(),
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

    /// The worktree `/work/<worktree>`, with `branch` of `repository` checked out.
    pub fn checkout(&self, repository: &Repository, worktree: &str, branch: &str) -> Checkout {
        Checkout {
            machine: self.machine.clone(),
            worktree: format!("/work/{worktree}").into(),
            repository: repository.clone(),
            branch: BranchName::new(branch).unwrap(),
            project: None,
            session: None,
            started_from: None,
        }
    }

    pub fn worktree(&self, worktree: &str) -> CheckoutId {
        CheckoutId {
            machine: self.machine.clone(),
            worktree: format!("/work/{worktree}").into(),
        }
    }

    /// Git's side read the checkout `/work/<worktree>`.
    pub fn read(&self, worktree: &str, state: CheckoutState) -> Input {
        Input::LocalChangesChanged(LocalChange {
            checkout: self.worktree(worktree),
            state,
        })
    }

    /// What git says of a branch one pushed commit ahead of `base`, at [`HEAD`].
    pub fn ahead_of(&self, base: &str) -> CheckoutState {
        CheckoutState {
            base: BranchName::new(base).unwrap(),
            head_commit: CommitId::new(HEAD).unwrap(),
            ahead: 1,
            unpushed: 0,
            uncommitted: false,
            diff: DiffState::new(DIFF).unwrap(),
        }
    }

    /// An open pull request of a branch of the repository itself, from `head` into `base`, at [`HEAD`].
    pub fn pull_request(&self, number: u64, head: &str, base: &str) -> PullRequestSummary {
        PullRequestSummary {
            number: PullRequestNumber::new(number).unwrap(),
            title: format!("change {number}"),
            author: "someone".into(),
            draft: false,
            head: BranchName::new(head).unwrap(),
            head_commit: CommitId::new(HEAD).unwrap(),
            base: BranchName::new(base).unwrap(),
            from_fork: false,
            checks: Checks::default(),
            updated_at: self.start,
            url: format!("https://{}/pull/{number}", Self::FORGE),
        }
    }

    pub fn change(&self, repository: &Repository, branch: &str) -> ChangeId {
        ChangeId {
            repository: repository.clone(),
            branch: BranchName::new(branch).unwrap(),
        }
    }
}

/// An inbox as the scenarios read it: each group with the status of its forge,
/// and each entry under its parent, with its reason, its pull request, what is unpushed (`↑`) and uncommitted (`✎`).
///
/// ```text
/// example.com/acme/widgets: current at 2026-11-30T09:00:00Z
///   feature/one: mine #1 ↑2 ✎
///     feature/two: stacked #2
/// ```
pub struct Outline<'a>(pub &'a Inbox);

impl fmt::Display for Outline<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let time = |at: &Timestamp| at.to_rfc3339_opts(SecondsFormat::Secs, true);
        for group in &self.0.groups {
            write!(f, "{}: ", group.repository)?;
            match &group.status {
                ForgeStatus::NoForge => writeln!(f, "no forge")?,
                ForgeStatus::Asking => writeln!(f, "asking")?,
                ForgeStatus::Current { at } => writeln!(f, "current at {}", time(at))?,
                ForgeStatus::Old { since, error } => {
                    writeln!(f, "old since {}: {error}", time(since))?
                }
            }
            for stack in &group.stacks {
                write_entry(f, stack, 1)?;
            }
        }
        Ok(())
    }
}

fn write_entry(f: &mut fmt::Formatter<'_>, entry: &Entry, depth: usize) -> fmt::Result {
    let reason = match entry.reason {
        Reason::Mine => "mine",
        Reason::Stacked => "stacked",
        Reason::Below => "below",
    };
    let indent = depth * 2;
    write!(f, "{:indent$}{}: {reason}", "", entry.change.id().branch)?;
    if let Some(pr) = entry.change.pull_request() {
        write!(f, " {}", pr.number)?;
    }
    if let Some(state) = entry.change.local() {
        if state.unpushed > 0 {
            write!(f, " ↑{}", state.unpushed)?;
        }
        if state.uncommitted {
            f.write_str(" ✎")?;
        }
    }
    writeln!(f)?;
    for child in &entry.children {
        write_entry(f, child, depth + 1)?;
    }
    Ok(())
}
