//! GitHub's API: its GraphQL one, asked six questions: which open pull requests concern the login, which ones of some
//! branches were merged, what has one number, what its text is, which open titles have some words, and what one pull request says in full.
//!
//! [`GitHubApi`] is the port; [`GitHubClient`] is the real thing: one HTTP client, with the token that `gh` hands out.
//!
//! One query answers the first question whole: the pull requests the login opened and the ones that ask for its review,
//! each whole, with how its checks stand.
//! GitHub's REST API would need a search for each list, which it answers with no `ETag`, and then one request
//! for each pull request and one for the checks of each head.
//!
//! [`GitHubMerges`] is the port of the one thing that is written there, a merge, with the question that comes before it.
//!
//! Each question also asks what it takes of the points of the login, and each [`Answer`] says it.

mod answer;
mod client;
mod content;
mod items;
mod merged;
mod merging;
mod spent;
mod text;
mod titles;

use std::fmt;

use chrono::{DateTime, Utc};

pub use answer::CheckState;
pub use client::{GitHubClient, GitHubClientConfig, GitHubClientError};
pub use content::{
    Check, Happened, HeadChecks, Timeline, TimelineEntry, Verdict, WholePullRequest, WorkflowOf,
};
pub use merging::{
    FailedChecks, FullCommitId, FullCommitIdError, GitHubMerges, HeadChecksAre, Merge, MergeError,
    MergeMethod, MergeStands, Mergeable, ReviewsAre, StopsMerge,
};
pub use spent::{Answer, Budget, Spent};
pub use text::ItemText;

/// GitHub as its login sees it: the questions that review's adapter asks.
///
/// Each answer says what the question took, also one that failed. One about nothing is answered without asking GitHub.
pub trait GitHubApi: Send + Sync {
    /// The pages that `pages` names, of the two lists of open pull requests that concern the login:
    /// the ones it opened, and the ones that ask the login itself for a review, and no team it is in.
    /// Each list has the pull request that changed last first.
    ///
    /// A question for a page without a cursor begins a round, and is asked as the login that `gh` has now.
    fn pull_requests(
        &self,
        pages: &Pages,
    ) -> impl Future<Output = Answer<FoundPullRequests>> + Send;

    /// The pull requests that were merged from each of `branches`, [`BRANCHES_PER_QUESTION`] at most: the newest ten
    /// of each, whoever opened them. A branch of a repository that is not there, or that the login cannot read, is not
    /// in the answer, and the others are.
    fn merged_from(
        &self,
        branches: &[HeadBranch],
    ) -> impl Future<Output = Answer<Vec<MergedBranch>>> + Send;

    /// What has `number` in each of `repositories`, a pull request or an issue, in their order.
    fn items(
        &self,
        number: u64,
        repositories: &[RepositoryName],
    ) -> impl Future<Output = Answer<Vec<NumberIn>>> + Send;

    /// The open pull requests and issues of `repositories` whose titles have every one of `words`, what changed last
    /// first, as whole words. Of more words than GitHub takes the last ones are left out, so a title may lack them. A
    /// repository that is not there, or that the login may not read, has none.
    fn titles(
        &self,
        words: &[String],
        repositories: &[RepositoryName],
    ) -> impl Future<Output = Answer<TitlesPage>> + Send;

    /// The text of the pull request or the issue that has `number` in `repository`, or `None` when nothing that the
    /// login may read has it.
    fn item_text(
        &self,
        number: u64,
        repository: &RepositoryName,
    ) -> impl Future<Output = Answer<Option<ItemText>>> + Send;

    /// What the pull request `number` of `repository` says in full: its description, each check of its head, and its
    /// timeline. `None` when none that the login may read has it.
    fn whole_pull_request(
        &self,
        number: u64,
        repository: &RepositoryName,
    ) -> impl Future<Output = Answer<Option<WholePullRequest>>> + Send;
}

/// What has a number in one repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumberIn {
    Item {
        repository: RepositoryName,
        item: Item,
    },
    /// No pull request and no issue there has it.
    Nothing { repository: RepositoryName },
    /// The repository is not there, or the login may not read it.
    NotReadable { repository: RepositoryName },
}

/// The first page of what GitHub found under some words of a title.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TitlesPage {
    pub titled: Vec<Titled>,
    /// Whether there may be more than these, as when the words cannot be searched for.
    pub has_more: bool,
}

/// One pull request or issue that was found by its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Titled {
    pub repository: RepositoryName,
    pub number: u64,
    pub item: Item,
}

/// A pull request or an issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub title: String,
    /// The login of whoever opened it.
    pub author: String,
    pub state: ItemState,
    pub kind: ItemKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ItemState {
    Open,
    Closed,
    /// Of a pull request alone.
    Merged,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemKind {
    Issue,
    PullRequest {
        draft: bool,
        /// The branch it comes from.
        head: String,
        /// The branch it merges into.
        base: String,
        /// Whether its head branch is in another repository.
        from_fork: bool,
    },
}

/// The most branches that are asked after in one question.
pub const BRANCHES_PER_QUESTION: usize = 50;

/// The most pull requests GitHub puts on one page of a list.
pub const PAGE_SIZE: u32 = 100;

/// Which page to read of each of the two lists. A list without a page is not asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pages {
    /// Of the pull requests that the login opened.
    pub opened: Option<Page>,
    /// Of the pull requests that ask for the login's review.
    pub asking_review: Option<Page>,
}

