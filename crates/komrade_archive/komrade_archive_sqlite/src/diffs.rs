//! The diffs that reviews name, in the table `review_kept_diffs`: one row for each root.

use komrade_review::{DiffState, DiffStore, DiffStoreError, KeptDiff};

use crate::connection::SharedDatabase;
use crate::kept_diff;

/// [`DiffStore`] in the database of the archive: one row for each diff, by its state.
///
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteDiffStore {
    database: SharedDatabase,
}

impl SqliteDiffStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

fn failed(error: impl std::fmt::Display) -> DiffStoreError {
    DiffStoreError::Failed {
        reason: error.to_string(),
    }
}

impl DiffStore for SqliteDiffStore {
    /// A row that names no state is left out: nothing could ask for it, or have it removed.
    async fn list(&self) -> Result<Vec<DiffState>, DiffStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let every_row = "SELECT state FROM review_kept_diffs";
        let mut rows = connection.query(every_row, ()).await.map_err(failed)?;
        let mut states = Vec::new();
        while let Some(row) = rows.next().await.map_err(failed)? {
            let state = row.get_value(0).map_err(failed)?;
            let state = state.as_text().and_then(|state| state.parse().ok());
            states.extend::<Option<DiffState>>(state);
        }
        Ok(states)
    }

    async fn load(&self, state: &DiffState) -> Result<Option<KeptDiff>, DiffStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let one_row = "SELECT root FROM review_kept_diffs WHERE state = ?1";
        let mut rows = connection
            .query(one_row, [state.as_str()])
            .await
            .map_err(failed)?;
        let Some(row) = rows.next().await.map_err(failed)? else {
            return Ok(None);
        };
        let root = row.get_value(0).map_err(failed)?;
        let root = root.as_text().ok_or_else(|| failed("it is no text"))?;
        kept_diff::read(state, root).map(Some).map_err(failed)
    }

    async fn save(&self, diff: &KeptDiff) -> Result<(), DiffStoreError> {
        let root = kept_diff::write(diff).map_err(failed)?;
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        // A row that is there says the same, unless it was damaged: then this mends it.
        connection
            .execute(
                "INSERT INTO review_kept_diffs (state, root) VALUES (?1, ?2) \
                 ON CONFLICT(state) DO UPDATE SET root = excluded.root",
                (diff.state().as_str(), root),
            )
            .await
            .map_err(failed)?;
        Ok(())
    }

    async fn remove(&self, state: &DiffState) -> Result<(), DiffStoreError> {
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        connection
            .execute(
                "DELETE FROM review_kept_diffs WHERE state = ?1",
                [state.as_str()],
            )
            .await
            .map_err(failed)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use komrade_review::ReviewStores;

    use super::*;
    use crate::SqliteArchive;

    #[tokio::test]
    async fn a_large_diff_is_there_in_the_next_run_and_a_damaged_one_is_mended_by_saving_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("archive.db");
        let diff = KeptDiff::new(vec!["+a line of code\n".repeat(200_000), String::new()]);
        let archive = SqliteArchive::open(path.clone()).await.expect("it opens");
        archive.kept_diffs().save(&diff).await.expect("saved");
        drop(archive);

        let archive = SqliteArchive::open(path).await.expect("it opens again");
        let store = archive.kept_diffs();
        assert_eq!(store.load(diff.state()).await, Ok(Some(diff.clone())));

        let connection = store.database.connect_to_write().await.expect("open");
        let damage = r#"UPDATE review_kept_diffs SET root = '{"patches":[]}'"#;
        connection.execute(damage, ()).await.expect("damaged");
        drop(connection);
        assert!(store.load(diff.state()).await.is_err());
        store.save(&diff).await.expect("saved again");
        assert_eq!(store.load(diff.state()).await, Ok(Some(diff)));
    }
}
