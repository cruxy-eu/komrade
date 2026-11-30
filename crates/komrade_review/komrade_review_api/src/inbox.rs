//! The inbox as the live state of review: the changes that concern me, as stacks, one part for each repository.

use komrade_kernel::{MachineName, Repository, SessionId};
use serde::{Deserialize, Serialize};

/// A moment, in UTC. With `serde`, it is RFC 3339: `"2026-11-30T09:00:00Z"`.
pub type Timestamp = chrono::DateTime<chrono::Utc>;

/// The live state of review: one part for each repository that has a change in the inbox, by repository.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbox {
    pub repositories: Vec<RepositoryInbox>,
}

/// What one repository's part of the inbox is now: the status of its forge, and every stack, whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryInbox {
    pub repository: Repository,
    pub status: ForgeStatus,
    /// The root of each stack: by the number of its pull request, and the ones without after them, by branch.
    pub stacks: Vec<Entry>,
}

/// How current the forge's side of a repository is. It says nothing of git's side.
///
/// With `serde`, its `status` key names it: `{ "status": "current", "at": "2026-11-30T09:00:00Z" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ForgeStatus {
    /// No forge is set up for the host of the repository: git's side is all there is.
    NoForge,
    /// The repository is watched, and no delivery has arrived yet.
    Asking,
    /// The last delivery arrived at this moment.
    Current { at: Timestamp },
    /// The forge cannot be asked since this moment, for this reason. What it said last stays.
    Old { since: Timestamp, error: ForgeError },
}

/// Why the forge of a repository cannot be asked.
///
/// With `serde`, its `error` key names it: `{ "error": "unreachable", "reason": "timed out" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ForgeError {
    NotSignedIn,
    /// The repository is not there, or not mine to read.
    NotFound,
    /// The forge asks to wait until this moment.
    AskedToWait {
        until: Timestamp,
    },
    Unreachable {
        reason: String,
    },
}

/// A change of the inbox, at its place in its stack: one branch of the repository of its part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The branch of the change, which names it within its repository.
    pub branch: String,
    pub reason: Reason,
    /// The branch it is compared with: its pull request's base when a forge knows one, and the base git found
    /// otherwise.
    pub base: String,
    /// Git's side: the state of the checkout that is furthest ahead, when one was read.
    pub local: Option<LocalState>,
    /// The forge's side: its pull request, when a forge knows one.
    pub pull_request: Option<PullRequest>,
    /// Every checkout of its branch, in my fleet. None for a change that is stacked or below.
    pub checkouts: Vec<Checkout>,
    /// The entries stacked on it: by the number of their pull request, and the ones without after them, by branch.
    pub children: Vec<Entry>,
}

/// Why a change is in the inbox. With `serde`: `"mine"`, `"stacked"` or `"below"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// One of my checkouts has its branch.
    Mine,
    /// It is stacked on a change of mine, at any depth, and no checkout of mine has its branch.
    Stacked,
    /// A change of mine is stacked on it, at any depth: it is there so the stack is whole.
    Below,
}

/// What git knows of a change, from one of its checkouts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalState {
    /// The commit the branch is at.
    pub head_commit: String,
    /// How many commits it has that its base has not.
    pub ahead: u32,
    /// How many of those are not on the forge.
    pub unpushed: u32,
    /// Whether the work tree holds changes that are in no commit.
    pub uncommitted: bool,
    /// The hash of its whole diff: a new value is a new state of the diff.
    pub diff: String,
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
}

/// How the checks of a pull request stand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checks {
    pub passed: u32,
    pub failed: u32,
    pub running: u32,
}

/// A worktree somewhere in my fleet that has the branch of a change checked out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkout {
    pub machine: MachineName,
    /// The path of the worktree, on its machine.
    pub worktree: String,
    /// What the worktree is called in its project, when it is in one: `acme/widgets/feature-one`.
    pub project: Option<String>,
    /// The session that works in it, when there is one.
    pub session: Option<SessionId>,
    /// The branch the session was started from, when it is known.
    pub started_from: Option<String>,
}

/// What one repository's part of the inbox is now: a message of the live stream of review.
///
/// With `serde`, its `change` key names it:
/// `{ "change": "repository-removed", "repository": "github.com/acme/widgets" }`.
/// A change can repeat what a client holds already, and applying it again changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum InboxChange {
    /// What one repository's part of the inbox is now, whole.
    RepositoryChanged(RepositoryInbox),
    /// A repository has no change in the inbox any more.
    RepositoryRemoved { repository: Repository },
}

impl Inbox {
    /// The changes that turn this inbox into `next`, one for each repository whose part is not the same,
    /// by repository.
    pub fn changes_to(&self, next: &Inbox) -> Vec<InboxChange> {
        let removed = self
            .repositories
            .iter()
            .filter(|part| next.part(&part.repository).is_none())
            .map(|part| InboxChange::RepositoryRemoved {
                repository: part.repository.clone(),
            });
        let changed = next
            .repositories
            .iter()
            .filter(|part| self.part(&part.repository) != Some(*part))
            .map(|part| InboxChange::RepositoryChanged(part.clone()));
        let mut changes: Vec<InboxChange> = removed.chain(changed).collect();
        changes.sort_by(|one, other| one.repository().cmp(other.repository()));
        changes
    }

    /// Takes in what one repository's part is now, and keeps the parts by repository.
    pub fn apply(&mut self, change: InboxChange) {
        match change {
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

impl InboxChange {
    /// The repository whose part it says.
    pub fn repository(&self) -> &Repository {
        match self {
            InboxChange::RepositoryChanged(part) => &part.repository,
            InboxChange::RepositoryRemoved { repository } => repository,
        }
    }
}
