//! The inbox as the live state of review: my checkouts as changes, in stacks, one part for each repository,
//! and the sources they were learned from.

use komrade_kernel::{Repository, SessionId};
use serde::{Deserialize, Serialize};

/// A moment, in UTC. With `serde`, it is RFC 3339: `"2026-11-30T09:00:00Z"`.
pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// The live state of review: its sources, and one part for each repository that has a change in the inbox,
/// by repository.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbox {
    /// Where the inbox was learned from, each with how current it is: the sessions first, then each forge, by host.
    /// An empty inbox says why here.
    pub sources: Vec<Source>,
    pub repositories: Vec<RepositoryInbox>,
}

/// One source of the inbox, with how current what it said is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub source: SourceKind,
    pub status: SourceStatus,
}

/// Where review learns something from.
///
/// With `serde`, its `kind` key names it: `{ "kind": "forge", "host": "github.com" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SourceKind {
    /// The sessions and worktrees of the daemon's machine: they make the entries.
    Sessions,
    /// A forge, which delivers the pull requests that are attached to the entries.
    Forge { host: String },
}

/// How current what a source said is.
///
/// With `serde`, its `status` key names it: `{ "status": "current", "at": "2026-11-30T09:00:00Z" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum SourceStatus {
    /// The source has said nothing in this run.
    Waiting,
    /// What it said last is as of this moment.
    Current { at: Timestamp },
    /// The source cannot be asked since this moment, for this reason. What it said last stays.
    Old { since: Timestamp, error: ForgeError },
}

/// Why a forge cannot be asked.
///
/// With `serde`, its `error` key names it: `{ "error": "unreachable", "reason": "timed out" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ForgeError {
    NotSignedIn,
    /// The forge asks to wait until this moment.
    AskedToWait {
        until: Timestamp,
    },
    Unreachable {
        reason: String,
    },
}

/// What one repository's part of the inbox is now: every stack, whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryInbox {
    pub repository: Repository,
    /// The root of each stack: by the number of its pull request, and the ones without after them, by branch.
    pub stacks: Vec<Entry>,
}

/// A change of the inbox, at its place in its stack: one branch of the repository of its part,
/// which a worktree of mine has checked out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The branch of the change, which names it within its repository.
    pub branch: String,
    /// The branch it is compared with: the base of its pull request when it has one,
    /// and the branch a session of it was started from otherwise. `null` when neither is known.
    pub base: Option<String>,
    /// What its forge last said of its pull request, when it has one.
    pub pull_request: Option<PullRequest>,
    /// Every worktree that has its branch checked out, by path. There is one at least.
    pub checkouts: Vec<Checkout>,
    /// The entries stacked on it: by the number of their pull request, and the ones without after them, by branch.
    pub children: Vec<Entry>,
}

/// A worktree that has the branch of a change checked out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkout {
    /// The path of the worktree, on the daemon's machine.
    pub worktree: String,
    /// What the worktree is called in its project, when it is in one: `acme/widgets/feature-one`.
    pub project: Option<String>,
    /// The sessions that work in it.
    pub sessions: Vec<SessionId>,
    /// The branch a session of it was started from, when one is known.
    pub started_from: Option<String>,
}

/// What a forge knows of the pull request of a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    /// The login that opened it.
    pub author: String,
    pub draft: bool,
    /// The commit the forge has for its head.
    pub head_commit: String,
    pub checks: Checks,
    /// When it last changed on its forge.
    pub updated_at: Timestamp,
    /// Its page on its forge.
    pub url: String,
    /// Why it concerns me, when its forge says so.
    pub concern: Option<Concern>,
}

/// Why a pull request concerns me. With `serde`: `"opened-by-me"` or `"asks-my-review"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Concern {
    OpenedByMe,
    /// It asks for my review, by my name, and I did not open it.
    AsksMyReview,
}

/// How the checks of a pull request stand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checks {
    pub passed: u32,
    pub failed: u32,
    pub running: u32,
}

/// What one part of the inbox is now: a message of the live stream of review.
///
/// With `serde`, its `change` key names it:
/// `{ "change": "repository-removed", "repository": "github.com/acme/widgets" }`.
/// A change says the whole of its part, so one that repeats what a client holds changes nothing when it is applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum InboxChange {
    /// What the sources of the inbox are now, every one of them.
    SourcesChanged { sources: Vec<Source> },
    /// What one repository's part of the inbox is now, whole.
    RepositoryChanged(RepositoryInbox),
    /// A repository has no change in the inbox any more.
    RepositoryRemoved { repository: Repository },
}

impl Inbox {
    /// The changes that turn this inbox into `next`: the sources first, when they are not the same,
    /// and then one for each repository whose part is not the same, by repository.
    pub fn changes_to(&self, next: &Inbox) -> Vec<InboxChange> {
        let sources = (self.sources != next.sources).then(|| InboxChange::SourcesChanged {
            sources: next.sources.clone(),
        });
        let removed = self
            .repositories
            .iter()
            .filter(|part| next.part(&part.repository).is_none())
            .map(|part| {
                let repository = part.repository.clone();
                (
                    &part.repository,
                    InboxChange::RepositoryRemoved { repository },
                )
            });
        let changed = next
            .repositories
            .iter()
            .filter(|part| self.part(&part.repository) != Some(*part))
            .map(|part| {
                (
                    &part.repository,
                    InboxChange::RepositoryChanged(part.clone()),
                )
            });
        let mut of_repositories: Vec<(&Repository, InboxChange)> = removed.chain(changed).collect();
        of_repositories.sort_by_key(|(repository, _)| *repository);
        sources
            .into_iter()
            .chain(of_repositories.into_iter().map(|(_, change)| change))
            .collect()
    }

    /// Takes in what one part is now, and keeps the parts of the repositories by repository.
    pub fn apply(&mut self, change: InboxChange) {
        match change {
            InboxChange::SourcesChanged { sources } => self.sources = sources,
            InboxChange::RepositoryChanged(part) => {
                match self
                    .repositories
                    .binary_search_by(|held| held.repository.cmp(&part.repository))
                {
                    Ok(at) => self.repositories[at] = part,
                    Err(at) => self.repositories.insert(at, part),
                }
            }
            InboxChange::RepositoryRemoved { repository } => {
                self.repositories
                    .retain(|part| part.repository != repository);
            }
        }
    }

    /// The part of `repository`, when it has one.
    pub fn part(&self, repository: &Repository) -> Option<&RepositoryInbox> {
        self.repositories
            .iter()
            .find(|part| part.repository == *repository)
    }
}
