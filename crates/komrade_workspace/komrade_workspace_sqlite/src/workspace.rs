//! The workspace of a daemon in one database file.

use std::path::Path;

use exn::{OptionExt, Result, ResultExt};
use komrade_review::ReviewStores;
use komrade_workspace::WorkspaceContext;
use turso::Builder;

use crate::change_marks::{self, SqliteChangeMarksStore};
use crate::known_pull_requests::{self, SqliteKnownPullRequestsStore};

/// The workspace of a daemon in one SQLite database: the stores of every feature, over one file.
///
/// It is a [`WorkspaceContext`], so it has a store for everything a komrade keeps, and a feature takes it as
/// its own stores: review as [`ReviewStores`].
/// The tables of one feature know nothing of another's: each store has its own, named after its feature.
///
/// One process has the file open at a time. A clone is the same workspace.
#[derive(Clone)]
pub struct SqliteWorkspace {
    known_pull_requests: SqliteKnownPullRequestsStore,
    change_marks: SqliteChangeMarksStore,
}

/// Why the database of a workspace was not opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenWorkspaceError {
    /// The directory that the database is to be in is not there, and could not be made.
    #[error("the directory of the workspace could not be made")]
    NoDirectory,
    /// The file could not be opened as a database: it is no database, it is damaged, it cannot be read or written,
    /// or another process has it open.
    #[error("the workspace could not be opened")]
    Unusable,
    /// The database was opened, and the tables of the stores could not be made in it.
    #[error("the workspace could not be laid out")]
    NotLaidOut,
}

impl SqliteWorkspace {
    /// Opens the workspace in the database file at `database`, as `workspace.db` in komrade's data directory.
    ///
    /// A file that is not there is made, with its directory, and holds nothing.
    /// The tables of every store are made when they are not there, so a database of an earlier build opens.
    ///
    /// # Errors
    ///
    /// [`OpenWorkspaceError`] says which part failed. Nothing of the file is changed by an opening that fails.
    pub async fn open(database: impl AsRef<Path>) -> Result<Self, OpenWorkspaceError> {
        let database = database.as_ref();
        if let Some(directory) = database.parent() {
            std::fs::create_dir_all(directory).or_raise(|| OpenWorkspaceError::NoDirectory)?;
        }
        let path = database
            .to_str()
            .ok_or_raise(|| OpenWorkspaceError::Unusable)?;
        let database = Builder::new_local(path)
            .build()
            .await
            .or_raise(|| OpenWorkspaceError::Unusable)?;
        let connection = database
            .connect()
            .or_raise(|| OpenWorkspaceError::Unusable)?;
        for schema in [known_pull_requests::SCHEMA, change_marks::SCHEMA] {
            connection
                .execute(schema, ())
                .await
                .or_raise(|| OpenWorkspaceError::NotLaidOut)?;
        }
        Ok(Self {
            known_pull_requests: SqliteKnownPullRequestsStore::new(database.clone()),
            change_marks: SqliteChangeMarksStore::new(database),
        })
    }
}

impl ReviewStores for SqliteWorkspace {
    type KnownPullRequestsStore = SqliteKnownPullRequestsStore;
    type ChangeMarksStore = SqliteChangeMarksStore;

    fn known_pull_requests(&self) -> &SqliteKnownPullRequestsStore {
        &self.known_pull_requests
    }

    fn change_marks(&self) -> &SqliteChangeMarksStore {
        &self.change_marks
    }
}

impl WorkspaceContext for SqliteWorkspace {}
