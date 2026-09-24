//! An [`IssueRepository`] over a shared database handle.

use chrono::{DateTime, Utc};
use kibernetika_apimachinery::{Finalizer, ObjectMeta};
use komrade_issue::{Issue, IssueNumber, IssueRepository, IssueRepositoryError, IssueTitle};
use komrade_workflow::PhaseId;
use serde::{Deserialize, Serialize};
use turso::Database;

const COLUMNS: &str = "number, phase, title, description, enabled, metadata";

/// An issue repository that opens a fresh connection per operation.
#[derive(Clone)]
pub struct SqliteIssueRepository {
    db: Database,
}

impl SqliteIssueRepository {
    /// Construct a repository over `db`. Called by the store.
    pub(crate) fn new(db: Database) -> Self {
        Self { db }
    }
}

impl IssueRepository for SqliteIssueRepository {
    async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError> {
        let conn = crate::connect(&self.db).map_err(backend)?;
        let mut rows = conn
            .query(&format!("SELECT {COLUMNS} FROM issues"), ())
            .await
            .map_err(backend)?;
        let mut issues = Vec::new();
        while let Some(row) = rows.next().await.map_err(backend)? {
            issues.push(row_to_issue(&row)?);
        }
        Ok(issues)
    }

    async fn get(&self, number: &IssueNumber) -> Result<Option<Issue>, IssueRepositoryError> {
        let conn = crate::connect(&self.db).map_err(backend)?;
        let mut rows = conn
            .query(
                &format!("SELECT {COLUMNS} FROM issues WHERE number = ?1"),
                [number.value() as i64],
            )
            .await
            .map_err(backend)?;
        match rows.next().await.map_err(backend)? {
            Some(row) => Ok(Some(row_to_issue(&row)?)),
            None => Ok(None),
        }
    }

    async fn save(&self, issue: Issue) -> Result<(), IssueRepositoryError> {
        let metadata = serde_json::to_string(&ObjectMetaRow::from(&issue.metadata))
            .map_err(|e| IssueRepositoryError::Backend(format!("cannot store metadata: {e}")))?;
        let conn = crate::connect(&self.db).map_err(backend)?;
        conn.execute(
            &format!("INSERT OR REPLACE INTO issues ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6)"),
            (
                issue.number.value() as i64,
                issue.phase.as_str().to_string(),
                String::from(issue.title),
                issue.description,
                i64::from(issue.enabled),
                metadata,
            ),
        )
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn remove(&self, number: &IssueNumber) -> Result<(), IssueRepositoryError> {
        let conn = crate::connect(&self.db).map_err(backend)?;
        let affected = conn
            .execute(
                "DELETE FROM issues WHERE number = ?1",
                [number.value() as i64],
            )
            .await
            .map_err(backend)?;
        ensure_found(affected)
    }
}

/// How [`ObjectMeta`] is stored: one JSON column. The domain type stays free of
/// serde; this row type is the store's own.
#[derive(Serialize, Deserialize)]
struct ObjectMetaRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deletion_timestamp: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    finalizers: Vec<String>,
}

impl From<&ObjectMeta> for ObjectMetaRow {
    fn from(metadata: &ObjectMeta) -> Self {
        Self {
            deletion_timestamp: metadata.deletion_timestamp,
            finalizers: metadata
                .finalizers
                .iter()
                .map(|f| f.as_str().to_string())
                .collect(),
        }
    }
}

impl From<ObjectMetaRow> for ObjectMeta {
    fn from(row: ObjectMetaRow) -> Self {
        Self {
            deletion_timestamp: row.deletion_timestamp,
            finalizers: row.finalizers.into_iter().map(Finalizer::new).collect(),
        }
    }
}

/// Map any database error into a backend error.
fn backend(err: turso::Error) -> IssueRepositoryError {
    IssueRepositoryError::Backend(err.to_string())
}

/// `NotFound` when a write touched no rows, otherwise `Ok`.
fn ensure_found(affected: u64) -> Result<(), IssueRepositoryError> {
    if affected == 0 {
        Err(IssueRepositoryError::NotFound)
    } else {
        Ok(())
    }
}

/// Read a text column, erroring if it is missing or not text.
fn text(row: &turso::Row, idx: usize) -> Result<String, IssueRepositoryError> {
    row.get_value(idx)
        .map_err(backend)?
        .as_text()
        .cloned()
        .ok_or_else(|| IssueRepositoryError::Backend(format!("column {idx} is not text")))
}

