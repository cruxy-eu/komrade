//! What the daemon was last told to poll, in the table `polling`: one row.

use komrade_fleet::{PollingChoice, PollingStore, PollingStoreError};
use turso::Connection;

use crate::connection::SharedDatabase;
use crate::kept_polling;

/// The `id` of the row that holds the choice: a daemon has one.
const ROW: i64 = 1;

/// [`PollingStore`] in the database of the archive, as one row.
///
/// A row that this build cannot read is an error, and never taken for no choice. A clone is the same store.
#[derive(Clone)]
pub struct SqlitePollingStore {
    database: SharedDatabase,
}

impl SqlitePollingStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

fn failed(reason: impl ToString) -> PollingStoreError {
    PollingStoreError {
        reason: reason.to_string(),
    }
}

/// Keeps `choice` over `connection`, which may be a transaction.
pub(crate) async fn save(
    connection: &Connection,
    choice: PollingChoice,
) -> Result<(), PollingStoreError> {
    let root = kept_polling::write(choice).map_err(failed)?;
    connection
        .execute(
            "INSERT INTO polling (id, root) VALUES (?1, ?2) \
             ON CONFLICT(id) DO UPDATE SET root = excluded.root",
            (ROW, root),
        )
        .await
        .map_err(failed)?;
    Ok(())
}

impl PollingStore for SqlitePollingStore {
    async fn load(&self) -> Result<Option<PollingChoice>, PollingStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let mut rows = connection
            .query("SELECT root FROM polling WHERE id = ?1", [ROW])
            .await
            .map_err(failed)?;
        let Some(row) = rows.next().await.map_err(failed)? else {
            return Ok(None);
        };
        let value = row.get_value(0).map_err(failed)?;
        let root = value
            .as_text()
            .ok_or_else(|| failed("the choice is kept as no text"))?;
        kept_polling::read(root).map(Some).map_err(failed)
    }

    async fn save(&self, choice: PollingChoice) -> Result<(), PollingStoreError> {
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        save(&connection, choice).await
    }
}

#[cfg(test)]
mod tests {
    use komrade_fleet::FleetStores;

    use super::*;
    use crate::SqliteArchive;

    const STOPPED: PollingChoice = PollingChoice {
        stopped: true,
        github: true,
    };
    const NO_GITHUB: PollingChoice = PollingChoice {
        stopped: false,
        github: false,
    };

    #[tokio::test]
    async fn the_last_choice_is_kept_and_is_there_once_the_archive_is_opened_again() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let database = directory.path().join("archive.db");
        let archive = SqliteArchive::open(&database).await.expect("it opens");
        assert_eq!(archive.polling().load().await, Ok(None));

        for choice in [STOPPED, NO_GITHUB] {
            archive.polling().save(choice).await.expect("saved");
            assert_eq!(archive.polling().load().await, Ok(Some(choice)));
        }
        drop(archive);

        let again = SqliteArchive::open(&database).await.expect("it opens");
        assert_eq!(again.polling().load().await, Ok(Some(NO_GITHUB)));
    }

    #[tokio::test]
    async fn a_row_that_is_no_choice_is_an_error_until_another_choice_is_kept() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("it opens");
        let store = archive.polling();
        store
            .database
            .connect()
            .expect("a connection")
            .execute(
                "INSERT INTO polling (id, root) VALUES (?1, ?2)",
                (ROW, "not a document"),
            )
            .await
            .expect("the row is written");

        let loaded = store.load().await;
        store.save(STOPPED).await.expect("saved");

        assert!(loaded.is_err(), "{loaded:?}");
        assert_eq!(store.load().await, Ok(Some(STOPPED)));
    }
}
