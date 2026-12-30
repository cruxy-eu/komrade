//! What one change is now, for whoever has it open: the live state of a change.

use crate::changes::{StackPlace, StackedChange};
use crate::commits::CommitRange;
use crate::event::ChangeHead;
use crate::files::ChangeFiles;
use crate::forge_content::{ContentNow, LastSaid};
use crate::marks::{FileMarks, ReadState, SinceVerdict};
use crate::pull_request::PullRequestSummary;
use crate::review_log::{LastVerdict, ReplyWaits, Sits, Stands, Thread};
use crate::source::Source;
use crate::vocabulary::{BranchName, CommitId, Timestamp};

/// Everything review holds of one change that it knows: its live state.
///
/// It is worked out from what review holds, so it is the same whoever asks and whenever.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangeContent {
    pub summary: ChangeSummary,
    /// What the forge says of its pull request in full. None when it has none.
    pub on_forge: Option<ContentNow>,
    /// The heads of the change: the commit that each place it is at says.
    pub heads: ChangeHeads,
    /// How I stand with the change, for the head that its follower counts.
    /// `None` when the change has no head to read.
    pub state: Option<ReadState>,
    /// My last verdict on it, for that head.
    pub last_verdict: Option<VerdictNow>,
    /// Its commits and its files, or why they are not there.
    pub files: ChangeFiles,
    /// When its local head was fetched, while the files are the ones of that head and its base was read with it. Nothing says
    /// that a pushed head is as of a moment: its forge does, in the summary.
    pub fetched_at: Option<Timestamp>,
    /// How I stand with those files. While they are not there, it says nothing of them.
    pub marks: FileMarks,
    pub threads: ChangeThreads,
}

/// My last verdict on a change, with what came after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerdictNow {
    pub last: LastVerdict,
    pub since: SinceVerdict,
}

/// What I wrote on the code of a change.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ChangeThreads {
    /// It is read where it is kept once review holds the files of the change.
    #[default]
    Loading,
    /// By the number of each.
    Ready(Vec<ThreadNow>),
    /// It could not be read. It is kept all the same.
    NotRead,
}

/// A thread, with how it stands and where it is in the files that the change has now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadNow {
    pub thread: Thread,
    pub stands: Stands,
    /// None without a reply of mine that was not sent.
    pub reply_waits: Option<ReplyWaits>,
    /// None while its file is not read.
    pub sits: Option<Sits>,
}

/// What review knows of a change beside its commits and its files: its base, the pull request of its branch,
/// its place in its stack, and how current the forge of its repository is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangeSummary {
    /// The branch it is compared with: the base of its pull request, and what a checkout says of it otherwise.
    pub base: Option<BranchName>,
    /// What its forge last delivered of its pull request. `None` when no forge delivered one for its branch.
    pub pull_request: Option<PullRequestSummary>,
    /// The place of its branch in its stack. A branch that is in no stack has none.
    pub stack: Option<StackPlace>,
    /// Every change of that stack that review knows, itself among them, from the trunk up.
    pub stack_changes: Vec<StackedChange>,
    /// The forge of its repository, with how current what it said is. `None` when its host has no forge.
    pub forge: Option<Source>,
}

/// What became of a change that someone follows: one part of its live state, whole, or that it left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeUpdate {
    /// What review knows of it now. It is by far the largest of them, so it is kept apart.
    Summary(Box<ChangeSummary>),
    /// How the forge's part of its content stands now, and whether its follower holds already what the forge said last.
    /// None when it has no pull request.
    OnForge {
        now: Option<ContentNow>,
        last: LastSaid,
    },
    /// What its heads are now, and how I stand with it for the head that its follower counts.
    Heads {
        heads: ChangeHeads,
        state: Option<ReadState>,
        last_verdict: Option<VerdictNow>,
    },
    /// How its commits and its files stand now, and how I stand with them.
    Files {
        files: ChangeFiles,
        fetched_at: Option<Timestamp>,
        marks: FileMarks,
    },
    /// How I stand now with the files of `at`, which are the ones that its follower was told, and when they were fetched.
    FilesMarked {
        at: CommitRange,
        fetched_at: Option<Timestamp>,
        marks: FileMarks,
    },
    /// What I wrote on its code, with where each thread is now.
    Threads(ChangeThreads),
    /// The change is no longer known: no checkout has its branch, and no forge an open pull request of it.
    Left,
}

/// One head of a change: the commit it is at, and since when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadAt {
    pub commit: CommitId,
    /// When it moved there: the date of the commit for a local head, and what the forge says for a pushed one.
    pub at: Timestamp,
}

/// The heads of a change: a local one, a pushed one, or both.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangeHeads {
    /// The commit that a checkout on this machine has the branch at.
    pub local: Option<HeadAt>,
    /// The head commit of its pull request, as its forge has it.
    pub pushed: Option<HeadAt>,
}

impl ChangeHeads {
    /// The head of that kind, when the change has one.
    pub fn get(&self, head: ChangeHead) -> Option<&HeadAt> {
        match head {
            ChangeHead::Local => self.local.as_ref(),
            ChangeHead::Pushed => self.pushed.as_ref(),
        }
    }

    /// Which head is shown, and counts as unread, for who follows with `unread`: that one, or the other one when the
    /// change has only that. `None` when it has neither.
    pub fn shown(&self, unread: ChangeHead) -> Option<ChangeHead> {
        let mut heads = [unread, unread.other()].into_iter();
        heads.find(|head| self.get(*head).is_some())
    }

    /// The commit of the head that is [shown](Self::shown).
    pub fn counted(&self, unread: ChangeHead) -> Option<&HeadAt> {
        self.get(self.shown(unread)?)
    }
}
