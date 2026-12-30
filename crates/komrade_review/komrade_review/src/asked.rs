//! What a forge was asked, and what that took.

use chrono::TimeDelta;
use komrade_kernel::{ItemNumber, Repository};

use crate::vocabulary::{ForgeHost, Timestamp};

/// One question that a feed asked its forge, once the forge answered or did not.
///
/// One that never left this machine is not said, as when nobody is signed in or there is no connection.
///
/// It holds nothing that somebody wrote: no title, no word that I search with, and none of what the forge said when it
/// refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeAsked {
    pub host: ForgeHost,
    pub question: ForgeQuestion,
    pub because: AskedBecause,
    /// How long the one who asked waited.
    pub took: TimeDelta,
    pub outcome: AskOutcome,
}

/// What a question was about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgeQuestion {
    /// The open pull requests that concern me: one page of them.
    PullRequests,
    /// What was merged from some branches.
    Merges { branches: usize },
    /// What has a number in some repositories.
    Number {
        number: ItemNumber,
        repositories: usize,
    },
    /// Which open titles in some repositories have some words.
    Titles { repositories: usize },
    /// The text of what has a number.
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

/// What made a feed ask, as far as the feed knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedBecause {
    /// The feed was told to work after a rest. Somebody began to look, or the daemon was started and keeps review
    /// current with nobody looking: the feed hears no difference.
    BeganToWork,
    /// Somebody began to look at a pull request on a review screen.
    PullRequestLookedAt,
    /// The feed was told to ask now: a refresh, the daemon's own round, or somebody who began to look while the feed
    /// worked already.
    ToldToAsk,
    /// Checkouts have branches that the forge was not asked about yet, while the feed works.
    BranchesJoined,
    /// Somebody waits for this answer.
    SomebodyWaits,
}

/// How a question ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskOutcome {
    /// The points are `None` when the forge does not say what the question cost.
    Answered {
        points: Option<Points>,
    },
    /// The forge did not take my login.
    NotSignedIn,
    MustWait {
        until: Timestamp,
    },
    /// The forge gave no answer, or one that is of no use, which may have cost points all the same.
    Unreachable {
        points: Option<Points>,
    },
}

/// What a question cost of the points that a forge gives me, and how many are left until they are given anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Points {
    pub cost: u32,
    pub remaining: u32,
    pub limit: u32,
    pub resets_at: Timestamp,
}
