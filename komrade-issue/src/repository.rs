//! The persistence port for issues.
//!
//! The domain owns the trait; storage backends (e.g. `komrade-store-sqlite`)
//! implement it. It is a collection of the [`Issue`] aggregate root — list /
//! get / save / remove — not a home for domain behaviour. Moving an issue
//! between phases is a change on the aggregate, then a `save`.
//!
//! Methods return `impl Future + Send` to match the codebase's established
//! async-trait style and to keep the futures usable behind the api-server's
//! `+ Send` handler bounds.

use std::future::Future;

use komrade_kernel::IssueNumber;

use crate::Issue;

/// An error raised by an [`IssueRepository`].
#[derive(Debug, thiserror::Error)]
pub enum IssueRepositoryError {
    /// The storage backend failed (I/O, query, decode).
    #[error("issue store backend error: {0}")]
    Backend(String),

    /// No issue with the given number exists.
    #[error("issue not found")]
    NotFound,
}

/// A collection of [`Issue`] aggregate roots.
pub trait IssueRepository: Send + Sync {
    /// Every issue, unordered.
    fn list(&self) -> impl Future<Output = Result<Vec<Issue>, IssueRepositoryError>> + Send;

    /// One issue by number, if present.
    fn get(
        &self,
        number: &IssueNumber,
    ) -> impl Future<Output = Result<Option<Issue>, IssueRepositoryError>> + Send;

    /// Insert or update an issue.
    fn save(&self, issue: Issue) -> impl Future<Output = Result<(), IssueRepositoryError>> + Send;

    /// Delete an issue.
    fn remove(
        &self,
        number: &IssueNumber,
    ) -> impl Future<Output = Result<(), IssueRepositoryError>> + Send;
}
