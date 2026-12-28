//! The mail in the archive passes what every store of it does.

use komrade_archive_sqlite::{SqliteArchive, SqliteMailStore};
use komrade_walkie_talkie::MailStores;
use komrade_walkie_talkie_conformance::{StoreUnderTest, check};
use tempfile::TempDir;

/// An archive in a temporary directory of its own.
struct InArchive {
    archive: SqliteArchive,
    _directory: TempDir,
}

impl StoreUnderTest for InArchive {
    type Store = SqliteMailStore;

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

    fn store(&self) -> &SqliteMailStore {
        self.archive.mail()
    }
}

#[tokio::test]
async fn the_mail_in_the_archive_passes() {
    check::<InArchive>().await;
}
