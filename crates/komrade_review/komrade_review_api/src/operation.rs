//! Review as a feature of the control plane, and its operations.

use std::fmt;

use komrade_control_api::{AnyOperation, Feature, Operation};
use komrade_kernel::{ItemNumber, Repository};
use serde::{Deserialize, Serialize};

use crate::{
    AddComment, CanMerge, ChangeComment, DeleteComment, EndSending, FinishReview, ForgeError,
    Inbox, InboxChange, Merge, ReopenThread, ReplyToThread, ResolveThread, RestoreComment,
    ReviewAsText, TakeCommentsToSend,
};

/// Review, as a feature of the control plane: `/api/review/operations` and `/api/review/stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Review;

impl Feature for Review {
    const NAME: &'static str = "review";
    type Operation = ReviewOperation;
    type State = Inbox;
    type Change = InboxChange;
}

/// Every operation of review, as the server reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "kebab-case")]
pub enum ReviewOperation {
    Refresh(Refresh),
    MarkRead(MarkRead),
    MarkUnread(MarkUnread),
    MarkSeen(MarkSeen),
    UnmarkSeen(UnmarkSeen),
    MarkViewed(MarkViewed),
    UnmarkViewed(UnmarkViewed),
    CheckPullRequests(CheckPullRequests),
    ReadItemText(ReadItemText),
    ReadFile(ReadFile),
    CanMerge(CanMerge),
    Merge(Merge),
    AddComment(AddComment),
    ChangeComment(ChangeComment),
    DeleteComment(DeleteComment),
    RestoreComment(RestoreComment),
    #[serde(rename = "reply")]
    ReplyToThread(ReplyToThread),
    ResolveThread(ResolveThread),
    ReopenThread(ReopenThread),
    TakeCommentsToSend(TakeCommentsToSend),
    EndSending(EndSending),
    FinishReview(FinishReview),
    ReviewAsText(ReviewAsText),
}

impl AnyOperation for ReviewOperation {
    const NAMES: &'static [&'static str] = &[
        Refresh::NAME,
        MarkRead::NAME,
        MarkUnread::NAME,
        MarkSeen::NAME,
        UnmarkSeen::NAME,
        MarkViewed::NAME,
        UnmarkViewed::NAME,
        CheckPullRequests::NAME,
        ReadItemText::NAME,
        ReadFile::NAME,
        CanMerge::NAME,
        Merge::NAME,
        AddComment::NAME,
        ChangeComment::NAME,
        DeleteComment::NAME,
        RestoreComment::NAME,
        ReplyToThread::NAME,
        ResolveThread::NAME,
        ReopenThread::NAME,
        TakeCommentsToSend::NAME,
        EndSending::NAME,
        FinishReview::NAME,
        ReviewAsText::NAME,
    ];
}

/// `refresh`: ask the forge of `repository` now.
///
/// A `repository` of `None` asks every forge: `{ "operation": "refresh" }`.
///
/// It answers once review has asked, and not once the forges answered: what they say comes on the live stream.
/// A forge that has to be asked is asked then, and when someone starts to follow review, and at no other moment.
/// Every source of rows reads its rows again first, and states them itself when they changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refresh {
    /// The repository whose forge is asked, or every forge when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<Repository>,
}

impl Operation for Refresh {
    type Feature = Review;
    const NAME: &'static str = "refresh";
    type Answer = ();
    type Error = RefreshError;
}

/// Why review did not refresh.
///
/// With `serde`: `{ "error": "unknown-repository", "repository": "github.com/acme/widgets" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum RefreshError {
    /// Review holds no change of the repository, so it knows no forge to ask for it.
    #[error("review knows no repository `{repository}`")]
    UnknownRepository { repository: Repository },
}

/// `mark-read`: set the read mark of a change to `head`, the head commit that was on the screen.
///
/// `{ "operation": "mark-read", "repository": "github.com/acme/widgets", "branch": "feature/one", "head": "9f86d081…", "moves": "forward" }`
///
/// It answers with [`MarkedRead`]. The read state of the change on the inbox and on the stream of the change follows from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkRead {
    pub repository: Repository,
    pub branch: String,
    pub head: String,
    #[serde(default)]
    pub moves: MarkMoves,
}

