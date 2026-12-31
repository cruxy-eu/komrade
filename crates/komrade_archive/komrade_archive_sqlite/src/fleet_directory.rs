//! The fleet directory, in the table `fleet_directory`: one row, which is the whole directory.

use komrade_fleet::{DirectoryStore, DirectoryStoreError, FleetDirectory};

use crate::connection::SharedDatabase;
use crate::kept_directory::{self, LeftOut};

/// The `id` of the row that holds the directory: a daemon holds one copy of it.
const ROW: i64 = 1;

/// [`DirectoryStore`] in the database of the archive: this daemon's copy of the fleet directory, as one row.
///
/// A save replaces the row whole, in one statement.
/// A row that this build cannot read is an error, and never taken for no directory, so a daemon's first start
/// never writes over a directory that a later build kept. One repository in it that cannot be read is left out, and
/// logged without its text, which may hold a secret.
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteDirectoryStore {
    database: SharedDatabase,
}

impl SqliteDirectoryStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

fn failed(reason: impl ToString) -> DirectoryStoreError {
    DirectoryStoreError {
        reason: reason.to_string(),
    }
}

impl DirectoryStore for SqliteDirectoryStore {
    async fn load(&self) -> Result<Option<FleetDirectory>, DirectoryStoreError> {
        let done = self.database.read(async move |connection| {
            let mut rows = connection
                .query("SELECT root FROM fleet_directory WHERE id = ?1", [ROW])
                .await
                .map_err(failed)?;
            let Some(row) = rows.next().await.map_err(failed)? else {
                return Ok(None);
            };
            let value = row.get_value(0).map_err(failed)?;
            let root = value
                .as_text()
                .ok_or_else(|| failed("the directory is kept as no text"))?;
            let (directory, left_out) = kept_directory::read(root).map_err(failed)?;
            for LeftOut { project, error } in left_out {
                tracing::warn!(%project, %error, "a part that was kept of a project is left out");
            }
            Ok(Some(directory))
        });
        done.await.map_err(failed)?
    }

    async fn save(&self, directory: &FleetDirectory) -> Result<(), DirectoryStoreError> {
        let root = kept_directory::write(directory).map_err(failed)?;
        let done = self.database.write(async move |connection| {
            connection
                .execute(
                    "INSERT INTO fleet_directory (id, root) VALUES (?1, ?2) \
                     ON CONFLICT(id) DO UPDATE SET root = excluded.root",
                    (ROW, root),
                )
                .await
                .map_err(failed)?;
            Ok(())
        });
        done.await.map_err(failed)?
    }
}

#[cfg(test)]
mod tests {
    use komrade_fleet::FleetStores;
    use komrade_kernel::{KomradeName, MachineName};

    use super::*;
    use crate::SqliteArchive;
    use crate::connection::tests::while_the_disk_stands_still;

    #[tokio::test]
    async fn no_read_and_no_save_of_the_directory_holds_up_the_thread_that_waits_for_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.directory();
        let database = &store.database;
        let laptop = MachineName::new("laptop").expect("a name");
        let fleet = FleetDirectory::new(laptop, KomradeName::new("tom").expect("a name"));
        let saved = while_the_disk_stands_still(database, store.save(&fleet)).await;
        assert_eq!(saved, Ok(()));
        let loaded = while_the_disk_stands_still(database, store.load()).await;
        assert_eq!(loaded, Ok(Some(fleet)));
    }

    #[tokio::test]
    async fn a_row_that_is_no_directory_is_an_error_and_never_none() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.directory();
        store
            .database
            .connect()
            .expect("a connection")
            .execute(
                "INSERT INTO fleet_directory (id, root) VALUES (?1, ?2)",
                (ROW, "not a document"),
            )
            .await
            .expect("the row is written");

        let loaded = store.load().await;

        assert!(loaded.is_err(), "{loaded:?}");
    }

    #[tokio::test]
    async fn a_directory_without_my_name_is_an_error_that_says_so() {
        const KEPT: &str = r#"{"this_machine":"laptop","machines":[{"name":"laptop","directories":{}}],"factories":[],"projects":[]}"#;
        let directory = tempfile::tempdir().expect("a directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("an archive");
        let store = archive.directory();
        let connection = store.database.connect().expect("a connection");
        connection
            .execute(
                "INSERT INTO fleet_directory (id, root) VALUES (?1, ?2)",
                (ROW, KEPT),
            )
            .await
            .expect("the row is written");

        let refused = store.load().await.expect_err("it is no directory");

        assert!(refused.reason.contains("missing field `me`"), "{refused}");
    }
}
