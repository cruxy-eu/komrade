//! The inbox as the live state of review: the pull requests that concern me as changes, in stacks,
//! one part for each repository.

use komrade_kernel::Repository;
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
    /// The status of the forge of the repository, which is the same on every repository of that forge.
    pub status: ForgeStatus,
    /// The root of each stack, by the number of its pull request.
    pub stacks: Vec<Entry>,
}

/// How current what the forge of a repository said is.
///
/// With `serde`, its `status` key names it: `{ "status": "current", "at": "2026-11-30T09:00:00Z" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ForgeStatus {
    /// The forge has not answered in this run.
    Asking,
    /// The forge last answered at this moment.
    Current { at: Timestamp },
    /// The forge cannot be asked since this moment, for this reason. What it said last stays.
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

/// A change of the inbox, at its place in its stack: one branch of the repository of its part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The branch of the change, which names it within its repository: the head of its pull request.
    pub branch: String,
    pub reason: Reason,
    /// The branch it is compared with: the base of its pull request.
    pub base: String,
    /// What its forge last said of its pull request.
    pub pull_request: PullRequest,
    /// The entries stacked on it, by the number of their pull request.
    pub children: Vec<Entry>,
}

/// Why a change is in the inbox. With `serde`: `"mine"`, `"asked"`, `"stacked"` or `"below"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// I opened its pull request.
    Mine,
    /// Its pull request asks for my review, and it is not mine.
    Asked,
    /// It is stacked on a change of mine, at any depth, and it is neither mine nor asked.
    Stacked,
    /// A change of mine is stacked on it, at any depth: it is there so the stack is whole.
    Below,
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
