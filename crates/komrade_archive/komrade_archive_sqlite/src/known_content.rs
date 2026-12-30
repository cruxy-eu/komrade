//! What a forge last said of each pull request in full, in the table `review_known_content`: one row for each root.

use chrono::{DateTime, Utc};
use komrade_review::{
    KeptContent, KnownContent, KnownContentStore, KnownContentStoreError, PullRequestId,
    PullRequestNumber,
};
use turso::Row;

use crate::connection::SharedDatabase;
use crate::kept_content;

/// [`KnownContentStore`] in the database of the archive: one row for each pull request.
///
/// A root is one row, so a save replaces it whole in one statement.
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteKnownContentStore {
    database: SharedDatabase,
}

impl SqliteKnownContentStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

fn failed(error: impl std::fmt::Display) -> KnownContentStoreError {
    KnownContentStoreError::Failed {
        reason: error.to_string(),
    }
}

/// The text in column `index` of `row`.
fn text(row: &Row, index: usize) -> Option<String> {
    Some(row.get_value(index).ok()?.as_text()?.to_owned())
}

/// The moment in column `index` of `row`.
fn moment(row: &Row, index: usize) -> Option<DateTime<Utc>> {
    let at = DateTime::parse_from_rfc3339(&text(row, index)?).ok()?;
    Some(at.with_timezone(&Utc))
}

/// The root that `row` names.
fn listed(row: &Row) -> Option<KeptContent> {
    let number = row.get_value(1).ok()?;
    let number = u64::try_from(*number.as_integer()?).ok()?;
    Some(KeptContent {
        pull_request: PullRequestId {
            repository: text(row, 0)?.parse().ok()?,
            number: PullRequestNumber::new(number).ok()?,
        },
        at: moment(row, 2)?,
    })
}

/// What names `pull_request` in the table.
fn key(pull_request: &PullRequestId) -> Result<(String, i64), KnownContentStoreError> {
    let number = i64::try_from(pull_request.number.get()).map_err(failed)?;
    Ok((pull_request.repository.to_string(), number))
}

impl KnownContentStore for SqliteKnownContentStore {
    /// A row that names no pull request or no moment that this build reads is left out, and logged.
    async fn list(&self) -> Result<Vec<KeptContent>, KnownContentStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let every_row = "SELECT repository, number, read_at FROM review_known_content";
        let mut rows = connection.query(every_row, ()).await.map_err(failed)?;
        let mut kept = Vec::new();
        while let Some(row) = rows.next().await.map_err(failed)? {
            match listed(&row) {
                Some(content) => kept.push(content),
                None => tracing::warn!(
                    "what a forge said of a pull request that cannot be read is left out"
                ),
            }
        }
        Ok(kept)
    }

    async fn load(
        &self,
        pull_request: &PullRequestId,
    ) -> Result<Option<KnownContent>, KnownContentStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let one_row =
            "SELECT read_at, root FROM review_known_content WHERE repository = ?1 AND number = ?2";
        let mut rows = connection
            .query(one_row, key(pull_request)?)
            .await
            .map_err(failed)?;
        let Some(row) = rows.next().await.map_err(failed)? else {
            return Ok(None);
        };
        let at = moment(&row, 0).ok_or_else(|| failed("it does not say when it was read"))?;
        let root = text(&row, 1).ok_or_else(|| failed("it is no text"))?;
        Ok(Some(KnownContent {
            pull_request: pull_request.clone(),
            at,
            content: kept_content::read(&root).map_err(failed)?,
        }))
    }

    async fn save(&self, content: &KnownContent) -> Result<(), KnownContentStoreError> {
        let root = kept_content::write(&content.content).map_err(failed)?;
        let (repository, number) = key(&content.pull_request)?;
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        connection
            .execute(
                "INSERT INTO review_known_content (repository, number, read_at, root) \
                 VALUES (?1, ?2, ?3, ?4) ON CONFLICT(repository, number) \
                 DO UPDATE SET read_at = excluded.read_at, root = excluded.root",
                (repository, number, content.at.to_rfc3339(), root),
            )
            .await
            .map_err(failed)?;
        Ok(())
    }

    async fn remove(&self, pull_request: &PullRequestId) -> Result<(), KnownContentStoreError> {
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        connection
            .execute(
                "DELETE FROM review_known_content WHERE repository = ?1 AND number = ?2",
                key(pull_request)?,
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

    fn known(number: u64, minute: u32) -> KnownContent {
        let at = format!("2026-12-30T09:{minute:02}:00.123456789Z");
        KnownContent {
            pull_request: PullRequestId {
                repository: "example.com/acme/widgets".parse().expect("a repository"),
                number: PullRequestNumber::new(number).expect("a number"),
            },
            at: at.parse().expect("a moment"),
            content: kept_content::tests::content(),
        }
    }

    #[tokio::test]
    async fn what_was_said_of_each_pull_request_is_kept_until_it_is_removed_also_by_the_next_run() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("archive.db");
        let archive = SqliteArchive::open(path.clone()).await.expect("it opens");
        let store = archive.known_content();
        let (first, last, other) = (known(1, 1), known(1, 2), known(2, 1));
        assert_eq!(store.load(&first.pull_request).await, Ok(None));
        for content in [&first, &other, &last] {
            store.save(content).await.expect("saved");
        }
        for _ in 0..2 {
            store.remove(&other.pull_request).await.expect("removed");
        }
        drop(archive);

        let archive = SqliteArchive::open(path).await.expect("it opens again");
        let store = archive.known_content();
        let listed = KeptContent {
            pull_request: last.pull_request.clone(),
            at: last.at,
        };
        assert_eq!(store.list().await, Ok(vec![listed]));
        assert_eq!(store.load(&last.pull_request).await, Ok(Some(last.clone())));
        assert_eq!(store.load(&other.pull_request).await, Ok(None));

        let connection = store.database.connect_to_write().await.expect("open");
        let damage = "UPDATE review_known_content SET root = '{}'";
        connection.execute(damage, ()).await.expect("damaged");
        drop(connection);
        assert!(store.load(&last.pull_request).await.is_err());
        store.save(&last).await.expect("it takes the place of that");
        assert_eq!(store.load(&last.pull_request).await, Ok(Some(last)));
    }
}
