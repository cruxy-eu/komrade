//! The key that signs the tokens of the sessions, in the table `sessions_token_key`: one row.

use komrade_session::{TokenKey, TokenKeyStore, TokenKeyStoreError};
use turso::Value;

use crate::connection::SharedDatabase;

/// The `id` of the row that holds the key: a daemon has one.
const ROW: i64 = 1;

/// [`TokenKeyStore`] in the database of the archive, as one row.
///
/// A row that this build cannot read is an error, and no key is ever written over it. A clone is the same store.
#[derive(Clone)]
pub struct SqliteTokenKeyStore {
    database: SharedDatabase,
}

impl SqliteTokenKeyStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

fn failed(reason: impl ToString) -> TokenKeyStoreError {
    TokenKeyStoreError {
        reason: reason.to_string(),
    }
}

impl TokenKeyStore for SqliteTokenKeyStore {
    async fn load(&self) -> Result<Option<TokenKey>, TokenKeyStoreError> {
        let done = self.database.read(async move |connection| {
            let mut rows = connection
                .query("SELECT key FROM sessions_token_key WHERE id = ?1", [ROW])
                .await
                .map_err(failed)?;
            let Some(row) = rows.next().await.map_err(failed)? else {
                return Ok(None);
            };
            let Value::Blob(key) = row.get_value(0).map_err(failed)? else {
                return Err(failed("what is kept is no key"));
            };
            let key = <[u8; TokenKey::LENGTH]>::try_from(key)
                .map_err(|_| failed("the key that is kept has another length"))?;
            Ok(Some(TokenKey::from_bytes(key)))
        });
        done.await.map_err(failed)?
    }

    async fn save(&self, key: &TokenKey) -> Result<(), TokenKeyStoreError> {
        let key = key.as_bytes().to_vec();
        let done = self.database.write(async move |connection| {
            connection
                .execute(
                    "INSERT INTO sessions_token_key (id, key) VALUES (?1, ?2)",
                    (ROW, key),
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
    use komrade_session::SessionStores;

    use super::*;
    use crate::SqliteArchive;
    use crate::connection::tests::while_the_disk_stands_still;

    const KEY: TokenKey = TokenKey::from_bytes([7; TokenKey::LENGTH]);
    const OTHER: TokenKey = TokenKey::from_bytes([8; TokenKey::LENGTH]);

    #[tokio::test]
    async fn no_read_and_no_save_of_the_key_holds_up_the_thread_that_waits_for_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.token_key();
        let database = &store.database;
        let saved = while_the_disk_stands_still(database, store.save(&KEY)).await;
        assert_eq!(saved, Ok(()));
        let loaded = while_the_disk_stands_still(database, store.load()).await;
        assert_eq!(loaded, Ok(Some(KEY)));
    }

    #[tokio::test]
    async fn the_first_key_is_kept_and_is_there_once_the_archive_is_opened_again() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let database = directory.path().join("archive.db");
        let archive = SqliteArchive::open(&database).await.expect("it opens");
        assert_eq!(archive.token_key().load().await, Ok(None));

        archive.token_key().save(&KEY).await.expect("saved");
        assert!(archive.token_key().save(&OTHER).await.is_err());
        drop(archive);

        let again = SqliteArchive::open(&database).await.expect("it opens");
        assert_eq!(again.token_key().load().await, Ok(Some(KEY)));
    }

    #[tokio::test]
    async fn a_row_that_is_no_key_is_an_error_and_stays() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("it opens");
        let store = archive.token_key();
        store
            .database
            .connect()
            .expect("a connection")
            .execute(
                "INSERT INTO sessions_token_key (id, key) VALUES (?1, ?2)",
                (ROW, vec![1_u8, 2, 3]),
            )
            .await
            .expect("the row is written");

        assert!(store.load().await.is_err());
        assert!(store.save(&KEY).await.is_err());
        assert!(store.load().await.is_err(), "it was not written over");
    }
}
