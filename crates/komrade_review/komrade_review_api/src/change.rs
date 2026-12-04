//! A change as a subject of review: what names one, and its content as live state.
//!
//! A client that looks at one change follows its stream, and that is how review learns which change someone
//! looks at. What the change is arrives on that stream: a snapshot, and then each part of it that changed, whole.

use komrade_control_api::Subject;
use komrade_kernel::Repository;
use serde::{Deserialize, Serialize};

use crate::{PullRequest, Review, Source, Timestamp};

/// A change of review, as a subject of the control plane: `/api/review/subjects/change/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change;

impl Subject for Change {
    type Feature = Review;
    const KIND: &'static str = "change";
    type Name = ChangeName;
    type State = ChangeContent;
    type Change = ContentChange;
}

/// What names a change: its repository and its branch, as the `branch` attachment of a row says them.
///
/// A change is known while a row of the inbox names its branch.
/// As the query of its stream: `?repository=github.com%2Facme%2Fwidgets&branch=feature%2Fone`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ChangeName {
    pub repository: Repository,
    pub branch: String,
}

/// The live state of a change: everything review holds of it, for the one who has it open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeContent {
    /// What the inbox says of it. Its keys are keys of the content itself.
    #[serde(flatten)]
    pub summary: ChangeSummary,
    /// Its commits and its files, or why they are not there.
    pub files: ChangeFiles,
}

/// How the commits and the files of a change stand.
///
/// They are read with git, in a clone that review keeps, at the head of the pull request of the change.
/// With `serde`, its `state` key names it: `{ "state": "fetching", "head": "9f86d081…" }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum ChangeFiles {
    /// No forge knows a pull request of the change, so nobody names a head to read.
    #[default]
    NoPullRequest,
    /// The commits of this head are on their way.
    Fetching { head: String },
    /// The commits and the files of the change at its head.
    Ready(FilesAtHead),
    /// The commits of this head are not there, and why.
    /// Review asks for them again when someone starts to look at the change, and on `refresh`.
    Unavailable { head: String, reason: FetchFailure },
}

/// Why the commits of a head are not in review's clone. With `serde`: `"unreachable"`, `"ref-not-found"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FetchFailure {
    /// Where git fetches the head from did not answer: there is no network, the forge is down, or it let nobody in.
    Unreachable,
    /// The forge no longer has the ref of the head, or the branch it merges into.
    RefNotFound,
    /// The forge has other commits under the ref by now: the branch was pushed again.
    /// The next delivery of the forge names the new head.
    HeadNotFound,
    /// Review is to reach the forge with what komrade holds for itself, and komrade was given nothing.
    NotConfigured,
    /// The head and the branch it merges into share no history.
    NoMergeBase,
    /// Review's clone could not be made, written or read.
    Failed,
}

/// The commits and the files of a change at one head.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesAtHead {
    /// The head commit that they are the files of.
    pub head: String,
    /// The commit that the head is compared with: where its history left the branch it merges into.
    pub base: String,
    /// Each commit from the base to the head, the oldest first.
    pub commits: Vec<Commit>,
    /// Each file that the change touches, in the order of the diff.
    pub files: Vec<ChangedFile>,
}

/// One commit of a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub id: String,
    /// The first line of its message.
    pub title: String,
    /// The name of its author.
    pub author: String,
    pub authored_at: Timestamp,
}

/// What a change does to one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    /// The path of the file after the change. Of a deleted file, the path it had.
    pub path: String,
    /// The path it had before the change, when it was moved or copied. `null` otherwise.
    pub old_path: Option<String>,
    pub status: FileStatus,
    /// Whether the file is no text. Such a file has no lines to show.
    pub binary: bool,
    /// How many lines the change adds to it.
    pub added: u32,
    /// How many lines the change removes from it.
    pub removed: u32,
    /// Its patch: the part of the diff that is about it, in the unified format, as git writes it.
    /// The patches of every file of a change, one after the other, are the diff of the change.
    pub patch: String,
}

/// What became of a file in a change. With `serde`: `"added"`, `"renamed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FileStatus {
    Added,
    Deleted,
    /// It is where it was, with other content or another mode.
    Modified,
    /// The change moved it from its `old_path`.
    Renamed,
    /// The change made it as a copy of its `old_path`.
    Copied,
}

/// What the inbox says of a change: the pull request of its branch, the branch it is compared with, its place in
/// its stack, and how current the forge of its repository is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSummary {
    /// The branch it is compared with: the base of its pull request when it has one,
    /// and what the source of its row knows otherwise. `null` when nobody knows one.
    pub base: Option<String>,
    /// What its forge last said of its pull request. `null` when no forge delivered one for its branch.
    pub pull_request: Option<PullRequest>,
    /// The place of its branch in its stack. `null` for a branch that is in no stack.
    pub stack: Option<StackPlace>,
    /// The forge of its repository, as the source of the inbox it is, with how current what it said is.
    /// `null` when the host of the repository has no forge.
    pub forge: Option<Source>,
}

/// The place of a branch in its stack: `1` of `4` is the branch nearest to the trunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackPlace {
    pub position: u32,
    /// How many branches the stack has.
    pub size: u32,
    /// What names the stack on its forge, when the forge keeps it as one.
    pub id: Option<String>,
}

/// What one part of a change is now: a message of the stream of a change.
///
/// With `serde`, its `change` key names it: `{ "change": "left" }`.
/// A change says the whole of its part, so one that repeats what a client holds changes nothing when it is applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum ContentChange {
    /// What the inbox says of the change now: its pull request, or that it has none, and how old that is.
    /// It is larger than a change that left, so it is kept apart.
    PullRequestChanged(Box<ChangeSummary>),
    /// How the commits and the files of the change stand now: the files at its head, each with its patch,
    /// or that its commits are on their way, or not there, and why.
    FilesChanged(ChangeFiles),
    /// No row of the inbox names its branch any more.
    /// Nothing comes after it until a row names the branch again, and then each part comes whole.
    Left,
}

impl ChangeContent {
    /// Takes in what one part is now. A change that left holds nothing any more.
    pub fn apply(&mut self, change: ContentChange) {
        match change {
            ContentChange::PullRequestChanged(summary) => self.summary = *summary,
            ContentChange::FilesChanged(files) => self.files = files,
            ContentChange::Left => *self = Self::default(),
        }
    }
}
