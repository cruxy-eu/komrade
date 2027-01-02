//! One entry: what happened, to what, and who did it.

use std::fmt;
use std::num::NonZeroU64;

use komrade_kernel::{
    Address, BranchName, CommitId, ForgeHost, ItemNumber, MessageId, Repository, SafehouseId,
    SessionAddress, SessionId, WorkspaceAddress,
};

use crate::Timestamp;

/// One thing that happened. It never changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub number: EntryNumber,
    /// When the daemon heard of it, by its own clock. The number says the order, because a clock can be set back.
    pub at: Timestamp,
    pub happened: Happened,
}

/// The number of a finished review among those of its change, from 1: what review calls its ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewNumber(pub u32);

/// The place of an entry in its journal: one more than that of the entry before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryNumber(NonZeroU64);

impl EntryNumber {
    pub const FIRST: Self = Self(NonZeroU64::MIN);

    pub const fn new(number: NonZeroU64) -> Self {
        Self(number)
    }

    pub const fn get(self) -> NonZeroU64 {
        self.0
    }

    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

impl fmt::Display for EntryNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What happened, as the host says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Happened {
    /// `None` when it is not known who did it.
    pub actor: Option<Actor>,
    /// `None` when it happened to nothing that has a name.
    pub subject: Option<Subject>,
    pub kind: Kind,
}

/// Who did it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    Me,
    /// The daemon did it by itself.
    Daemon,
    Session {
        address: SessionAddress,
    },
}

/// What it happened to.
#[derive(Debug, Clone, PartialEq, Eq)]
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
        /// `None` for a session in no workspace.
        address: Option<SessionAddress>,
    },
    Message {
        id: MessageId,
        /// `None` when whoever says what happened does not say which safehouse the message is in.
        safehouse: Option<SafehouseId>,
    },
}

/// What happened, with what there is to say of it.
#[derive(Debug, Clone, PartialEq, Eq)]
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
        review: ReviewNumber,
        verdict: Verdict,
    },
    PullRequestChanged {
        number: ItemNumber,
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
        of: MessageKind,
        replies_to: RepliesTo,
    },
    MessageHandedOver {
        to: Address,
    },
    /// The daemon started. What happened between the entry before this one and it has no entry.
    DaemonStarted {
        /// When the entry before was. `None` when there is none, or it cannot be read.
        last_entry_at: Option<Timestamp>,
    },
    /// The host did not hear of so many events, which have no entry.
    EventsMissed {
        events: u64,
    },
}

/// What tells a reader the two sorts of kinds apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Something that someone did, or that became of something.
    Fact,
    /// Komrade's own chatter.
    Traffic,
}

impl Kind {
    pub fn class(&self) -> Class {
        match self {
            Self::ForgeAsked { .. } | Self::MessageHandedOver { .. } => Class::Traffic,
            Self::ChangeAppeared
            | Self::ChangeMoved { .. }
            | Self::ChangeLeft
            | Self::VerdictGiven { .. }
            | Self::PullRequestChanged { .. }
            | Self::WorkspacePlaced
            | Self::WorkspaceAdopted
            | Self::WorkspaceArchived
            | Self::WorkspaceRemoved
            | Self::WorkspaceWithdrawn
            | Self::SessionStarted
            | Self::SessionEnded
            | Self::MainSessionNamed
            | Self::SessionStatusChanged { .. }
            | Self::MessageSent { .. }
            | Self::DaemonStarted { .. }
            | Self::EventsMissed { .. } => Class::Fact,
        }
    }
}

/// What the agent of a session does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    /// There is none, or it did not say what it does.
    NoStatus,
    Idle,
    Working,
    Done,
    Failed,
    /// It cannot go on without me. `None` when nothing says what for.
    Blocked {
        on: Option<WaitsFor>,
    },
}

/// What a blocked agent waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitsFor {
    Permission,
    /// My answer to a question.
    Question,
    Login,
}

/// What a forge was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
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
}

/// Why a forge was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}

/// How a question to a forge ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskOutcome {
    Answered {
        /// `None` when the forge does not say what it cost.
        points: Option<Points>,
    },
    NotSignedIn,
    MustWait {
        until: Timestamp,
    },
    /// It gave no answer, or one that is of no use, which may have cost points all the same.
    Unreachable {
        points: Option<Points>,
    },
}

/// What a question cost, and what is left of the budget that the forge counted it in.
///
/// A forge may count me in several at once, so more can be left after a later question than after an earlier one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Points {
    pub cost: u32,
    pub remaining: u32,
    pub limit: u32,
    pub resets_at: Timestamp,
}

/// Which head of a change moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Head {
    /// That of the branch in a clone on this machine.
    Local,
    /// That of its pull request, on the forge.
    Pushed,
}

/// What became of a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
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
}

/// What I decided about a change with a review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// I said something, and decided nothing.
    Comment,
    Approve,
    RequestChanges,
}

/// Which message a message replies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepliesTo {
    Message(MessageId),
    Nothing,
    /// The entry is from before entries said it.
    NotKnown,
}

/// What a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    Note,
    Escalation,
}