/// What came of [`MarkRead`]: `{ "was": "9f86d081…", "is": "60303ae2…" }`. The mark stayed when both are the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkedRead {
    /// The read mark before, or `null`.
    pub was: Option<String>,
    /// Where it is now, which is not the head that was asked for when it stayed. `null` when there is none, and it only
    /// moves [from](MarkMoves::From) one.
    pub is: Option<String>,
}

/// Where a read mark that is there may go. With `serde`: `"forward"`, which it is when nothing is said, or `{ "from": "9f86d081…" }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MarkMoves {
    /// To a head that holds commits past it, and to the one that the change has now when neither is later, as after a
    /// rebase. At any other one it stays where it is.
    #[default]
    Forward,
    /// To any head, but only while it is at this one. An undo says so: whoever read more since keeps that.
    From(String),
}

impl Operation for MarkRead {
    type Feature = Review;
    const NAME: &'static str = "mark-read";
    type Answer = MarkedRead;
    type Error = MarkError;
}

/// `mark-unread`: remove the read mark of a change, so every head of it is unread again.
///
/// It answers with the read mark it removed, or `null`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkUnread {
    pub repository: Repository,
    pub branch: String,
    /// The only commit that the mark is taken away from. Missing when it goes wherever it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

impl Operation for MarkUnread {
    type Feature = Review;
    const NAME: &'static str = "mark-unread";
    type Answer = Option<String>;
    type Error = MarkError;
}

/// Why review set no mark.
///
/// With `serde`: `{ "error": "unknown-change", "repository": "github.com/acme/widgets", "branch": "feature/one" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum MarkError {
    /// Review holds no such change: no checkout has its branch, and no forge an open pull request of it.
    /// Or what names it is no branch or no commit.
    #[error("review knows no change `{branch}` of `{repository}`")]
    UnknownChange {
        repository: Repository,
        branch: String,
    },
}

/// `mark-seen`: set the seen mark of a change to `head`, the one that was on the screen, and to `base`, the commit it was
/// compared with there.
///
/// It answers with the seen mark it replaced, or `null`: sending that one again undoes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkSeen {
    pub repository: Repository,
    pub branch: String,
    pub head: String,
    pub base: String,
}

impl Operation for MarkSeen {
    type Feature = Review;
    const NAME: &'static str = "mark-seen";
    type Answer = Option<SeenMark>;
    type Error = MarkSeenError;
}

/// `unmark-seen`: remove the seen mark of a change, so everything in it is new again.
///
/// It answers with the seen mark it removed, or `null`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnmarkSeen {
    pub repository: Repository,
    pub branch: String,
}

impl Operation for UnmarkSeen {
    type Feature = Review;
    const NAME: &'static str = "unmark-seen";
    type Answer = Option<SeenMark>;
    type Error = MarkError;
}

/// The state of a change that I have seen: `{ "head": "9f86d081…", "base": "4be1c07f…" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenMark {
    pub head: String,
    /// The commit that the head was compared with.
    pub base: String,
}

/// Why review set no seen mark.
///
/// With `serde`: `{ "error": "not-held", "head": "9f86d081…" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum MarkSeenError {
    /// As [`MarkError::UnknownChange`].
    #[error("review knows no change `{branch}` of `{repository}`")]
    UnknownChange {
        repository: Repository,
        branch: String,
    },
    /// Review's clone lacks the head or the commit it was compared with, so nothing could be compared with them later.
    #[error("review does not have the commit `{head}` with what it was compared with")]
    NotHeld { head: String },
    #[error("{reason}")]
    NotRead { reason: String },
}

