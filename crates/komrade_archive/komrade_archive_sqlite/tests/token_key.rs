//! The key of the tokens in the archive passes what every store of it does.

use komrade_archive_sqlite::{SqliteArchive, SqliteTokenKeyStore};
use komrade_session::SessionStores;
use komrade_session_conformance::{TokenKeyStoreUnderTest, check_token_key};
use tempfile::TempDir;

/// An archive in a temporary directory of its own.
struct InArchive {
    archive: SqliteArchive,
    _directory: TempDir,
}

impl TokenKeyStoreUnderTest for InArchive {
    type Store = SqliteTokenKeyStore;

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

    fn store(&self) -> &SqliteTokenKeyStore {
        self.archive.token_key()
    }
}

#[tokio::test]
async fn the_key_in_the_archive_passes() {
    check_token_key::<InArchive>().await;
}
