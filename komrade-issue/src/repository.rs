//! The persistence port for issues.
//!
//! The domain owns the trait; storage backends (e.g. `komrade-store-sqlite`)
//! implement it. Methods return `impl Future + Send` to match the codebase's
//! established async-trait style and to keep the futures usable behind the
//! api-server's `+ Send` handler bounds.

use std::future::Future;

use komrade_kernel::{IssueId, PhaseId};

use crate::Issue;

/// An error raised by an [`IssueRepository`].
#[derive(Debug, thiserror::Error)]
pub enum IssueRepositoryError {
    /// The storage backend failed (I/O, query, decode).
    #[error("issue store backend error: {0}")]
    Backend(String),

    /// No issue with the given id exists.
    #[error("issue not found")]
    NotFound,
}

/// Storage of issues.
pub trait IssueRepository: Send + Sync {
    /// Every issue, unordered.
    fn list(&self) -> impl Future<Output = Result<Vec<Issue>, IssueRepositoryError>> + Send;

    /// One issue by id, if present.
    fn get(
        &self,
        id: &IssueId,
    ) -> impl Future<Output = Result<Option<Issue>, IssueRepositoryError>> + Send;

    /// Insert a new issue.
    fn create(&self, issue: Issue)
    -> impl Future<Output = Result<(), IssueRepositoryError>> + Send;

    /// Move an issue into a different phase.
    fn move_to(
        &self,
        id: &IssueId,
        phase: PhaseId,
    ) -> impl Future<Output = Result<(), IssueRepositoryError>> + Send;

    /// Delete an issue.
    fn remove(&self, id: &IssueId)
    -> impl Future<Output = Result<(), IssueRepositoryError>> + Send;
}
