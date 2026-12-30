//! The questions of a daemon, in the table `questions`: one row for each question.

use komrade_kernel::QuestionId;
use komrade_questions::{
    KeptQuestion, LoadedQuestions, LogPage, LogRow, QuestionStore, QuestionStoreError,
};
use turso::{Connection, IntoParams, Row};

use crate::connection::{SharedDatabase, first_row};
use crate::kept_question::{self, QuestionRow, WAITS_TO_BE_TOLD};

/// [`QuestionStore`] in the database of the archive: one row for each question.
///
/// A save replaces its row whole, in one statement. A clone is the same store.
#[derive(Clone)]
pub struct SqliteQuestionStore {
    database: SharedDatabase,
}

impl SqliteQuestionStore {
    pub(crate) fn new(database: SharedDatabase) -> Self {
        Self { database }
    }
}

fn failed(reason: impl ToString) -> QuestionStoreError {
    QuestionStoreError {
        reason: reason.to_string(),
    }
}

/// The text in the column `index`, when it is one: a file that was damaged can have anything there.
fn text(row: &Row, index: usize) -> Result<Option<String>, QuestionStoreError> {
    let value = row.get_value(index).map_err(failed)?;
    Ok(value.as_text().cloned())
}

/// The questions that `after` selects with `values`, in its order, each with why it is none when it is none. One without
/// an ID is nobody's, and is left out.
async fn questions(
    connection: &Connection,
    after: &str,
    values: impl IntoParams,
) -> Result<Vec<(QuestionId, Result<KeptQuestion, String>)>, QuestionStoreError> {
    let query = format!("SELECT id, over_at, question FROM questions {after}");
    let mut rows = connection.query(&query, values).await.map_err(failed)?;
    let mut questions = Vec::new();
    while let Some(row) = rows.next().await.map_err(failed)? {
        let id = text(&row, 0)?.and_then(|id| QuestionId::new(&id).ok());
        let Some(id) = id else {
            tracing::warn!("a question whose ID cannot be read is left out");
            continue;
        };
        let read = match text(&row, 2)? {
            None => Err("it is kept as no text".to_owned()),
            Some(question) => {
                let over_at = text(&row, 1)?;
                let row = QuestionRow { over_at, question };
                kept_question::read(id.clone(), &row).map_err(|error| error.to_string())
            }
        };
        questions.push((id, read));
    }
    Ok(questions)
}

fn limit(most: usize) -> i64 {
    i64::try_from(most).unwrap_or(i64::MAX)
}

/// When the question `id` ended, as its column has it. `None` when it is not in the log.
async fn over_at(
    connection: &Connection,
    id: &QuestionId,
) -> Result<Option<String>, QuestionStoreError> {
    let query = "SELECT over_at FROM questions WHERE id = ?1";
    let row = first_row(connection, query, [id.as_str()]).await;
    match row.map_err(failed)? {
        None => Ok(None),
        Some(row) => text(&row, 0),
    }
}

fn row_of_the_log((id, read): (QuestionId, Result<KeptQuestion, String>)) -> LogRow {
    match read {
        Ok(KeptQuestion::Over(over)) => LogRow::Over(Box::new(over)),
        // It has a moment at which it ended, so it reads as one that is over or not at all.
        Ok(KeptQuestion::Open { .. }) => LogRow::Unreadable {
            id,
            reason: "it is not over".to_owned(),
        },
        Err(reason) => LogRow::Unreadable { id, reason },
    }
}

/// The last first, and of two that ended in one moment the later ID.
const LAST_FIRST: &str = "ORDER BY over_at DESC, id DESC";

impl QuestionStore for SqliteQuestionStore {
    async fn load(&self, over: usize) -> Result<LoadedQuestions, QuestionStoreError> {
        let mut connection = self.database.connect().map_err(failed)?;
        // What is read belongs together, whatever is written meanwhile.
        let transaction = connection.transaction().await.map_err(failed)?;
        let open = questions(&transaction, "WHERE over_at IS NULL", ()).await?;
        let last = format!("WHERE over_at IS NOT NULL {LAST_FIRST} LIMIT ?1");
        let last = questions(&transaction, &last, [limit(over)]).await?;
        // They have no column of their own: a daemon starts once, and reads each of them for it.
        let waits = "WHERE over_at IS NOT NULL AND instr(question, ?1) > 0";
        let mut waits = questions(&transaction, waits, [WAITS_TO_BE_TOLD]).await?;
        waits.retain(|(id, _)| last.iter().all(|(it, _)| it != id));
        transaction.commit().await.map_err(failed)?;
        let mut loaded = LoadedQuestions::default();
        for (id, read) in open {
            match read {
                Ok(question) => loaded.questions.push(question),
                Err(reason) => {
                    tracing::warn!(%id, reason, "an open question cannot be read");
                    loaded.unreadable.push(id);
                }
            }
        }
        let over = last.into_iter().chain(waits);
        loaded
            .questions
            .extend(over.filter_map(|(_, read)| read.ok()));
        Ok(loaded)
    }

