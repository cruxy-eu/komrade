//! The scene the scenarios run on, and the outline of an inbox they compare.

use std::fmt;
use std::path::PathBuf;

use chrono::{SecondsFormat, TimeDelta, TimeZone};
use komrade_kernel::Repository;
use komrade_review::{
    Attachment, BranchName, ChangeId, Checks, CommitId, Concern, Delivery, FetchSource, ForgeHost,
    GroupId, Inbox, PullRequestNumber, PullRequestSummary, ReviewConfig, Row, RowId, RowsStated,
    SourceId, SourceStatus, StatedGroup, StatedRow, Timestamp,
};

pub const DEFAULT_BRANCH: &str = "main";

/// The commit every pull request is at, until a scenario moves one.
pub const HEAD: &str = "1111111111111111111111111111111111111111";

/// The commit a pull request moves to.
pub const NEXT_HEAD: &str = "2222222222222222222222222222222222222222";

/// One source of rows, `sessions`, and one forge, `example.com`, with two repositories on it.
pub struct Scene {
    start: Timestamp,
}

impl Scene {
    /// The source of rows.
    pub fn sessions() -> SourceId {
        SourceId::new("sessions")
    }

    /// The host of the forge.
    pub fn host() -> ForgeHost {
        ForgeHost::new("example.com").unwrap()
    }

    /// Review with the source `sessions`, called `Sessions`, and the forge, called `Example`.
    pub fn config() -> ReviewConfig {
        ReviewConfig::new(
            [(Self::sessions(), "Sessions".to_owned())],
            [(Self::host(), "Example".to_owned())],
        )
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

    /// The row of a worktree at `/work/<repository>/<branch>` that has `branch` of `repository` checked out:
    /// in the group of its repository, with the branch as its title, and with no base that its source knows.
    pub fn worktree(&self, repository: &Repository, branch: &str) -> StatedRow {
        let path = format!("/work/{}/{branch}", repository.name());
        StatedRow {
            group: Some(StatedGroup {
                id: GroupId::new(&format!("project:{}", repository.name())),
                title: Some(format!("{}/{}", repository.owner(), repository.name())),
            }),
            attachments: vec![
                Attachment::Worktree {
                    path: PathBuf::from(&path),
                },
                Attachment::Branch {
                    change: self.change(repository, branch),
                    base: None,
                },
            ],
            ..StatedRow::new(RowId::new(&format!("worktree:{path}")), branch)
        }
    }

    /// What a source states at `minutes`.
    pub fn rows(&self, minutes: i64, rows: Vec<StatedRow>) -> RowsStated {
        RowsStated {
            as_of: self.at(minutes),
            rows,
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

/// An inbox as the scenarios read it: each source with its status, then each group with its name,
/// and each row under the one it is listed under, with its badges and what is attached to it.
///
/// ```text
/// Sessions: current at 2026-11-30T09:00:00Z
/// Example: waiting
/// acme/widgets (project:widgets)
///   feature/one | worktree /work/widgets/feature/one | branch feature/one onto main | pr #1 draft | stack 1/2
///     change 2 | branch feature/two onto feature/one | pr #2 | stack 2/2
/// ```
pub struct Outline<'a>(pub &'a Inbox);

impl fmt::Display for Outline<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let time = |at: &Timestamp| at.to_rfc3339_opts(SecondsFormat::Secs, true);
        for source in &self.0.sources {
            write!(f, "{}: ", source.title)?;
            match &source.status {
                SourceStatus::Waiting => writeln!(f, "waiting")?,
                SourceStatus::Current { at } => writeln!(f, "current at {}", time(at))?,
                SourceStatus::Old { since, error } => {
                    writeln!(f, "old since {}: {error}", time(since))?
                }
            }
        }
        for group in &self.0.groups {
            match &group.title {
                Some(title) => writeln!(f, "{title} ({})", group.id)?,
                None => writeln!(f, "no title ({})", group.id)?,
            }
            for row in &group.rows {
                write_row(f, row, 1)?;
            }
        }
        Ok(())
    }
}

fn write_row(f: &mut fmt::Formatter<'_>, row: &Row, depth: usize) -> fmt::Result {
    let indent = depth * 2;
    write!(f, "{:indent$}{}", "", row.title)?;
    for badge in &row.badges {
        write!(f, " [{badge}]")?;
    }
    for attachment in &row.attachments {
        match attachment {
            Attachment::Session { id } => write!(f, " | session {id}")?,
            Attachment::Worktree { path } => write!(f, " | worktree {}", path.display())?,
            Attachment::Branch { change, base } => {
                write!(f, " | branch {}", change.branch)?;
                if let Some(base) = base {
                    write!(f, " onto {base}")?;
                }
            }
            Attachment::PullRequest(pull_request) => {
                write!(f, " | pr {}", pull_request.number)?;
                if pull_request.draft {
                    f.write_str(" draft")?;
                }
            }
            Attachment::Stack(place) => {
                write!(f, " | stack {}/{}", place.position, place.size)?;
                if let Some(id) = &place.id {
                    write!(f, " of {id}")?;
                }
            }
        }
    }
    writeln!(f)?;
    for child in &row.children {
        write_row(f, child, depth + 1)?;
    }
    Ok(())
}
