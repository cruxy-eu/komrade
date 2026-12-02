//! The scene the scenarios run on, and the outline of an inbox they compare.

use std::fmt;
use std::path::PathBuf;

use chrono::{SecondsFormat, TimeDelta, TimeZone};
use komrade_kernel::Repository;
use komrade_review::{
    BranchName, ChangeId, Checkout, Checks, CommitId, Concern, Delivery, Entry, FetchSource,
    ForgeHost, Inbox, PullRequestNumber, PullRequestSummary, SourceKind, SourceStatus, Timestamp,
};

pub const DEFAULT_BRANCH: &str = "main";

/// The commit every pull request is at, until a scenario moves one.
pub const HEAD: &str = "1111111111111111111111111111111111111111";

/// The commit a pull request moves to.
pub const NEXT_HEAD: &str = "2222222222222222222222222222222222222222";

/// My machine, and one forge with two repositories on it.
pub struct Scene {
    start: Timestamp,
}

impl Scene {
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

    /// A worktree of mine with `branch` of `repository` checked out, at `/work/<repository>/<branch>`,
    /// in no project and with no session.
    pub fn checkout(&self, repository: &Repository, branch: &str) -> Checkout {
        Checkout {
            worktree: PathBuf::from(format!("/work/{}/{branch}", repository.name())),
            repository: repository.clone(),
            branch: BranchName::new(branch).unwrap(),
            project: None,
            sessions: Vec::new(),
            started_from: None,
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

/// An inbox as the scenarios read it: each source with its status, then each group,
/// and each entry under its parent, with its pull request, whether that is a draft, and its base.
///
/// ```text
/// sessions: current at 2026-11-30T09:00:00Z
/// forge example.com: waiting
/// example.com/acme/widgets
///   feature/one #1 onto main
///     feature/two #2 draft onto feature/one
///   main
/// ```
pub struct Outline<'a>(pub &'a Inbox);

impl fmt::Display for Outline<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let time = |at: &Timestamp| at.to_rfc3339_opts(SecondsFormat::Secs, true);
        for source in &self.0.sources {
            match &source.kind {
                SourceKind::Sessions => write!(f, "sessions: ")?,
                SourceKind::Forge(host) => write!(f, "forge {host}: ")?,
            }
            match &source.status {
                SourceStatus::Waiting => writeln!(f, "waiting")?,
                SourceStatus::Current { at } => writeln!(f, "current at {}", time(at))?,
                SourceStatus::Old { since, error } => {
                    writeln!(f, "old since {}: {error}", time(since))?
                }
            }
        }
        for group in &self.0.groups {
            writeln!(f, "{}", group.repository)?;
            for stack in &group.stacks {
                write_entry(f, stack, 1)?;
            }
        }
        Ok(())
    }
}

fn write_entry(f: &mut fmt::Formatter<'_>, entry: &Entry, depth: usize) -> fmt::Result {
    let indent = depth * 2;
    write!(f, "{:indent$}{}", "", entry.change.id().branch)?;
    if let Some(pull_request) = entry.change.pull_request() {
        write!(f, " {}", pull_request.number)?;
        if pull_request.draft {
            f.write_str(" draft")?;
        }
    }
    if let Some(base) = entry.change.base() {
        write!(f, " onto {base}")?;
    }
    writeln!(f)?;
    for child in &entry.children {
        write_entry(f, child, depth + 1)?;
    }
    Ok(())
}
