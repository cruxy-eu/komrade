//! What a forge says of one pull request in full: the forge's part of the content of a change.
//!
//! All of it is what the forge says. It holds no commit and no patch of a clone.

use std::sync::Arc;

use crate::contracts::ContentError;
use crate::item::ItemText;
use crate::pull_request::PullRequestId;
use crate::vocabulary::{CommitId, Timestamp};

/// What a forge says of a pull request, as it had it at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeContent {
    /// The head that the forge had then, which the checks are of. The change may be at another one by now.
    pub head_commit: CommitId,
    pub opened: Opened,
    pub description: LongText,
    pub checks: ForgeChecks,
    pub timeline: Timeline,
}

/// That a pull request was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// Who did it, as the forge calls them. None when it does not say.
    pub by: Option<String>,
    pub at: Timestamp,
}

/// Something that somebody wrote on a forge, as much of it as review holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LongText {
    pub text: ItemText,
    pub shown: Shown,
}

/// How much of a text is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Whole,
    /// Its beginning. The page on its forge has all of it.
    Cut,
}

impl LongText {
    /// All of `text`.
    pub fn whole(text: impl Into<String>) -> Self {
        Self {
            text: ItemText::new(text),
            shown: Shown::Whole,
        }
    }

    /// The same with `bytes` at most, or a few less where that is in the middle of a character.
    fn up_to(self, bytes: usize) -> Self {
        let mut text = self.text.into_string();
        let shown = match text.len() > bytes {
            true => {
                text.truncate(text.floor_char_boundary(bytes));
                Shown::Cut
            }
            false => self.shown,
        };
        Self {
            text: ItemText::new(text),
            shown,
        }
    }
}

/// How many bytes review holds of each text that a forge has, so that a change stays small enough for one message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextLimits {
    pub description: usize,
    /// Of one entry of the timeline.
    pub entry: usize,
}

impl Default for TextLimits {
    fn default() -> Self {
        Self {
            description: 64 * 1024,
            entry: 16 * 1024,
        }
    }
}

impl ForgeContent {
    /// The same with no text that is longer than `limits` say.
    pub(crate) fn up_to(self, limits: TextLimits) -> Self {
        let entries = self.timeline.entries.into_iter();
        Self {
            description: self.description.up_to(limits.description),
            timeline: Timeline {
                entries: entries.map(|it| it.up_to(limits.entry)).collect(),
                ..self.timeline
            },
            ..self
        }
    }
}

/// The checks of the head of a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgeChecks {
    /// None when it has no check at all.
    Known {
        checks: Vec<ForgeCheck>,
        /// How many it has besides, which the forge did not name or that I may not read.
        left_out: u32,
    },
    /// The forge did not say them, which is not that there are none.
    NotSaid,
}

/// One check of a commit, as its last run stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeCheck {
    pub name: String,
    pub state: CheckState,
    /// Its page, when it has one.
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
/// The order is the forge's and not the one of the times: a commit can carry the time that it was made, and be pushed later.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Timeline {
    pub entries: Vec<TimelineEntry>,
    /// How many there are besides: older ones, and those that I may not read.
    pub left_out: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineEntry {
    /// Who did it, as the forge calls them. None when it does not say.
    pub by: Option<String>,
    pub at: Timestamp,
    pub what: Happened,
}

