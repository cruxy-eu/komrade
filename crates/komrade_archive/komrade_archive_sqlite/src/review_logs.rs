//! What I wrote about each change, in the table `review_logs`: one row for each root.

use chrono::{DateTime, Utc};
use komrade_review::{
    ChangeId, KeptReviewLog, ListedReviewLog, ListedReviewLogs, ReviewLog, ReviewLogSummary,
    ReviewStore, ReviewStoreError,
};
use turso::{Connection, Row, Value};

use crate::connection::SharedDatabase;
use crate::kept_review_log;

/// [`ReviewStore`] in the database of the archive: the review log of each change, one row for each change.
///
/// A root is one row, so a save replaces it whole in one statement.
/// A clone is the same store.
#[derive(Clone)]
pub struct SqliteReviewStore {
    database: SharedDatabase,
}

impl SqliteReviewStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

/// The document that is kept of `change`.
async fn root_of(
    connection: &Connection,
    change: &ChangeId,
) -> Result<Option<String>, ReviewStoreError> {
    let mut rows = connection
        .query(
            "SELECT root FROM review_logs WHERE repository = ?1 AND branch = ?2",
            [change.repository.to_string(), change.branch.to_string()],
        )
        .await
        .map_err(failed)?;
    let Some(row) = rows.next().await.map_err(failed)? else {
        return Ok(None);
    };
    let root = row.get_value(0).map_err(failed)?;
    let root = root.as_text().ok_or_else(|| failed("it is no text"))?;
    Ok(Some(root.to_owned()))
}

/// The log that `row` names.
///
/// One whose root cannot be read is listed too, without what it says: whoever loads it hears of that.
fn listed(row: &Row) -> Option<ListedReviewLog> {
    let text = |index| row.get_value(index).ok();
    let gone_since = match text(2)? {
        Value::Null => None,
        since => Some(DateTime::parse_from_rfc3339(since.as_text()?).ok()?),
    };
    let change = ChangeId {
        repository: text(0)?.as_text()?.parse().ok()?,
        branch: text(1)?.as_text()?.parse().ok()?,
    };
    let root = text(3)?;
    let log = root
        .as_text()
        .map(|root| kept_review_log::read(change.clone(), root));
    let log = log.and_then(Result::ok);
    Some(ListedReviewLog {
        log: KeptReviewLog {
            change,
            gone_since: gone_since.map(|since| since.with_timezone(&Utc)),
        },
        says: log.as_ref().map(ReviewLogSummary::of),
    })
}

fn failed(error: impl std::fmt::Display) -> ReviewStoreError {
    ReviewStoreError::Failed {
        reason: error.to_string(),
    }
}

impl ReviewStore for SqliteReviewStore {
    /// A row whose change or moment this build cannot read is only counted, and logged. It stays.
    async fn list(&self) -> Result<ListedReviewLogs, ReviewStoreError> {
        let done = self.database.read(async move |connection| {
            let mut rows = connection
                .query(
                    "SELECT repository, branch, gone_since, root FROM review_logs",
                    (),
                )
                .await
                .map_err(failed)?;
            let mut listed_logs = ListedReviewLogs::default();
            while let Some(row) = rows.next().await.map_err(failed)? {
                match listed(&row) {
                    Some(log) => listed_logs.logs.push(log),
                    None => {
                        listed_logs.nameless += 1;
                        tracing::warn!("a review log of a change that cannot be read is left out",);
                    }
                }
            }
            Ok(listed_logs)
        });
        done.await.map_err(failed)?
    }

    async fn note_gone(&self, log: &KeptReviewLog) -> Result<(), ReviewStoreError> {
        let log = log.clone();
        let done = self.database.write(async move |connection| {
            connection
                .execute(
                    "UPDATE review_logs SET gone_since = ?3 WHERE repository = ?1 AND branch = ?2",
                    (
                        log.change.repository.to_string(),
                        log.change.branch.to_string(),
                        log.gone_since.map(|since| since.to_rfc3339()),
                    ),
                )
                .await
                .map_err(failed)?;
            Ok(())
        });
        done.await.map_err(failed)?
    }

