//! The forge the scenarios run on, and the outline of an inbox they compare.

use std::fmt;

use chrono::{SecondsFormat, TimeDelta, TimeZone};
use komrade_kernel::Repository;
use komrade_review::{
    BranchName, ChangeId, Checks, CommitId, Concern, Delivery, Entry, FetchSource, ForgeHost,
    ForgeStatus, Inbox, PullRequestNumber, PullRequestSummary, Reason, Timestamp,
};

pub const DEFAULT_BRANCH: &str = "main";

/// The commit every pull request is at, until a scenario moves one.
pub const HEAD: &str = "1111111111111111111111111111111111111111";

/// The commit a pull request moves to.
pub const NEXT_HEAD: &str = "2222222222222222222222222222222222222222";

/// One forge, with two repositories on it.
pub struct Forge {
    start: Timestamp,
}

impl Forge {
    /// The host of the forge.
    pub fn host() -> ForgeHost {
        ForgeHost::new("example.com").unwrap()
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
        }
    }

    /// A delivery of this forge.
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

/// An inbox as the scenarios read it: each group with the status of its forge,
/// and each entry under its parent, with its reason, its pull request, and whether that is a draft.
///
/// ```text
/// example.com/acme/widgets: current at 2026-11-30T09:00:00Z
///   feature/one: mine #1
///     feature/two: asked #2 draft
/// ```
pub struct Outline<'a>(pub &'a Inbox);

impl fmt::Display for Outline<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let time = |at: &Timestamp| at.to_rfc3339_opts(SecondsFormat::Secs, true);
        for group in &self.0.groups {
            write!(f, "{}: ", group.repository)?;
            match &group.status {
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
        Reason::Asked => "asked",
        Reason::Stacked => "stacked",
        Reason::Below => "below",
    };
    let indent = depth * 2;
    let pull_request = entry.change.pull_request();
    write!(
        f,
        "{:indent$}{}: {reason} {}",
        "",
        entry.change.id().branch,
        pull_request.number
    )?;
    if pull_request.draft {
        f.write_str(" draft")?;
    }
    writeln!(f)?;
    for child in &entry.children {
        write_entry(f, child, depth + 1)?;
    }
    Ok(())
}