    async fn save(&self, question: &KeptQuestion) -> Result<(), QuestionStoreError> {
        let row = kept_question::write(question).map_err(failed)?;
        let id = question.question().id.as_str();
        let connection = self.database.connect_to_write().await.map_err(failed)?;
        let saved = connection.execute(
            "INSERT INTO questions (id, over_at, question) VALUES (?1, ?2, ?3) \
             ON CONFLICT(id) DO UPDATE SET over_at = excluded.over_at, question = excluded.question",
            (id, row.over_at, row.question),
        );
        saved.await.map_err(failed)?;
        Ok(())
    }

    async fn one(&self, id: &QuestionId) -> Result<Option<LogRow>, QuestionStoreError> {
        let connection = self.database.connect().map_err(failed)?;
        let it = "WHERE id = ?1 AND over_at IS NOT NULL";
        let found = questions(&connection, it, [id.as_str()]).await?;
        Ok(found.into_iter().next().map(row_of_the_log))
    }

    async fn page(
        &self,
        before: Option<&QuestionId>,
        most: usize,
    ) -> Result<Option<LogPage>, QuestionStoreError> {
        let mut connection = self.database.connect().map_err(failed)?;
        // As in `load`.
        let transaction = connection.transaction().await.map_err(failed)?;
        // One more says whether there are older ones.
        let one_more = limit(most.saturating_add(1));
        let found = match before {
            None => {
                let last = format!("WHERE over_at IS NOT NULL {LAST_FIRST} LIMIT ?1");
                questions(&transaction, &last, [one_more]).await?
            }
            Some(before) => {
                let Some(at) = over_at(&transaction, before).await? else {
                    return Ok(None);
                };
                let next = format!(
                    "WHERE over_at <= ?1 AND (over_at < ?1 OR id < ?2) {LAST_FIRST} LIMIT ?3"
                );
                let values = (at, before.as_str(), one_more);
                questions(&transaction, &next, values).await?
            }
        };
        transaction.commit().await.map_err(failed)?;
        let rows = found.into_iter().map(row_of_the_log).collect();
        Ok(Some(LogPage::first(most, rows)))
    }
}

#[cfg(test)]
mod tests {
    use komrade_questions::QuestionStores;
    use komrade_questions_conformance::{StoreUnderTest, examples};
    use tempfile::TempDir;

    use super::*;
    use crate::SqliteArchive;

    /// An archive in a temporary directory of its own.
    struct InArchive {
        archive: SqliteArchive,
        directory: TempDir,
    }

    impl StoreUnderTest for InArchive {
        type Store = SqliteQuestionStore;

        async fn new() -> Self {
            let directory = tempfile::tempdir().expect("a temporary directory");
            let database = directory.path().join("archive.db");
            let archive = SqliteArchive::open(database).await.expect("it opens");
            Self { archive, directory }
        }

        fn store(&self) -> &SqliteQuestionStore {
            self.archive.questions()
        }

        async fn damage(&self, id: &QuestionId) {
            let damage = format!("UPDATE questions SET question = x'00' WHERE id = '{id}'");
            let connection = self.store().database.connect().expect("a connection");
            connection.execute(&damage, ()).await.expect("written");
        }
    }

    #[tokio::test]
    async fn the_questions_in_the_archive_pass_what_every_store_of_them_does() {
        komrade_questions_conformance::check::<InArchive>().await;
    }

    #[tokio::test]
    async fn the_questions_are_there_once_the_archive_is_opened_again() {
        let InArchive { archive, directory } = InArchive::new().await;
        for question in examples() {
            archive.questions().save(&question).await.unwrap();
        }
        let before = archive.questions().load(10).await;
        drop(archive);

        let again = SqliteArchive::open(directory.path().join("archive.db")).await;

        let kept = again.expect("it opens").questions().load(10).await;
        assert!(
            kept.as_ref()
                .is_ok_and(|kept| kept.questions.len() == examples().len())
        );
        assert_eq!(kept, before);
    }
}