/// One page of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// How many pull requests to read: [`PAGE_SIZE`] at most.
    pub first: u32,
    /// Where the page starts: at the start of the list, or after the page that named this cursor.
    pub after: Option<Cursor>,
}

/// A place in a list, which GitHub hands out with a page to name the page after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor(String);

impl Cursor {
    pub fn new(cursor: impl Into<String>) -> Self {
        Self(cursor.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What GitHub answers: the page of each list that was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPullRequests {
    pub opened: Option<ListPage>,
    pub asking_review: Option<ListPage>,
}

/// One page of a list of pull requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListPage {
    pub pull_requests: Vec<OpenPullRequest>,
    /// The cursor of the next page, when the list goes on.
    pub next: Option<Cursor>,
}

/// Why GitHub gave no answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AskError {
    /// `gh` hands out no token, or GitHub does not take the one it handed out.
    #[error("not signed in to GitHub")]
    NotSignedIn,
    /// The login is that of `gh`, and there is none.
    #[error(
        "`gh` was not found on the `PATH` of the daemon: install it, and sign in with `gh auth login`"
    )]
    NoGh,
    /// GitHub said when to ask again: a rate limit ran out, or it named a time to wait.
    #[error("GitHub asks to wait until {until}")]
    AskedToWait { until: DateTime<Utc> },
    /// GitHub did not answer, or not with what was asked for. The reason is a sentence for whoever looks.
    #[error("GitHub cannot be reached: {reason}")]
    Unreachable { reason: String },
}

/// A repository on GitHub, as GitHub's API names it: `acme/widgets`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RepositoryName {
    pub owner: String,
    pub name: String,
}

impl fmt::Display for RepositoryName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

/// A branch that pull requests come from, in the repository they merge into.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HeadBranch {
    pub repository: RepositoryName,
    pub branch: String,
}

/// What GitHub says was merged from one branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedBranch {
    pub branch: HeadBranch,
    pub pull_requests: Vec<MergedPullRequest>,
    /// The open ones from the branch, whoever opened them.
    pub open: Vec<UnmergedPullRequest>,
    /// The newest ones that were closed and not merged.
    pub closed: Vec<UnmergedPullRequest>,
}

/// One pull request that is open, or that was closed and not merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmergedPullRequest {
    pub number: u64,
    pub draft: bool,
    pub title: String,
    /// The branch it is to merge into.
    pub base: String,
    pub url: String,
}

/// One pull request that was merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedPullRequest {
    pub number: u64,
    /// The commit its head was at when it was merged, and not the commit that merged it.
    ///
    /// GitHub documents only that `headRefOid` outlives the branch. That it does not follow a branch that was pushed
    /// to after the merge was seen, on public repositories, and is not documented.
    pub head_commit: String,
    pub merged_at: DateTime<Utc>,
    pub title: String,
    /// The branch it was merged into.
    pub base: String,
    pub url: String,
}

/// One open pull request, as GitHub has it now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPullRequest {
    /// The repository it is in, which is the one it merges into.
    pub repository: RepositoryName,
    pub number: u64,
    pub title: String,
    /// The login that opened it.
    pub author: String,
    pub draft: bool,
    /// The branch it comes from.
    pub head: String,
    /// The commit GitHub has for its head.
    pub head_commit: String,
    /// The branch it merges into.
    pub base: String,
    /// Whether its head branch is in another repository than the one it merges into.
    pub from_fork: bool,
    /// When it last changed.
    pub updated_at: DateTime<Utc>,
    /// Its page on GitHub.
    pub url: String,
    /// The address git clones its repository from, over HTTPS.
    pub clone_url: String,
    /// None when GitHub did not say them, as when the login may not read them.
    pub checks: Option<CommitChecks>,
    /// Its place in a stack of pull requests, when GitHub keeps it in one.
    pub stack: Option<StackPlace>,
}

/// The place of a pull request in a stack of pull requests, as GitHub keeps one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackPlace {
    /// What names the stack in GitHub's API: its node ID.
    pub stack: String,
    /// The place in the stack, where 1 is the nearest to the branch that the stack merges into.
    pub position: u32,
    /// How many pull requests the stack has.
    pub size: u32,
}

impl OpenPullRequest {
    /// The ref GitHub keeps the head of this pull request under, in the repository it merges into.
    pub fn head_ref(&self) -> String {
        format!("refs/pull/{}/head", self.number)
    }
}

/// How the checks of the head of a pull request stand: its check runs, and the statuses of the older kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CommitChecks {
    /// The checks that ended well, or were skipped.
    pub passed: u32,
    /// The checks that ended any other way.
    pub failed: u32,
    /// The checks that have not ended.
    pub running: u32,
}
