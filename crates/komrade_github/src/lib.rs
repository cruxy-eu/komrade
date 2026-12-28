//! GitHub, asked over its GraphQL API with the login of the `gh` CLI.
//!
//! [`GitHubApi`] asks it one question, for review: which open pull requests concern the login, each whole, with how its
//! checks stand.

mod api;

pub use api::{
    AskError, BRANCHES_PER_QUESTION, CommitChecks, Cursor, FoundPullRequests, GitHubApi,
    GitHubClient, GitHubClientConfig, GitHubClientError, HeadBranch, Item, ItemKind, ItemState,
    ItemText, ListPage, MergedBranch, MergedPullRequest, NumberIn, OpenPullRequest, PAGE_SIZE,
    Page, Pages, RepositoryName, StackPlace, Titled, TitlesPage, UnmergedPullRequest,
};
