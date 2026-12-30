//! The scene the scenarios run on, and the outline of an inbox they compare.

use std::fmt;
use std::path::PathBuf;

use chrono::{SecondsFormat, TimeDelta, TimeZone};
use komrade_kernel::{Repository, RepositoryCode};
use komrade_review::{
    BranchName, ChangeHead, ChangeId, Checks, CommitId, Concern, Delivery, FetchSource, ForgeHost,
    Input, Looked, Output, PullRequestNumber, PullRequestSummary, ReadState, Review, ReviewConfig,
    ReviewEvent, SourceId, SourceStatus, Timestamp,
};
use komrade_review_inbox::{
    Adoption, Attachment, GroupId, Inbox, InboxProjection, Row, RowId, RowsStated, StatedGroup,
    StatedRow,
};

pub const DEFAULT_BRANCH: &str = "main";

/// The commit every pull request is at, until a scenario moves one.
pub const HEAD: &str = "1111111111111111111111111111111111111111";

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

    /// Review with the forge, called `Example`, and the inbox with the source `sessions`, called `Sessions`.
    pub fn desk() -> Desk {
        Desk::new(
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
            looked: Looked::Everywhere,
            groups: Vec::new(),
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

/// Review and the inbox side by side, handed what happens as review's server hands it to them:
/// the branches of a stated set to review and then its rows to the inbox, and each event of review to the inbox.
pub struct Desk {
    review: Review,
    inbox: InboxProjection,
}

impl Desk {
    /// Review with these forges, and the inbox with these sources of rows, each under its title.
    pub fn new(
        row_sources: impl IntoIterator<Item = (SourceId, String)>,
        forges: impl IntoIterator<Item = (ForgeHost, String)>,
    ) -> Self {
        let review = Review::new(ReviewConfig::new(forges));
        let inbox = InboxProjection::new(row_sources, review.changes());
        Self { review, inbox }
    }

    /// The source `source` states `stated` at `now`. Returns what review said happened.
    pub fn state(
        &mut self,
        source: &SourceId,
        stated: RowsStated,
        now: Timestamp,
    ) -> Vec<ReviewEvent> {
        let branches = Input::BranchesStated {
            source: source.clone(),
            stated: stated.branches(),
        };
        let events = self.hear(branches, now);
        self.inbox.stated(source, stated);
        self.inbox.settle(self.review.changes());
        events
    }

    /// The repositories have these codes from now on.
    pub fn code(&mut self, codes: impl IntoIterator<Item = (Repository, RepositoryCode)>) {
        self.inbox.coded(codes.into_iter().collect());
        self.inbox.settle(self.review.changes());
    }

    /// Review takes `input` at `now`. Returns what review said happened.
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Vec<ReviewEvent> {
        let events = self.hear(input, now);
        self.inbox.settle(self.review.changes());
        events
    }

    /// The inbox as it is now.
    pub fn inbox(&self) -> &Inbox {
        self.inbox.inbox()
    }

    /// Someone counts `unread` as the head that makes a change unread from now on.
    pub fn count(&mut self, unread: ChangeHead) {
        self.inbox.count(unread, self.review.changes());
    }

    /// The inbox for the head `unread`, as it is now.
    pub fn counted(&self, unread: ChangeHead) -> &Inbox {
        self.inbox
            .counted(unread)
            .expect("someone counts that head")
    }

    /// Review takes `input`, and the inbox hears each event that review says.
    fn hear(&mut self, input: Input, now: Timestamp) -> Vec<ReviewEvent> {
        let events: Vec<ReviewEvent> = self
            .review
            .handle(input, now)
            .into_iter()
            .filter_map(|output| match output {
                Output::Emit(event) => Some(event),
                _ => None,
            })
            .collect();
        for event in &events {
            self.inbox.heard(event);
        }
        events
    }
}

/// An inbox as the scenarios read it: each source with its status, then each group with its name,
/// and each row under the one it is listed under, after its folders, with what it is called alone, its badges and what
/// is attached to it.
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
    write!(f, "{:indent$}", "")?;
    for folder in &row.folders {
        write!(f, "{folder}/ ")?;
    }
    f.write_str(&row.title)?;
    if let Some(full_title) = &row.full_title {
        write!(f, " = {full_title}")?;
    }
    match row.state {
        None => {}
        Some(ReadState::Read) => f.write_str(" (read)")?,
        Some(ReadState::Unread { new: None }) => f.write_str(" (unread)")?,
        Some(ReadState::Unread { new: Some(new) }) => write!(f, " (unread, {new} new)")?,
    }
    if row.answered > 0 {
        write!(f, " ({} answered)", row.answered)?;
    }
    if let Some(now) = &row.last_verdict {
        write!(f, " ({:?}, then {:?})", now.last.verdict, now.since)?;
    }
    if let Some(Adoption::NotAdopted) = row.adoption {
        f.write_str(" (not adopted)")?;
    }
    for badge in &row.badges {
        write!(f, " [{badge}]")?;
    }
    for attachment in &row.attachments {
        match attachment {
            Attachment::Session { id, name } => write!(f, " | session {name} ({id})")?,
            Attachment::Worktree { path } => write!(f, " | worktree {}", path.display())?,
            Attachment::Branch { change, base } => {
                write!(f, " | branch {}", change.branch)?;
                if let Some(base) = base {
                    write!(f, " onto {base}")?;
                }
            }
            Attachment::PullRequest { summary, code } => {
                f.write_str(" | pr ")?;
                if let Some(code) = code {
                    write!(f, "{code}")?;
                }
                write!(f, "{}", summary.number)?;
                if summary.draft {
                    f.write_str(" draft")?;
                }
            }
            Attachment::MergedPullRequest { number, code, .. } => {
                f.write_str(" | merged ")?;
                if let Some(code) = code {
                    write!(f, "{code}")?;
                }
                write!(f, "{number}")?;
            }
            Attachment::UnmergedPullRequest { unmerged, code } => {
                f.write_str(" | not merged ")?;
                if let Some(code) = code {
                    write!(f, "{code}")?;
                }
                write!(f, "{}", unmerged.number)?;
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
