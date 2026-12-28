//! The fleet directory, in the table `fleet_directory`: one row, which is the whole directory.

use komrade_fleet::{
    DirectoryStore, DirectoryStoreError, FleetDirectory, LoadedDirectory, ReadBack,
};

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
    async fn load(&self) -> Result<Option<LoadedDirectory>, DirectoryStoreError> {
        let connection = self.database.connect().map_err(failed)?;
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
        let read = if left_out.is_empty() {
            ReadBack::Whole
        } else {
            ReadBack::InPart
        };
        for LeftOut { project, error } in left_out {
            tracing::warn!(%project, %error, "a part that was kept of a project is left out");
        }
        Ok(Some(LoadedDirectory { directory, read }))
    }

    async fn save(&self, directory: &FleetDirectory) -> Result<(), DirectoryStoreError> {
        let root = kept_directory::write(directory).map_err(failed)?;
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        connection
            .execute(
                "INSERT INTO fleet_directory (id, root) VALUES (?1, ?2) \
                 ON CONFLICT(id) DO UPDATE SET root = excluded.root",
                (ROW, root),
            )
            .await
            .map_err(failed)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use komrade_fleet::FleetStores;

    use super::*;
    use crate::SqliteArchive;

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
    async fn a_start_keeps_what_this_build_does_not_read_of_a_directory_without_my_name() {
        const KEPT: &str = r#"{"this_machine":"laptop","machines":[{"name":"laptop","directories":{}}],"factories":[{"name":"acme","aliases":[],"hub":"laptop"}],"projects":[{"name":"komrade","factory":"acme","aliases":[],"repositories":["../of/a/later/build"]}]}"#;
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

        let loaded = store.load().await.expect("loaded").expect("a directory");
        assert_eq!(loaded.read, ReadBack::InPart);
        let tom = komrade_kernel::KomradeName::new("tom").expect("a name");
        let root = komrade_fleet::ProjectDir::new("/projects").expect("a directory");
        let (fleet, outputs) = komrade_fleet::Fleet::kept(loaded, tom.clone(), root);

        assert_eq!(fleet.directory().me(), Some(&tom));
        assert_eq!(outputs, [], "nothing is saved over what was not read");
    }
}
