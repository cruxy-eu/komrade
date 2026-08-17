//! The persistence port for issues.
//!
//! The domain owns the trait; storage backends (e.g. `komrade-store-sqlite`)
//! implement it. It is a collection of the [`Issue`] aggregate root — list /
//! get / save / remove — not a home for domain behaviour. Moving an issue
//! between phases is a change on the aggregate, then a `save`.
//!
//! It is `#[async_trait]` rather than RPITIT so it can be mocked with
//! `mockall` in usecase tests (RPITIT traits are not object-safe and mockall
//! cannot generate a mock for them).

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
#[async_trait::async_trait]
pub trait IssueRepository: Send + Sync {
    /// Every issue, unordered.
    async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError>;

    /// One issue by number, if present.
    async fn get(&self, number: &IssueNumber) -> Result<Option<Issue>, IssueRepositoryError>;

    /// Insert or update an issue.
    async fn save(&self, issue: Issue) -> Result<(), IssueRepositoryError>;

    /// Delete an issue.
    async fn remove(&self, number: &IssueNumber) -> Result<(), IssueRepositoryError>;
}

/// An `Arc` of any repository is itself a repository, so a boxed/shared mock
/// (e.g. behind `Arc<dyn IssueRepository>`) can back a context directly.
#[async_trait::async_trait]
impl<R: IssueRepository + ?Sized> IssueRepository for std::sync::Arc<R> {
    async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError> {
        (**self).list().await
    }

    async fn get(&self, number: &IssueNumber) -> Result<Option<Issue>, IssueRepositoryError> {
        (**self).get(number).await
    }

    async fn save(&self, issue: Issue) -> Result<(), IssueRepositoryError> {
        (**self).save(issue).await
    }

    async fn remove(&self, number: &IssueNumber) -> Result<(), IssueRepositoryError> {
        (**self).remove(number).await
    }
}
