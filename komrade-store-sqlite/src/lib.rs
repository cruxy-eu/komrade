//! Embedded SQLite persistence for komrade.

pub mod issue;
pub mod store;

pub use issue::SqliteIssueRepository;
pub use store::{SqliteStore, StoreError};
