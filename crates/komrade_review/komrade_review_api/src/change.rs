//! A change as a subject of review: what names one, and its content as live state.
//!
//! A client that looks at one change follows its stream, and that is how review learns which change someone
//! looks at. What the change is arrives on that stream: a snapshot, and then each part of it that changed, whole.

use komrade_control_api::Subject;
use komrade_kernel::Repository;
use serde::{Deserialize, Serialize};

use crate::Checks;
use crate::review::known_verdict;
use crate::{
    ContentNow, LastVerdict, PullRequest, PullRequestContent, ReadState, Review, Source, Threads,
    Timestamp, Unread,
};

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

/// What names a change: its repository and its branch, as the `branch` attachment of a row says them,
/// with the head that counts as unread for the one who follows it.
///
/// A change is known while a checkout has its branch, or a forge an open pull request of it.
/// As the query of its stream: `?repository=github.com%2Facme%2Fwidgets&branch=feature%2Fone&unread=pushed`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ChangeName {
    pub repository: Repository,
    pub branch: String,
    /// The head that counts as unread. A query that names none counts the pushed head.
    #[serde(default)]
    pub unread: Unread,
}

/// The live state of a change: everything review holds of it, for the one who has it open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeContent {
    /// What the inbox says of it. Its keys are keys of the content itself.
    #[serde(flatten)]
    pub summary: ChangeSummary,
    /// What the forge says of its pull request in full. From a daemon that does not say it, it is as with no pull request.
    #[serde(default)]
    pub content: PullRequestContent,
    /// Its heads: the local one and the pushed one, each when it has one.
    pub heads: Heads,
    /// How I stand with it, for the head that its stream was followed with, as `state` and `new`, as a row of the
    /// inbox says them. Neither is there when the change has no head to read.
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ReadState>,
    /// My last verdict on it, for the same head as `state`. Missing when I gave none, and from an older daemon.
    /// What this client does not know reads as missing.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known_verdict"
    )]
    pub last_verdict: Option<LastVerdict>,
    /// Its commits and its files, or why they are not there.
    pub files: ChangeFiles,
    /// What I wrote on its code.
    pub threads: Threads,
}

/// The heads of a change: each place that says which commit it is at.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heads {
    /// The commit that a checkout on the daemon's machine has its branch at. `null` when none has it.
    pub local: Option<HeadAt>,
    /// The head commit of its pull request, as its forge has it. `null` when it has no pull request.
    pub pushed: Option<HeadAt>,
}

/// One head of a change: its commit, and when it moved there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadAt {
    pub commit: String,
    /// The date of the commit for a local head, and when its forge says the pull request last changed for a
    /// pushed one.
    pub at: Timestamp,
}

/// What the heads of a change are now, and how I stand with it for the head that its stream was followed with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadsNow {
    pub heads: Heads,
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub state: Option<ReadState>,
    /// My last verdict on it, for the same head as `state`. Missing when I gave none, and from an older daemon.
    /// What this client does not know reads as missing.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known_verdict"
    )]
    pub last_verdict: Option<LastVerdict>,
}

/// How the commits and the files of a change stand.
///
/// They are read with git, in a clone that review keeps, at the head that the stream was followed with, or at the other one
/// when the change has only that.
/// With `serde`, its `state` key names it: `{ "state": "fetching", "head": "9f86d081…" }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum ChangeFiles {
    /// Nobody names a head to read: no forge knows a pull request of the change, and no checkout says the commit that it has
    /// its branch at.
    #[default]
    NoPullRequest,
    /// The change is at this head on the daemon's machine alone, and no checkout says which branch to compare it with.
    NoBase { head: String },
    /// The commits of this head are on their way.
    Fetching { head: String },
    /// The commits and the files of the change at its head.
    Ready(FilesAtHead),
    /// The commits of this head are there, and its diff is too large to be sent. The next head may have one that is not.
    TooLarge { head: String },
    /// The commits of this head are not there, and why.
    /// Review asks for them again when someone starts to look at the change, and on `refresh`.
    Unavailable { head: String, reason: FetchFailure },
}

/// Why the commits of a head are not in review's clone. With `serde`: `"unreachable"`, `"ref-not-found"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FetchFailure {
    /// Where git fetches the head from did not answer: there is no network, the forge is down, or it does not
    /// let git read the repository and did not say that it wants a login.
    Unreachable,
    /// The forge wants a login over HTTPS, and git has none that it takes.
    NoLogin,
    /// The forge, or the clone of the checkout, no longer has the ref of the head, or the branch it merges into.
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
    /// Review's clone does not hold them, and I switched off the forge that does.
    SwitchedOff,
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
    /// When the clones fetched the head from the checkout of the change. It is not there for a head that its forge has: how
    /// old that is stands with the forge. Nor is it while the branch that the head is compared with still has to be read,
    /// since the clones are busy with another fetch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<Timestamp>,
    /// How I stand with them.
    pub marks: FileMarks,
}

