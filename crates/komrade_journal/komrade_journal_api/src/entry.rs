//! One entry, as it travels.

use std::num::NonZeroU64;

use komrade_kernel::{
    Address, BranchName, CommitId, ForgeHost, ItemNumber, MessageId, Repository, SafehouseId,
    SessionAddress, SessionId, WorkspaceAddress,
};
use serde::{Deserialize, Serialize};

use crate::Timestamp;

/// One thing that happened. Its kind and the keys of that kind stand directly on it.
///
/// `{ "number": 816, "at": "2026-12-28T13:59:12Z", "subject": { … }, "class": "fact", "kind": "change-moved", "head": "local", … }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// One more than that of the entry before it. It means something only next to the ID of its journal.
    pub number: NonZeroU64,
    /// When the daemon heard of it, by its own clock.
    pub at: Timestamp,
    /// Missing when it is not known who did it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<Actor>,
    /// Missing when it happened to nothing that has a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<Subject>,
    /// What the daemon says of its kind, so that a reader also knows it of a kind that it does not know.
    pub class: Class,
    #[serde(flatten)]
    pub kind: Kind,
}

/// What tells a reader the two sorts of entries apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Class {
    /// Something that someone did, or that became of something.
    Fact,
    /// Komrade's own chatter.
    Traffic,
    #[serde(other)]
    Unknown,
}

/// Who did it.
///
/// `{ "who": "session", "address": "claude@kp/api" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "who", rename_all = "kebab-case")]
pub enum Actor {
    Me,
    /// The daemon did it by itself.
    Daemon,
    Session {
        address: SessionAddress,
    },
    #[serde(other)]
    Unknown,
}

/// What it happened to.
///
/// `{ "is": "change", "repository": "github.com/acme/widgets", "branch": "feat/sign-in" }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum Subject {
    Forge {
        host: ForgeHost,
    },
    Change {
        repository: Repository,
        branch: BranchName,
    },
    Workspace {
        address: WorkspaceAddress,
    },
    Session {
        id: SessionId,
        /// Missing for a session in no workspace.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<SessionAddress>,
    },
    Message {
        id: MessageId,
        /// Missing when it is not known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        safehouse: Option<SafehouseId>,
    },
    #[serde(other)]
    Unknown,
}

/// What happened, with what there is to say of it.
///
/// `{ "kind": "session-status-changed", "from": { "is": "working" }, "to": { "is": "done" }, "became_at": "…" }`
///
/// Its keys stand next to those of its [`Entry`], so none has the name of one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Kind {
    ForgeAsked {
        question: ForgeQuestion,
        because: AskedBecause,
        took_ms: u64,
        outcome: AskOutcome,
    },
    ChangeAppeared,
    ChangeMoved {
        head: Head,
        from: CommitId,
        to: CommitId,
    },
    ChangeLeft,
    /// I finished a review of the change.
    VerdictGiven {
        /// Its number among those of the change, from 1, which `review-as-text` takes.
        review: u32,
        verdict: Verdict,
    },
    PullRequestChanged {
        pull_request: ItemNumber,
        became: PullRequestBecame,
    },
    WorkspacePlaced,
    WorkspaceAdopted,
    WorkspaceArchived,
    WorkspaceRemoved,
    /// Its worktrees were not made, so it is as if it never was.
    WorkspaceWithdrawn,
    SessionStarted,
    SessionEnded,
    /// I named it the main session of its workspace.
    MainSessionNamed,
    /// Its agent is blocked, done, failed or gone. That it works or is idle is no entry.
    SessionStatusChanged {
        from: AgentStatus,
        to: AgentStatus,
        /// When, as the agent said it, which the daemon may hear later. Of one that went without a word it is when the
        /// daemon saw that.
        became_at: Timestamp,
    },
    MessageSent {
        to: Address,
        #[serde(rename = "type")]
        of: MessageKind,
        /// Missing when it is not known, as of a message from before entries said it.
        #[serde(default, skip_serializing_if = "RepliesTo::is_unknown")]
        replies_to: RepliesTo,
    },
    MessageHandedOver {
        to: Address,
    },
    /// The daemon started. What happened between the entry before this one and it has no entry.
    DaemonStarted {
        /// When the entry before was. Missing when there is none, or it cannot be read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_entry_at: Option<Timestamp>,
    },
    /// The daemon did not hear of so many events, which have no entry.
    EventsMissed {
        events: u64,
    },
    #[serde(other)]
    Unknown,
}