/// `mark-viewed`: mark the file at `path` of a change as viewed, as it is at `head` compared with `base`, which were on the
/// screen.
///
/// It answers with how I stood with the file before. A file whose patch changes is not viewed any more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkViewed {
    pub repository: Repository,
    pub branch: String,
    pub head: String,
    /// The commit that the head was compared with on the screen.
    pub base: String,
    pub path: String,
}

impl Operation for MarkViewed {
    type Feature = Review;
    const NAME: &'static str = "mark-viewed";
    type Answer = ViewState;
    type Error = MarkViewedError;
}

/// `unmark-viewed`: remove the viewed mark of the file at `path` of a change.
///
/// It answers with how I stood with the file before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnmarkViewed {
    pub repository: Repository,
    pub branch: String,
    pub path: String,
}

impl Operation for UnmarkViewed {
    type Feature = Review;
    const NAME: &'static str = "unmark-viewed";
    type Answer = ViewState;
    type Error = MarkViewedError;
}

/// Whether I viewed a file of a change as it is now: `"viewed"` or `"not-viewed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ViewState {
    Viewed,
    /// I never marked it as viewed, or its patch changed since.
    NotViewed,
}

/// Why review set or removed no viewed mark.
///
/// With `serde`: `{ "error": "another-head", "head": "9f86d081…", "now": "4be1c07f…" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum MarkViewedError {
    /// As [`MarkError::UnknownChange`].
    #[error("review knows no change `{branch}` of `{repository}`")]
    UnknownChange {
        repository: Repository,
        branch: String,
    },
    /// Nobody looks at the change, or its commits cannot be fetched.
    #[error("review does not hold the files of the change now")]
    NoFiles,
    /// It was pushed since it was on the screen, so nobody viewed what it has now.
    #[error("the change is at `{now}` now, and not at `{head}` any more")]
    AnotherHead { head: String, now: String },
    /// The same head is compared with another commit by now, so it is another change.
    #[error("the change is compared with `{now}` now, and not with `{base}` any more")]
    AnotherBase { base: String, now: String },
    #[error("the change has no file `{path}`")]
    NoSuchFile { path: String },
}

/// `check-pull-requests`: ask the forges now how the pull request of each of these branches stands, before something is
/// done that only a merge makes safe.
///
/// `{ "operation": "check-pull-requests", "branches": [{ "repository": "github.com/acme/widgets", "branch": "one" }] }`
///
/// It answers with each branch, in the order it was asked in. A forge that gives no answer within a few seconds is told
/// of with its branches, and the others are answered all the same: it is no error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckPullRequests {
    pub branches: Vec<BranchToCheck>,
}

/// A branch of a repository. Review need not know it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchToCheck {
    pub repository: Repository,
    pub branch: String,
}

impl Operation for CheckPullRequests {
    type Feature = Review;
    const NAME: &'static str = "check-pull-requests";
    type Answer = Vec<CheckedBranch>;
    type Error = CheckPullRequestsError;
}

/// How the pull request of one branch stands:
/// `{ "repository": "github.com/acme/widgets", "branch": "one", "pull_request": { "state": "merged", "number": 7 } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckedBranch {
    pub repository: Repository,
    pub branch: String,
    pub pull_request: CheckedPullRequest,
}

/// The pull request of a branch, as its forge has it now: an open one is before any other, whoever opened it, and else
/// it is the newest one.
///
/// With `serde`, its `state` key names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum CheckedPullRequest {
    /// It was merged, and none is open.
    Merged {
        number: u64,
    },
    Open {
        number: u64,
    },
    /// It was closed and not merged.
    Closed {
        number: u64,
    },
    /// The forge names no pull request of the branch.
    None,
    /// The forge gave no answer now, and why.
    NotAnswered {
        error: ForgeError,
    },
    /// The repository is on a host that the daemon has no forge for.
    NoForge,
}

/// Why review checked no pull request.
///
/// With `serde`: `{ "error": "invalid-branch", "branch": "one two" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum CheckPullRequestsError {
    /// It is no name that git has for a branch.
    #[error("`{branch}` is no name of a branch")]
    InvalidBranch { branch: String },
}

