//! The workspaces in the archive pass what every store of workspaces does.

use komrade_archive_sqlite::{SqliteArchive, SqliteWorkspaceStore};
use komrade_workspaces::WorkspaceStores;
use komrade_workspaces_conformance::{StoreUnderTest, check};
use tempfile::TempDir;

/// An archive in a temporary directory of its own.
struct InArchive {
    archive: SqliteArchive,
    _directory: TempDir,
}

impl StoreUnderTest for InArchive {
    type Store = SqliteWorkspaceStore;

    async fn new() -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        Self {
            archive,
            _directory: directory,
        }
    }

    fn store(&self) -> &SqliteWorkspaceStore {
        self.archive.workspaces()
    }
}

#[tokio::test]
async fn the_workspaces_in_the_archive_pass() {
    check::<InArchive>().await;
}
