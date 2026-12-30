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

    /// Removes rows that name no pull request or no moment: no load, no save and no limit would ever come to them.
    async fn remove_rows(&self, rows: &[i64]) -> Result<(), KnownContentStoreError> {
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        for row in rows {
            let one_row = "DELETE FROM review_known_content WHERE rowid = ?1";
            connection.execute(one_row, [*row]).await.map_err(failed)?;
        }
        tracing::warn!(
            rows = rows.len(),
            "what a forge said of pull requests that cannot be read is removed"
        );
        Ok(())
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
    async fn list(&self) -> Result<Vec<KeptContent>, KnownContentStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let every_row = "SELECT repository, number, read_at, rowid FROM review_known_content";
        let mut rows = connection.query(every_row, ()).await.map_err(failed)?;
        let mut kept = Vec::new();
        let mut nameless: Vec<i64> = Vec::new();
        while let Some(row) = rows.next().await.map_err(failed)? {
            match listed(&row) {
                Some(content) => kept.push(content),
                None => nameless.extend(
                    row.get_value(3)
                        .ok()
                        .and_then(|it| it.as_integer().copied()),
                ),
            }
        }
        drop(rows);
        if !nameless.is_empty()
            && let Err(error) = self.remove_rows(&nameless).await
        {
            tracing::warn!(%error, "rows that name no pull request could not be removed");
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
        let content = kept_content::read(&root).map_err(failed)?;
        Ok(Some(KnownContent::new(pull_request.clone(), at, content)))
    }

    async fn save(&self, content: &KnownContent) -> Result<(), KnownContentStoreError> {
        let root = kept_content::write(content.content()).map_err(failed)?;
        let (repository, number) = key(content.pull_request())?;
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        connection
            .execute(
                "INSERT INTO review_known_content (repository, number, read_at, root) \
                 VALUES (?1, ?2, ?3, ?4) ON CONFLICT(repository, number) \
                 DO UPDATE SET read_at = excluded.read_at, root = excluded.root",
                (repository, number, content.at().to_rfc3339(), root),
            )
            .await
            .map_err(failed)?;
        Ok(())
    }

    async fn said_again(
        &self,
        kept: &KeptContent,
        now: DateTime<Utc>,
    ) -> Result<(), KnownContentStoreError> {
        let (repository, number) = key(&kept.pull_request)?;
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        connection
            .execute(
                "UPDATE review_known_content SET read_at = ?4 \
                 WHERE repository = ?1 AND number = ?2 AND read_at = ?3",
                (repository, number, kept.at.to_rfc3339(), now.to_rfc3339()),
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
        let pull_request = PullRequestId {
            repository: "example.com/acme/widgets".parse().expect("a repository"),
            number: PullRequestNumber::new(number).expect("a number"),
        };
        let at = at.parse().expect("a moment");
        KnownContent::new(pull_request, at, kept_content::tests::content())
    }

    #[tokio::test]
    async fn what_was_said_of_each_pull_request_is_kept_until_it_is_removed_also_by_the_next_run() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("archive.db");
        let archive = SqliteArchive::open(path.clone()).await.expect("it opens");
        let store = archive.known_content();
        let (first, last, other) = (known(1, 1), known(1, 2), known(2, 1));
        assert_eq!(store.load(first.pull_request()).await, Ok(None));
        for content in [&first, &other, &last] {
            store.save(content).await.expect("saved");
        }
        for _ in 0..2 {
            store.remove(other.pull_request()).await.expect("removed");
        }
        drop(archive);

        let archive = SqliteArchive::open(path).await.expect("it opens again");
        let store = archive.known_content();
        let listed = KeptContent {
            pull_request: last.pull_request().clone(),
            at: last.at(),
        };
        assert_eq!(store.list().await, Ok(vec![listed]));
        assert_eq!(
            store.load(last.pull_request()).await,
            Ok(Some(last.clone()))
        );
        assert_eq!(store.load(other.pull_request()).await, Ok(None));

        let connection = store.database.connect_to_write().await.expect("open");
        let damage = "UPDATE review_known_content SET root = '{}'";
        connection.execute(damage, ()).await.expect("damaged");
        drop(connection);
        assert!(store.load(last.pull_request()).await.is_err());
        store.save(&last).await.expect("it takes the place of that");
        assert_eq!(store.load(last.pull_request()).await, Ok(Some(last)));
    }

    #[tokio::test]
    async fn a_row_is_the_pull_request_the_moment_and_the_document() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("archive.db");
        let archive = SqliteArchive::open(path).await.expect("it opens");
        let store = archive.known_content();
        store.save(&known(1, 1)).await.expect("saved");

        let connection = store.database.connect().expect("open");
        let every_column = "SELECT repository, number, read_at, root FROM review_known_content";
        let mut rows = connection.query(every_column, ()).await.expect("asked");
        let row = rows.next().await.expect("a row").expect("a row");
        let number = row.get_value(1).expect("a value").as_integer().copied();
        let document = kept_content::write(&kept_content::tests::content());
        assert_eq!(text(&row, 0).as_deref(), Some("example.com/acme/widgets"));
        assert_eq!(number, Some(1));
        assert_eq!(
            text(&row, 2).as_deref(),
            Some("2026-12-30T09:01:00.123456789+00:00")
        );
        assert_eq!(text(&row, 3), document.ok());
    }

    #[tokio::test]
    async fn the_moment_of_what_was_said_again_is_written_as_the_first_one_was() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("archive.db");
        let archive = SqliteArchive::open(path).await.expect("it opens");
        let store = archive.known_content();
        let (first, later) = (known(1, 1), known(1, 2));
        store.save(&first).await.expect("saved");
        let kept = KeptContent {
            pull_request: first.pull_request().clone(),
            at: first.at(),
        };
        store.said_again(&kept, later.at()).await.expect("noted");

        let connection = store.database.connect().expect("open");
        let moments = "SELECT read_at FROM review_known_content";
        let mut rows = connection.query(moments, ()).await.expect("asked");
        let row = rows.next().await.expect("a row").expect("a row");
        assert_eq!(
            text(&row, 0).as_deref(),
            Some("2026-12-30T09:02:00.123456789+00:00")
        );
    }

    #[tokio::test]
    async fn a_row_that_names_nothing_that_can_be_read_is_removed_when_the_start_finds_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("archive.db");
        let archive = SqliteArchive::open(path).await.expect("it opens");
        let store = archive.known_content();
        store.save(&known(1, 1)).await.expect("saved");
        let connection = store.database.connect_to_write().await.expect("open");
        for (repository, number, at) in [
            ("no repository", 1, "2026-12-30T09:00:00Z"),
            ("example.com/acme/widgets", 0, "2026-12-30T09:00:00Z"),
            ("example.com/acme/widgets", 2, "yesterday"),
        ] {
            let row = "INSERT INTO review_known_content VALUES (?1, ?2, ?3, '{}')";
            connection
                .execute(row, (repository, number, at))
                .await
                .expect("written");
        }
        drop(connection);

        assert_eq!(store.list().await.map(|kept| kept.len()), Ok(1));

        let connection = store.database.connect().expect("open");
        let count = "SELECT count(*) FROM review_known_content";
        let mut rows = connection.query(count, ()).await.expect("asked");
        let row = rows.next().await.expect("a row").expect("a row");
        let left = row.get_value(0).expect("a value").as_integer().copied();
        assert_eq!(left, Some(1));
    }
}
