//! What a forge says of a pull request in full, as the stream of a change carries it.

use serde::{Deserialize, Serialize};

use crate::{Checks, ForgeError, ItemText, Timestamp};

/// The forge's part of the content of a change: how it stands, and what the forge said last, which stays until it says
/// more.
///
/// `{ "state": "reading", "last": null }`
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestContent {
    #[serde(flatten)]
    pub state: ContentState,
    /// `null` when the forge never said it.
    pub last: Option<ReadContent>,
}

/// How the forge's part of a change stands.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum ContentState {
    /// No forge knows a pull request of the change.
    #[default]
    NoPullRequest,
    /// It is on its way.
    Reading,
    /// The forge said it.
    Read,
    /// The forge did not say it when it was last to be read, and `why`. It is asked again when somebody starts to look at
    /// the change, when the forge says that it is another one or delivers again, and on `refresh`.
    NotRead { why: WhyNotRead },
}

/// How the forge's part of a change stands now: what `content-changed` says. What the forge said is in it only when it is
/// another one than the stream said last, so it travels once.
///
/// `{ "state": "read", "last": { "is": "same", "at": "2026-11-28T09:14:05Z" } }`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentNow {
    #[serde(flatten)]
    pub state: ContentState,
    pub last: LastSaid,
}

/// What the forge said last, next to what the stream said of it before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case")]
pub enum LastSaid {
    /// It never said it.
    Nothing,
    /// The same, and it said so at `at`.
    Same {
        at: Timestamp,
    },
    Another(ReadContent),
}

impl PullRequestContent {
    /// Takes in how it stands now.
    pub fn apply(&mut self, now: ContentNow) {
        self.state = now.state;
        match now.last {
            LastSaid::Nothing => self.last = None,
            LastSaid::Same { at } => {
                if let Some(last) = &mut self.last {
                    last.at = at;
                }
            }
            LastSaid::Another(last) => self.last = Some(last),
        }
    }
}

/// Why a forge did not say what a pull request says in full.
///
/// With `serde`: `{ "why": "no-pull-request" }`, `{ "why": "not-answered", "error": "not-signed-in" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "why", rename_all = "kebab-case")]
pub enum WhyNotRead {
    /// Or I may not read it there.
    NoPullRequest,
    NotAnswered(ForgeError),
}

/// What a forge said of a pull request in full.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadContent {
    /// When it was read.
    pub at: Timestamp,
    /// The head that the forge had then, which the checks are of. The change may be at another commit.
    pub head_commit: String,
    pub opened: Opened,
    /// In Markdown, as it was written. Empty when it says nothing.
    pub description: LongText,
    pub checks: HeadChecks,
    pub timeline: Timeline,
}

/// That a pull request was opened: `{ "by": "ada", "at": "…" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    /// Who did it, as the forge calls them. `null` when it does not say.
    pub by: Option<String>,
    pub at: Timestamp,
}

/// Something that somebody wrote on a forge: `{ "text": "It stops.", "shown": "whole" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LongText {
    pub text: ItemText,
    pub shown: Shown,
}

/// How much of a text is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shown {
    Whole,
    /// Its beginning, as it is very long. The page on its forge has all of it: that of the entry, or that of the pull
    /// request.
    Cut,
}

/// The checks of the head of a pull request, by the `state` key.
///
/// Of a check that ran again the last run is here alone. The numbers of a [row](crate::Checks) are the forge's own count,
/// with the older runs in it, so next to these stands what [`counted`](Self::counted) says, and never those.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum HeadChecks {
    /// None when it has no check at all.
    Known {
        checks: Vec<Check>,
        /// How many it has besides, which the forge did not name or that I may not read.
        left_out: u32,
    },
    /// The forge did not say them, which is not that there are none.
    NotSaid,
}

impl HeadChecks {
    /// How many of these passed, failed and still run. None when the forge did not say them.
    pub fn counted(&self) -> Option<Checks> {
        let Self::Known { checks, .. } = self else {
            return None;
        };
        let mut counted = Checks::default();
        for check in checks {
            match check.state {
                CheckState::Passed => counted.passed += 1,
                CheckState::Failed => counted.failed += 1,
                CheckState::Running => counted.running += 1,
            }
        }
        Some(counted)
    }
}

/// One check, as its last run stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
    /// Its page. `null` when it has none.
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckState {
    /// It ended well, or was skipped.
    Passed,
    /// It ended any other way.
    Failed,
    /// It has not ended.
    Running,
}

/// What happened to a pull request, the oldest first.
///
/// The order is the forge's, and not the one of `at`: a commit can carry the time that it was made, and be pushed later.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timeline {
    pub entries: Vec<TimelineEntry>,
    /// How many there are besides: older ones, and those that I may not read.
    pub left_out: u32,
}

/// One thing that happened: `{ "by": "ada", "at": "…", "what": "push", "head": "9f86d081…", "how": "replaced" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineEntry {
    /// Who did it, as the forge calls them. `null` when it does not say.
    pub by: Option<String>,
    pub at: Timestamp,
    #[serde(flatten)]
    pub what: Happened,
}

/// The set is open: something that a client does not know reads as [`Unknown`](Self::Unknown), and the rest stays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "kebab-case")]
pub enum Happened {
    /// Commits were pushed. `head` is the one after it, and `null` when the forge does not say it.
    Push { head: Option<String>, how: Pushed },
    /// A commit that is in the pull request, from a forge that does not say when it was pushed. It was made then.
    Commit { commit: String, title: LongText },
    Comment {
        /// In Markdown, as it was written.
        text: LongText,
        url: String,
    },
    /// A review that somebody wrote on the forge.
    Review {
        verdict: ForgeVerdict,
        /// In Markdown, as it was written. Empty when it says nothing.
        text: LongText,
        /// How many comments on lines it has.
        comments: u32,
        url: String,
    },
    /// `commit` is the one that merged it, and `null` when the forge does not say it.
    Merge { commit: Option<String> },
    #[serde(other)]
    Unknown,
}

/// What a push did to the branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Pushed {
    /// It added commits to what was there.
    Added,
    /// It took the place of what was there.
    Replaced,
}

/// What a review on a forge says of a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ForgeVerdict {
    Commented,
    Approved,
    RequestedChanges,
    /// It said something else before, and does not count any more.
    Dismissed,
}