/// Read an integer column, erroring if it is missing or not an integer.
fn integer(row: &turso::Row, idx: usize) -> Result<i64, IssueRepositoryError> {
    row.get_value(idx)
        .map_err(backend)?
        .as_integer()
        .copied()
        .ok_or_else(|| IssueRepositoryError::Backend(format!("column {idx} is not an integer")))
}

/// Read an integer column as an [`IssueNumber`].
fn issue_number(row: &turso::Row, idx: usize) -> Result<IssueNumber, IssueRepositoryError> {
    Ok(IssueNumber::from(integer(row, idx)? as u64))
}

/// Rebuild an [`Issue`] from a result row.
fn row_to_issue(row: &turso::Row) -> Result<Issue, IssueRepositoryError> {
    let title = IssueTitle::try_from(text(row, 2)?).map_err(|e| {
        IssueRepositoryError::Backend(format!("stored title is invalid (data corruption): {e}"))
    })?;
    let metadata: ObjectMetaRow = serde_json::from_str(&text(row, 5)?)
        .map_err(|e| IssueRepositoryError::Backend(format!("stored metadata is invalid: {e}")))?;
    let mut issue = Issue::new(issue_number(row, 0)?, PhaseId::from(text(row, 1)?), title)
        .description(text(row, 3)?)
        .enabled(integer(row, 4)? != 0);
    issue.metadata = metadata.into();
    Ok(issue)
}

#[cfg(test)]
mod tests {
    use komrade_issue::IssueRepository;

    use crate::SqliteStore;

    use super::*;

    fn issue(number: u64) -> Issue {
        Issue::new(
            IssueNumber::from(number),
            PhaseId::new("backlog"),
            IssueTitle::new("First").unwrap(),
        )
        .description("desc")
    }

    async fn seeded() -> SqliteIssueRepository {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let repo = store.issues();
        repo.save(issue(1)).await.unwrap();
        repo
    }

    #[tokio::test]
    async fn create_then_list_and_get() {
        let repo = seeded().await;
        let all = repo.list().await.unwrap();
        assert_eq!(all.len(), 1);
        let got = repo.get(&IssueNumber::from(1)).await.unwrap().unwrap();
        assert_eq!(got.title.as_str(), "First");
        assert_eq!(got.number, IssueNumber::from(1));
        assert_eq!(got.phase, PhaseId::new("backlog"));
    }

    #[tokio::test]
    async fn get_missing_is_none() {
        let repo = seeded().await;
        assert!(repo.get(&IssueNumber::from(999)).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn save_updates_an_existing_issue() {
        let repo = seeded().await;
        let mut moved = repo.get(&IssueNumber::from(1)).await.unwrap().unwrap();
        moved.phase = PhaseId::new("coding");
        repo.save(moved).await.unwrap();
        let got = repo.get(&IssueNumber::from(1)).await.unwrap().unwrap();
        assert_eq!(got.phase, PhaseId::new("coding"));
        assert_eq!(repo.list().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn two_repositories_share_one_connection() {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let writer = store.issues();
        let reader = store.issues();
        writer.save(issue(7)).await.unwrap();
        // The second repository sees the first's write: same database, WAL mode.
        assert!(reader.get(&IssueNumber::from(7)).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn enabled_round_trips() {
        let repo = seeded().await;
        let mut issue = repo.get(&IssueNumber::from(1)).await.unwrap().unwrap();
        issue.enable();
        repo.save(issue).await.unwrap();
        let got = repo.get(&IssueNumber::from(1)).await.unwrap().unwrap();
        assert!(got.enabled);
    }

    #[tokio::test]
    async fn metadata_round_trips() {
        let repo = seeded().await;
        let mut issue = repo.get(&IssueNumber::from(1)).await.unwrap().unwrap();
        issue
            .metadata
            .add_finalizer(Finalizer::new("komrade.io/session"));
        issue
            .metadata
            .delete(DateTime::from_timestamp(1_700_000_000, 0).unwrap());
        repo.save(issue.clone()).await.unwrap();

        let got = repo.get(&IssueNumber::from(1)).await.unwrap().unwrap();
        assert_eq!(got.metadata, issue.metadata);
    }

    #[tokio::test]
    async fn remove_deletes() {
        let repo = seeded().await;
        repo.remove(&IssueNumber::from(1)).await.unwrap();
        assert!(repo.list().await.unwrap().is_empty());
    }
}
