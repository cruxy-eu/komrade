//! A pull request or an issue that somebody names by its number, or by words of its title: review looks it up on its
//! forge, and keeps nothing of it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use komrade_kernel::{ItemNumber, Repository};

use crate::contracts::FeedError;
use crate::pull_request::PullRequestSummary;
use crate::vocabulary::{BranchName, ForgeHost, Timestamp};

/// A pull request or an issue, as its forge has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeItem {
    pub repository: Repository,
    pub number: ItemNumber,
    pub title: String,
    /// The login of whoever opened it.
    pub author: String,
    pub kind: ItemKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemKind {
    Issue {
        state: IssueState,
    },
    PullRequest {
        state: PullRequestState,
        /// The branch it comes from.
        head: BranchName,
        /// The branch it merges into.
        base: BranchName,
        /// Whether its head branch is in another repository.
        from_fork: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueState {
    Open,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestState {
    Open,
    /// Open, and not ready for a review.
    Draft,
    Merged,
    Closed,
}

/// What a pull request or an issue says below its title, as it was written on its forge. Review keeps none.
///
/// It may hold what is nobody's business, so its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq)]
pub struct ItemText(String);

impl ItemText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Debug for ItemText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ItemText({} bytes)", self.0.len())
    }
}

/// Why there is no text of a pull request or an issue to read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ItemTextError {
    #[error("`{repository}` is on a host that review has no forge for")]
    NoForge { repository: Repository },
    /// Or I may not read it there.
    #[error("nothing that can be read in `{repository}` has the number {number}")]
    NoItem {
        repository: Repository,
        number: ItemNumber,
    },
    /// The forge gave no answer, or I switched it off.
    #[error("{error}")]
    NotAnswered { error: FeedError },
}

/// Which forges are asked for a number, or for words of a title.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AskForge {
    /// None: the answer is what review knows already.
    Known,
    /// Those that are switched on.
    #[default]
    IfOn,
    /// Also those that are switched off, for this one question. They stay off.
    Once,
}

/// What review knows of a number in one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookedUp {
    /// The forge has it now.
    Item(ForgeItem),
    /// The forge gave no answer, or was not asked, and had it `as_of` then.
    KnownItem { item: ForgeItem, as_of: Timestamp },
    /// No pull request and no issue there has the number.
    Nothing,
    /// The forge gave no answer, or is switched off, and nothing is known of the number.
    NotAnswered { error: FeedError },
    /// The forge answered, and shows no such repository to my account.
    NotShown,
    /// No forge was to be asked ([`AskForge::Known`]), and nothing is known of the number.
    NotAsked,
    /// The repository is on a host that review has no forge for.
    NoForge,
}

/// Words that a title has, each somewhere in it, in any order and in any case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleWords(Vec<String>);

impl TitleWords {
    /// The words of `text`, or `None` when it has none.
    pub fn of(text: &str) -> Option<Self> {
        let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        (!words.is_empty()).then_some(Self(words))
    }

    pub fn as_slice(&self) -> &[String] {
        &self.0
    }

    pub fn are_in(&self, title: &str) -> bool {
        let title = title.to_lowercase();
        self.0.iter().all(|word| title.contains(word.as_str()))
    }
}

/// How much of what a forge has open under some words it named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// All of it.
    Everything,
    /// What changed last, and there is more.
    Newest,
}

/// The open pull requests and issues that a forge finds under some words of their titles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundTitles {
    /// What changed last comes first.
    pub items: Vec<ForgeItem>,
    pub extent: Extent,
}

/// What is known of some words of a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitlesKnown {
    /// Each open pull request and issue whose title has every word. With when its forge said so last, for one whose
    /// forge is switched off or gives no answer.
    pub items: Vec<(ForgeItem, Option<Timestamp>)>,
    /// `None` when not every forge was asked and answered.
    pub extent: Option<Extent>,
}

/// Somebody who waits to hear which titles have some words, until each forge that was asked answered.
#[derive(Debug, Clone)]
pub(crate) struct TitleSearch {
    pub(crate) words: TitleWords,
    pub(crate) repositories: BTreeSet<Repository>,
    pub(crate) waits_for: BTreeSet<ForgeHost>,
    /// The forges that are switched off, or that gave no answer.
    pub(crate) silent: BTreeSet<ForgeHost>,
    pub(crate) items: Vec<ForgeItem>,
    pub(crate) extent: Option<Extent>,
}

/// Somebody who waits to hear what has a number, until each forge that was asked answered.
#[derive(Debug, Clone)]
pub(crate) struct LookUp {
    pub(crate) number: ItemNumber,
    pub(crate) waits_for: BTreeSet<ForgeHost>,
    pub(crate) found: BTreeMap<Repository, LookedUp>,
}

impl ForgeItem {
    /// The open pull request `summary`.
    pub(crate) fn of(number: ItemNumber, summary: &PullRequestSummary) -> Self {
        Self {
            repository: summary.repository.clone(),
            number,
            title: summary.title.clone(),
            author: summary.author.clone(),
            kind: ItemKind::PullRequest {
                state: match summary.draft {
                    true => PullRequestState::Draft,
                    false => PullRequestState::Open,
                },
                head: summary.head.clone(),
                base: summary.base.clone(),
                from_fork: summary.from_fork,
            },
        }
    }
}