impl TimelineEntry {
    fn up_to(self, bytes: usize) -> Self {
        let what = match self.what {
            Happened::Commit { commit, title } => Happened::Commit {
                commit,
                title: title.up_to(bytes),
            },
            Happened::Comment { text, url } => Happened::Comment {
                text: text.up_to(bytes),
                url,
            },
            Happened::Review {
                verdict,
                text,
                comments,
                url,
            } => Happened::Review {
                verdict,
                text: text.up_to(bytes),
                comments,
                url,
            },
            other @ (Happened::Push { .. } | Happened::Merge { .. }) => other,
        };
        Self { what, ..self }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Happened {
    /// Commits were pushed.
    Push {
        /// The head after it, when the forge says it.
        head: Option<CommitId>,
        how: Pushed,
    },
    /// A commit that is in the pull request, from a forge that does not say when it was pushed. It was made then.
    Commit {
        commit: CommitId,
        title: LongText,
    },
    Comment {
        text: LongText,
        url: String,
    },
    /// A review that somebody wrote on the forge.
    Review {
        verdict: ForgeVerdict,
        text: LongText,
        /// How many comments on lines it has.
        comments: u32,
        url: String,
    },
    Merge {
        /// The commit that merged it, when the forge says it.
        commit: Option<CommitId>,
    },
}

/// What a push did to the branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    /// It added commits to what was there.
    Added,
    /// It took the place of what was there.
    Replaced,
}

/// What a review on a forge says of a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForgeVerdict {
    Commented,
    Approved,
    RequestedChanges,
    /// It said something else before, and does not count any more.
    Dismissed,
}

/// What a forge last said of one pull request in full, with when it did.
///
/// It is an aggregate root, named by the pull request, and [`KnownContentStore`](crate::KnownContentStore) keeps it whole.
#[ddd::aggregate]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownContent {
    pull_request: PullRequestId,
    at: Timestamp,
    content: ForgeContent,
}

impl KnownContent {
    /// What the forge of `pull_request` said of it when it was read, `at` that moment: also a root as it was kept.
    pub fn new(pull_request: PullRequestId, at: Timestamp, content: ForgeContent) -> Self {
        Self {
            pull_request,
            at,
            content,
        }
    }

    /// The forge says `content` when it is read again at `now`, and this says whether that is what it said before.
    ///
    /// The moment is `now` also when that is earlier: a clock that was ahead was put right since, and by the moment of
    /// before this would count as the newest of all until then.
    pub fn read_again(self: &mut Arc<Self>, content: ForgeContent, now: Timestamp) -> LastSaid {
        if self.content == content {
            Arc::make_mut(self).at = now;
            return LastSaid::AsBefore;
        }
        // Whoever follows the change holds the one of before, and changing that would copy all of it first.
        *self = Arc::new(Self::new(self.pull_request.clone(), now, content));
        LastSaid::Another
    }

    pub fn pull_request(&self) -> &PullRequestId {
        &self.pull_request
    }

    /// When it was read.
    pub fn at(&self) -> Timestamp {
        self.at
    }

    pub fn content(&self) -> &ForgeContent {
        &self.content
    }
}

/// That a store keeps what a forge said of a pull request, and when that was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptContent {
    pub pull_request: PullRequestId,
    pub at: Timestamp,
}

/// How the forge's part of the content of a pull request stands. What the forge last said stays until it says more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentNow {
    /// It is on its way.
    Reading {
        known: Option<Arc<KnownContent>>,
    },
    Read(Arc<KnownContent>),
    /// The forge did not say it when it was last to be read.
    NotRead {
        error: ContentError,
        known: Option<Arc<KnownContent>>,
    },
}

impl ContentNow {
    /// What the forge said last.
    pub fn known(&self) -> Option<&KnownContent> {
        match self {
            Self::Reading { known } | Self::NotRead { known, .. } => known.as_deref(),
            Self::Read(known) => Some(known),
        }
    }
}

/// Whether what a forge said last is what it said before, or what a follower holds already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastSaid {
    /// The forge said the same as before, or it is what the follower was told.
    AsBefore,
    Another,
}

impl LastSaid {
    /// What `now` says to a follower that was told `was`.
    pub(crate) fn between<'a>(was: Option<&'a ContentNow>, now: Option<&'a ContentNow>) -> Self {
        let known = |it: Option<&'a ContentNow>| it.and_then(ContentNow::known);
        let said = |it: &'a KnownContent| (&it.pull_request, &it.content);
        match known(was).map(said) == known(now).map(said) {
            true => Self::AsBefore,
            false => Self::Another,
        }
    }
}
