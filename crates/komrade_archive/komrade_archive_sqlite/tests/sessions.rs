//! The sessions in the archive pass what every store of sessions does.

use komrade_archive_sqlite::{SqliteArchive, SqliteSessionStore};
use komrade_session::SessionStores;
use komrade_session_conformance::{StoreUnderTest, check};
use tempfile::TempDir;

/// An archive in a temporary directory of its own.
struct InArchive {
    archive: SqliteArchive,
    _directory: TempDir,
}

impl StoreUnderTest for InArchive {
    type Store = SqliteSessionStore;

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

    fn store(&self) -> &SqliteSessionStore {
        self.archive.sessions()
    }
}

#[tokio::test]
async fn the_sessions_in_the_archive_pass() {
    check::<InArchive>().await;
}