/// Which message a message replies to.
///
/// `{ "is": "message", "id": "msg-7f3a9c-812" }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum RepliesTo {
    Message {
        id: MessageId,
    },
    Nothing,
    #[default]
    #[serde(other)]
    Unknown,
}

impl RepliesTo {
    fn is_unknown(&self) -> bool {
        match self {
            Self::Unknown => true,
            Self::Message { .. } | Self::Nothing => false,
        }
    }
}

/// What the agent of a session does.
///
/// `{ "is": "blocked", "on": "permission" }`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum AgentStatus {
    /// There is none, or it did not say what it does.
    #[serde(rename = "none")]
    NoStatus,
    Idle,
    Working,
    Done,
    Failed,
    /// It cannot go on without me.
    Blocked {
        /// Missing when nothing says it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<WaitsFor>,
    },
    #[serde(other)]
    Unknown,
}

/// What a blocked agent waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WaitsFor {
    Permission,
    /// My answer to a question.
    Question,
    Login,
    #[serde(other)]
    Unknown,
}

/// What a forge was asked.
///
/// `{ "about": "merges", "branches": 23 }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "about", rename_all = "kebab-case")]
pub enum ForgeQuestion {
    /// The open pull requests that concern me.
    PullRequests,
    /// What was merged from so many branches.
    Merges { branches: usize },
    /// What has a number, in so many repositories.
    Number {
        number: ItemNumber,
        repositories: usize,
    },
    /// What has some words in its title, in so many repositories. The words are not said.
    Titles { repositories: usize },
    /// The text of one pull request or issue.
    Text {
        number: ItemNumber,
        repository: Repository,
    },
    /// What one pull request says in full: its description, its checks and its timeline.
    Content {
        number: ItemNumber,
        repository: Repository,
    },
    #[serde(other)]
    Unknown,
}

/// Why a forge was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AskedBecause {
    /// The feed was told to work after a rest: somebody began to look, or the daemon keeps review current by itself.
    BeganToWork,
    /// Somebody opened a pull request to look at it.
    PullRequestLookedAt,
    /// The feed was told to ask now: a refresh, the daemon's own round, or somebody who began to look while it worked.
    ToldToAsk,
    /// Checkouts have branches that the forge was not asked about yet.
    BranchesJoined,
    /// Somebody waits for this answer.
    SomebodyWaits,
    #[serde(other)]
    Unknown,
}

/// How a question to a forge ended.
///
/// `{ "is": "must-wait", "until": "2026-12-28T14:00:00Z" }`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum AskOutcome {
    Answered {
        /// Missing when the forge does not say what it cost.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        points: Option<Points>,
    },
    NotSignedIn,
    MustWait {
        until: Timestamp,
    },
    /// It gave no answer, or one that is of no use, which may have cost points all the same.
    Unreachable {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        points: Option<Points>,
    },
    #[serde(other)]
    Unknown,
}

/// What a question cost, and what is left of the budget that the forge counted it in.
///
/// A forge may count me in several at once, so more can be left after a later question than after an earlier one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Points {
    pub cost: u32,
    pub remaining: u32,
    pub limit: u32,
    pub resets_at: Timestamp,
}

/// Which head of a change moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Head {
    /// That of the branch in a clone on the machine of the daemon.
    Local,
    /// That of its pull request, on the forge.
    Pushed,
    #[serde(other)]
    Unknown,
}

/// What became of a pull request.
///
/// `{ "is": "checks-ended", "passed": 12, "failed": 2, "running": 0 }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum PullRequestBecame {
    /// It is open and concerns me, which was not so before.
    Came,
    /// It is not open any more, or concerns me no more.
    Went,
    Merged {
        head: CommitId,
        /// When, as the forge says it.
        at: Timestamp,
    },
    /// Every check of its head ended, or one failed.
    ChecksEnded {
        passed: u32,
        failed: u32,
        running: u32,
    },
    #[serde(other)]
    Unknown,
}

/// What I decided about a change with a review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// I said something, and decided nothing.
    Comment,
    Approve,
    RequestChanges,
    #[serde(other)]
    Unknown,
}

/// What a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MessageKind {
    Note,
    Escalation,
    #[serde(other)]
    Unknown,
}
