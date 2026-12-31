//! The pull requests and the issues that a workspace may start from, as their forge has them.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use chrono::{DateTime, Utc};
use komrade_kernel::{BranchName, ItemNumber, Repository};

/// Which forges are asked for a number, or for words of a title.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AskForge {
    /// None: only what is known already counts.
    Known,
    /// Those that are switched on.
    #[default]
    IfOn,
    /// Also those that I switched off, because I said so for this one question. They stay off.
    Once,
}

/// What the forges have under a number, or under words of a title.
pub trait ForgeItems: Send + Sync {
    /// What has `number` in each of `repositories`. Each forge is asked once at most, and one that is switched off
    /// only when `ask` says so.
    ///
    /// Somebody waits with a dialog open, so this answers within seconds, or with why it does not know.
    fn look_up(
        &self,
        number: ItemNumber,
        repositories: &BTreeSet<Repository>,
        ask: AskForge,
    ) -> impl Future<Output = BTreeMap<Repository, LookedUp>> + Send;

    /// The open pull requests and issues of `repositories` whose titles have every one of `words`: those that are known,
    /// and those that the forges find. Each forge is asked once at most, as `ask` says.
    ///
    /// It answers within seconds too, with what is known when a forge does not.
    fn titles(
        &self,
        words: &TitleWords,
        repositories: &BTreeSet<Repository>,
        ask: AskForge,
    ) -> impl Future<Output = FoundTitles> + Send;
}

/// Words that a title has, each somewhere in it, in any order and in any case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleWords(Vec<String>);

impl TitleWords {
    /// Fewer characters than this are in nearly every title.
    const LEAST: usize = 3;

    /// The words of `text`, or `None` when that is too short to look for.
    pub fn of(text: &str) -> Option<Self> {
        (text.trim().chars().count() >= Self::LEAST).then(|| Self(words_of(text)))
    }

    pub(crate) fn are_in(&self, title: &str) -> bool {
        has_every(title, &self.0)
    }

    /// Whether every title that has these has `others` too.
    ///
    /// A forge finds whole words alone, so a longer word than another says nothing of what it finds for that one.
    pub(crate) fn include(&self, others: &Self) -> bool {
        others.0.iter().all(|word| self.0.contains(word))
    }
}

impl fmt::Display for TitleWords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join(" "))
    }
}

pub(crate) fn words_of(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_lowercase).collect()
}

/// Whether `text` has every one of `words`, which are in lower case. No words are in nothing.
pub(crate) fn has_every(text: &str, words: &[String]) -> bool {
    let text = text.to_lowercase();
    !words.is_empty() && words.iter().all(|word| text.contains(word.as_str()))
}

/// How much of what the forges have open under some words was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// All of it.
    Everything,
    /// What changed last, and there is more.
    Newest,
}

/// The open pull requests and issues whose titles have some words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundTitles {
    /// The best first.
    pub items: Vec<ForgeItem>,
    /// `None` when not every forge was asked and answered: there may be others.
    pub extent: Option<Extent>,
}

/// A pull request or an issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeItem {
    pub repository: Repository,
    pub number: ItemNumber,
    pub title: String,
    /// The login of whoever opened it.
    pub author: String,
    pub kind: ItemKind,
    /// When its forge said so last, when that gave no answer now. None for what it says now.
    pub as_of: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemKind {
    Issue {
        state: IssueState,
    },
    PullRequest {
        state: PullRequestState,
        /// The branch it comes from.
        branch: BranchName,
        /// The branch it merges into.
        base: BranchName,
        /// Whether its branch is in another repository.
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

/// What is known of a number in one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookedUp {
    Found(ForgeItem),
    /// No pull request and no issue there has it.
    Nothing,
    /// It is not known: `reason` says why.
    NotAnswered {
        reason: String,
    },
    /// Its forge answered, and shows no such repository to my account.
    NotShown,
    /// It is not known, because I switched its forge off.
    SwitchedOff,
    /// Komrade knows no forge of the repository.
    NoForge,
}