    /// A row that is no log that this build reads is an error, and stays as it is: it may hold what I wrote.
    async fn load(&self, change: &ChangeId) -> Result<Option<ReviewLog>, ReviewStoreError> {
        let of = change.clone();
        let done = self
            .database
            .read(async move |connection| root_of(connection, &of).await);
        let Some(root) = done.await.map_err(failed)?? else {
            return Ok(None);
        };
        let log = kept_review_log::read(change.clone(), &root);
        log.map(Some).map_err(failed)
    }

    async fn save(&self, log: &ReviewLog) -> Result<(), ReviewStoreError> {
        let root = kept_review_log::write(log).map_err(failed)?;
        let change = log.change().clone();
        let done = self.database.write(async move |connection| {
            connection
                .execute(
                    "INSERT INTO review_logs (repository, branch, root) VALUES (?1, ?2, ?3) \
                     ON CONFLICT(repository, branch) DO UPDATE SET root = excluded.root",
                    [
                        change.repository.to_string(),
                        change.branch.to_string(),
                        root,
                    ],
                )
                .await
                .map_err(failed)?;
            Ok(())
        });
        done.await.map_err(failed)?
    }

    async fn empty(&self, change: &ChangeId) -> Result<(), ReviewStoreError> {
        let change = change.clone();
        let done = self.database.write(async move |connection| {
            let Some(root) = root_of(connection, &change).await? else {
                return Ok(());
            };
            let log = kept_review_log::read(change.clone(), &root).map(ReviewLog::emptied);
            let (repository, branch) = (change.repository.to_string(), change.branch.to_string());
            let emptied = match log {
                Ok(log) => {
                    let root = kept_review_log::write(&log).map_err(failed)?;
                    let update = "UPDATE review_logs SET root = ?3, gone_since = NULL \
                    WHERE repository = ?1 AND branch = ?2";
                    connection.execute(update, [repository, branch, root]).await
                }
                Err(error) => {
                    tracing::warn!(
                        %change,
                        %error,
                        "a review log that cannot be read is removed with its numbers",
                    );
                    let delete = "DELETE FROM review_logs WHERE repository = ?1 AND branch = ?2";
                    connection.execute(delete, [repository, branch]).await
                }
            };
            emptied.map(drop).map_err(failed)
        });
        done.await.map_err(failed)?
    }
}

#[cfg(test)]
mod tests {
    use komrade_review::{ReviewLogParts, ReviewStores};

    use super::*;
    use crate::SqliteArchive;
    use crate::connection::tests::while_the_disk_stands_still;

    fn log(branch: &str, last_comment: u32) -> ReviewLog {
        ReviewLog::from_parts(ReviewLogParts {
            change: ChangeId {
                repository: "example.com/acme/widgets".parse().expect("a repository"),
                branch: branch.parse().expect("a branch"),
            },
            last_thread: last_comment,
            last_comment,
            last_review: 0,
            threads: Vec::new(),
            reviews: Vec::new(),
            sending: None,
            ended: None,
        })
        .expect("a log")
    }