/// `read-item-text`: ask the forge now for the text of a pull request or an issue, for an agent that starts on it.
///
/// `{ "operation": "read-item-text", "repository": "github.com/acme/widgets", "number": 88 }`
///
/// It answers with the text, which review does not keep. The forge has a few seconds, and is not asked while it is
/// switched off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadItemText {
    pub repository: Repository,
    pub number: ItemNumber,
}

impl Operation for ReadItemText {
    type Feature = Review;
    const NAME: &'static str = "read-item-text";
    type Answer = ItemText;
    type Error = ReadItemTextError;
}

/// What a pull request or an issue says below its title, as others may have written it on its forge: empty when it says
/// nothing. With `serde` it is that text.
///
/// It may hold what is nobody's business, so its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemText(String);

impl ItemText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ItemText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ItemText({} bytes)", self.0.len())
    }
}

/// Why there is no text to read.
///
/// With `serde`: `{ "error": "not-answered", "reason": "timed out" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ReadItemTextError {
    /// The repository is on a host that the daemon has no forge for.
    #[error("the daemon has no forge for `{repository}`")]
    NoForge { repository: Repository },
    /// Or the login of the daemon may not read it.
    #[error("nothing that komrade can read in `{repository}` has the number {number}")]
    NoItem {
        repository: Repository,
        number: ItemNumber,
    },
    #[error("its forge is switched off")]
    SwitchedOff,
    #[error("{reason}")]
    NotAnswered { reason: String },
}

/// `read-file`: read one file of a change whole, as its head has it.
///
/// `{ "operation": "read-file", "repository": "github.com/acme/widgets", "head": "9f86d081…", "path": "src/lib.rs" }`
///
/// `head` and `path` are those of the [`FilesAtHead`](crate::FilesAtHead) and the [`ChangedFile`](crate::ChangedFile)
/// that are on the screen, so the lines are the ones that its patch has on the new side. A commit never changes: when the
/// branch moved on since, the answer is still the file of that patch. A file that the change does not touch is read
/// too. It reaches no forge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadFile {
    pub repository: Repository,
    pub head: String,
    pub path: String,
}

impl Operation for ReadFile {
    type Feature = Review;
    const NAME: &'static str = "read-file";
    type Answer = FileAtHead;
    type Error = ReadFileError;
}

/// What a head has at the path of a file.
///
/// With `serde`, its `kind` key names it: `{ "kind": "text", "text": "fn main() {}\n" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FileAtHead {
    /// The whole text. A line ends with `\n`, and a `\r` before it is part of the line, as in the patch.
    Text { text: FileText },
    /// It is no text: a NUL is among its first 8000 bytes, by which git tells.
    Binary { bytes: u64 },
    /// It has more than the `most` bytes that a file is read whole with.
    TooLarge { bytes: u64, most: u64 },
    /// A symbolic link, with what it points at as it is written. It is not followed.
    SymbolicLink { target: String },
    /// Another repository, at this commit.
    Submodule { commit: String },
}

/// The text of a file. What is not UTF-8 in it is replaced by `U+FFFD`, as in the patch. With `serde` it is that text.
///
/// Code is nobody's business but its reader's, so its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FileText(String);

impl FileText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Debug for FileText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FileText({} bytes)", self.0.len())
    }
}

/// Why a file was not read.
///
/// With `serde`: `{ "error": "no-such-file", "path": "src/lib.rs" }`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum ReadFileError {
    /// The change deleted it, or moved it: then it is at its new path. Or the path is one of a directory. Or the name of
    /// the file is not UTF-8: the patch then has it with `U+FFFD` in it, which is the name of no file.
    #[error("the commit has no file `{path}`")]
    NoSuchFile { path: String },
    /// Review never fetched it as the head of a change, its clone was deleted since, or it is no commit. Whoever still
    /// shows its patch keeps showing it, and says why there is no more.
    #[error("review does not have the commit `{head}`")]
    NotHeld { head: String },
    #[error("{reason}")]
    NotRead { reason: String },
}
