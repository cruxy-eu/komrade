//! GitHub, asked over its GraphQL API with the login of the `gh` CLI: the one crate where GitHub lives in komrade.
//!
//! [`GitHubApi`] is the port, and [`GitHubClient`] the real thing. It is asked six questions: which open pull requests
//! concern the login, which ones of some branches were merged, what has a number, what its text is, which open
//! titles have some words, and what one pull request says in full.
//! [`GitHubMerges`] is the port of a merge, the only thing that komrade changes on GitHub.
//! It asks when its caller does, and never by itself: it starts no process and opens no connection before that.
//! Each [`Answer`] also says what the question [took](Spent) of the points of the login, even when nothing of use was
//! found. An answer that does not say it is as good as any.

mod api;

pub use api::{
    Answer, AskError, BRANCHES_PER_QUESTION, Budget, Check, CheckState, CommitChecks, Cursor,
    FailedChecks, FoundPullRequests, FullCommitId, FullCommitIdError, GitHubApi, GitHubClient,
    GitHubClientConfig, GitHubClientError, GitHubMerges, Happened, HeadBranch, HeadChecks,
    HeadChecksAre, Item, ItemKind, ItemState, ItemText, ListPage, Merge, MergeError, MergeMethod,
    MergeStands, Mergeable, MergedBranch, MergedPullRequest, NumberIn, OpenPullRequest, PAGE_SIZE,
    Page, Pages, RepositoryName, ReviewsAre, Spent, StackPlace, StopsMerge, Timeline,
    TimelineEntry, Titled, TitlesPage, UnmergedPullRequest, Verdict, WholePullRequest, WorkflowOf,
};