    #[tokio::test]
    async fn no_read_and_no_save_of_a_review_log_holds_up_the_thread_that_waits_for_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let archive = SqliteArchive::open(directory.path().join("archive.db"))
            .await
            .expect("the archive opens");
        let store = archive.review_logs();
        let database = &store.database;
        let log = log("one", 1);
        let gone = KeptReviewLog {
            change: log.change().clone(),
            gone_since: None,
        };
        let saved = while_the_disk_stands_still(database, store.save(&log)).await;
        assert_eq!(saved, Ok(()));
        let noted = while_the_disk_stands_still(database, store.note_gone(&gone)).await;
        assert_eq!(noted, Ok(()));
        let listed = while_the_disk_stands_still(database, store.list()).await;
        assert_eq!(listed.map(|it| it.logs.len()), Ok(1));
        let loaded = while_the_disk_stands_still(database, store.load(log.change())).await;
        assert_eq!(loaded, Ok(Some(log.clone())));
        let emptied = while_the_disk_stands_still(database, store.empty(log.change())).await;
        assert_eq!(emptied, Ok(()));
    }

    #[tokio::test]
    async fn the_log_of_each_change_is_kept_until_it_is_removed_and_a_damaged_one_stays() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("archive.db");
        let archive = SqliteArchive::open(path).await.expect("the archive opens");
        let store = archive.review_logs();
        let (first, last, other) = (log("one", 1), log("one", 2), log("two", 1));
        assert_eq!(store.load(first.change()).await, Ok(None));
        for log in [&first, &other, &last] {
            store.save(log).await.expect("saved");
        }
        assert_eq!(store.load(first.change()).await, Ok(Some(last.clone())));
        let gone = KeptReviewLog {
            change: first.change().clone(),
            gone_since: Some("2026-12-29T14:02:11Z".parse().expect("a moment")),
        };
        store.note_gone(&gone).await.expect("noted");
        // Saving leaves that as it is.
        store.save(&last).await.expect("saved");
        let listed = store.list().await.expect("listed").logs;
        assert_eq!(listed.len(), 2);
        let nothing_waits = |log: &KeptReviewLog| ListedReviewLog {
            log: log.clone(),
            says: Some(ReviewLogSummary::default()),
        };
        assert!(listed.contains(&nothing_waits(&gone)));
        let back = KeptReviewLog {
            gone_since: None,
            ..gone.clone()
        };
        store.note_gone(&back).await.expect("noted");
        assert!(
            store
                .list()
                .await
                .expect("listed")
                .logs
                .contains(&nothing_waits(&back))
        );
        store.note_gone(&gone).await.expect("noted");
        store.empty(last.change()).await.expect("emptied");
        assert_eq!(store.load(last.change()).await, Ok(Some(last.clone())));
        assert!(
            store
                .list()
                .await
                .expect("listed")
                .logs
                .contains(&nothing_waits(&back)),
            "a branch that comes back begins again"
        );
        let never = log("never", 1);
        store.empty(never.change()).await.expect("nothing to do");
        assert_eq!(store.load(never.change()).await, Ok(None));

        let connection = store.database.connect_to_write().await.expect("open");
        let answered = crate::kept_review_log::tests::with_an_answer();
        let answer = "UPDATE review_logs SET root = ?1";
        connection.execute(answer, [answered]).await.expect("kept");
        let one_waits = ListedReviewLog {
            log: back.clone(),
            says: Some(ReviewLogSummary {
                answered: 1,
                ..ReviewLogSummary::default()
            }),
        };
        assert!(
            store
                .list()
                .await
                .expect("listed")
                .logs
                .contains(&one_waits)
        );
        drop(connection);
        store.empty(first.change()).await.expect("emptied");
        let emptied = store.load(first.change()).await.expect("it reads");
        let emptied = emptied.expect("its numbers stay").parts();
        assert_eq!((emptied.last_thread, emptied.last_comment), (4, 6));
        assert_eq!(emptied.threads, []);

        let connection = store.database.connect_to_write().await.expect("open");
        let not_read = ListedReviewLog {
            log: back.clone(),
            says: None,
        };
        let damage = "UPDATE review_logs SET root = '{}'";
        connection.execute(damage, ()).await.expect("damaged");
        drop(connection);
        assert!(store.load(first.change()).await.is_err());
        assert!(store.list().await.expect("listed").logs.contains(&not_read));
        // One that names no change is counted: what it names is not known, so nothing of that is removed.
        let connection = store.database.connect_to_write().await.expect("open");
        let nameless = "INSERT INTO review_logs (repository, branch, root) VALUES ('', '', '{}')";
        connection.execute(nameless, ()).await.expect("damaged");
        drop(connection);
        let listed = store.list().await.expect("listed");
        assert_eq!((listed.logs.len(), listed.nameless), (2, 1));
        store.empty(first.change()).await.expect("removed");
        assert_eq!(store.load(first.change()).await, Ok(None));
    }
}