/// How I stand with the files of a change at one head: what is new in them, and which I viewed.
///
/// With `serde`: `{ "since": { "state": "comparing" }, "viewed": ["src/lib.rs"] }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMarks {
    pub since: SinceSeen,
    /// The path of each file that I viewed, and that the change does the same to since. A file that has two patches, as one
    /// that became a link, is viewed with both.
    pub viewed: Vec<String>,
}

/// What of the files of a change is new since my last look.
///
/// With `serde`, its `state` key names it: `{ "state": "never-seen" }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum SinceSeen {
    /// Everything: I have not seen the change, so there is no seen mark to take back.
    #[default]
    NeverSeen,
    /// Everything too: I have seen the change, and review's clone lost what I saw.
    Lost,
    /// It is being worked out, and comes with the next `files-marked`.
    Comparing,
    Compared {
        /// How each file stands, one for each of the files and in their order.
        files: Vec<FileSince>,
        /// The path of each file that the change touched when I saw it, and does not touch now.
        left: Vec<String>,
    },
}

/// How a file stands next to what the change did to it when I saw it.
///
/// With `serde`, its `state` key names it: `{ "state": "same" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum FileSince {
    /// The change does nothing to it that it did not do then, also when it stands on a newer base.
    Same,
    /// It is new, by these lines. It has none when another thing is new: its name, which file it was made out of, its mode,
    /// that it is deleted, or its content when that is no text.
    New {
        /// Lines that the change adds, by their numbers in the file after it.
        added: Vec<LineRange>,
        /// Lines that the change removes, by their numbers in the file before it.
        removed: Vec<LineRange>,
    },
}

/// Lines of a file that follow each other: `count` of them, from the one at `start`, where the first is 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineRange {
    pub start: u32,
    pub count: u32,
}

/// How I stand now with the files at a head, and when it was fetched: what `files-marked` says. The files are not in it, so a patch travels once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesMarked {
    /// The head that they are the files of, and the commit it is compared with: the ones of the last `files-changed`.
    pub head: String,
    pub base: String,
    /// As the files say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<Timestamp>,
    #[serde(flatten)]
    pub marks: FileMarks,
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
    /// Every change of that stack that review knows, itself among them, from the trunk up. Empty when it is in none.
    /// Its place counts them, unless its forge keeps the stack and counts more.
    #[serde(default)]
    pub stack_changes: Vec<StackedChange>,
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

/// One change of a stack: `{ "branch": "feature/one", "pull_request": { "number": 1, … } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackedChange {
    pub branch: String,
    /// `null` for a branch that no forge knows a pull request of.
    pub pull_request: Option<StackedPullRequest>,
}

/// What a stack says of a pull request in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackedPullRequest {
    pub number: u64,
    pub title: String,
    pub draft: bool,
    /// `null` when its forge did not say them.
    pub checks: Option<Checks>,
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
    /// How the forge's part of its content stands now: its description, its checks and its timeline.
    ContentChanged(Box<ContentNow>),
    /// How the commits and the files of the change stand now: the files at its head, each with its patch,
    /// or that its commits are on their way, or not there, and why.
    FilesChanged(ChangeFiles),
    /// How I stand now with the files that the stream said last: what is new in them was worked out, or I set a mark or took
    /// one back.
    FilesMarked(FilesMarked),
    /// What the heads of the change are now, and how I stand with it, beside them and not among them.
    HeadsChanged(HeadsNow),
    /// What I wrote on the code of the change, with where each thread is now.
    ThreadsChanged { threads: Threads },
    /// The change is not known any more: no checkout has its branch, and no forge an open pull request of it.
    /// Nothing comes after it until it is known again, and then each part comes whole.
    Left,
}

impl ChangeContent {
    /// Takes in what one part is now. A change that left holds nothing any more.
    pub fn apply(&mut self, change: ContentChange) {
        match change {
            ContentChange::PullRequestChanged(summary) => self.summary = *summary,
            ContentChange::ContentChanged(now) => self.content.apply(*now),
            ContentChange::FilesChanged(files) => self.files = files,
            ContentChange::FilesMarked(FilesMarked {
                head,
                base,
                fetched_at,
                marks,
            }) => {
                if let ChangeFiles::Ready(files) = &mut self.files
                    && (&files.head, &files.base) == (&head, &base)
                {
                    files.fetched_at = fetched_at;
                    files.marks = marks;
                }
            }
            ContentChange::HeadsChanged(HeadsNow {
                heads,
                state,
                last_verdict,
            }) => {
                self.heads = heads;
                self.state = state;
                self.last_verdict = last_verdict;
            }
            ContentChange::ThreadsChanged { threads } => self.threads = threads,
            ContentChange::Left => *self = Self::default(),
        }
    }
}
