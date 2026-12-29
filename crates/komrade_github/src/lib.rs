//! GitHub, asked over its GraphQL API with the login of the `gh` CLI.
//!
//! [`GitHubApi`] asks it one question, for review: which open pull requests concern the login, each whole, with how its
//! checks stand.

mod api;

pub use api::{
    Answer, AskError, BRANCHES_PER_QUESTION, Budget, CommitChecks, Cursor, FoundPullRequests,
    GitHubApi, GitHubClient, GitHubClientConfig, GitHubClientError, HeadBranch, Item, ItemKind,
    ItemState, ItemText, ListPage, MergedBranch, MergedPullRequest, NumberIn, OpenPullRequest,
    PAGE_SIZE, Page, Pages, RepositoryName, Spent, StackPlace, Titled, TitlesPage,
    UnmergedPullRequest,
};
