//! The fleet directory in the archive passes what every store of the directory does.

use komrade_archive_sqlite::{SqliteArchive, SqliteDirectoryStore};
use komrade_fleet::FleetStores;
use komrade_fleet_conformance::{StoreUnderTest, check};
use tempfile::TempDir;

/// An archive in a temporary directory of its own.
struct InArchive {
    archive: SqliteArchive,
    _directory: TempDir,
}

impl StoreUnderTest for InArchive {
    type Store = SqliteDirectoryStore;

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

    fn store(&self) -> &SqliteDirectoryStore {
        self.archive.directory()
    }
}

#[tokio::test]
async fn the_directory_in_the_archive_passes() {
    check::<InArchive>().await;
}
