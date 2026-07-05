//! An [`IssueRepository`] over a shared database connection.

use std::sync::Arc;

use komrade_issue::{Issue, IssueRepository, IssueRepositoryError};
use komrade_kernel::{IssueId, PhaseId};
use turso::Connection;

/// An issue repository sharing a [`SqliteStore`](crate::SqliteStore)'s connection.
#[derive(Clone)]
pub struct SqliteIssueRepository {
    conn: Arc<Connection>,
}

impl SqliteIssueRepository {
    /// Construct a repository over `conn`. Called by the store.
    pub(crate) fn new(conn: Arc<Connection>) -> Self {
        Self { conn }
    }
}

impl IssueRepository for SqliteIssueRepository {
    async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError> {
        let mut rows = self
            .conn
            .query(
                "SELECT id, number, phase, title, description FROM issues",
                (),
            )
            .await
            .map_err(backend)?;
        let mut issues = Vec::new();
        while let Some(row) = rows.next().await.map_err(backend)? {
            issues.push(row_to_issue(&row)?);
        }
        Ok(issues)
    }

    async fn get(&self, id: &IssueId) -> Result<Option<Issue>, IssueRepositoryError> {
        let mut rows = self
            .conn
            .query(
                "SELECT id, number, phase, title, description FROM issues WHERE id = ?1",
                [id.as_str()],
            )
            .await
            .map_err(backend)?;
        match rows.next().await.map_err(backend)? {
            Some(row) => Ok(Some(row_to_issue(&row)?)),
            None => Ok(None),
        }
    }

    async fn create(&self, issue: Issue) -> Result<(), IssueRepositoryError> {
        self.conn
            .execute(
                "INSERT INTO issues (id, number, phase, title, description) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (
                    issue.id.as_str().to_string(),
                    issue.number as i64,
                    issue.phase.as_str().to_string(),
                    issue.title,
                    issue.description,
                ),
            )
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn move_to(&self, id: &IssueId, phase: PhaseId) -> Result<(), IssueRepositoryError> {
        let affected = self
            .conn
            .execute(
                "UPDATE issues SET phase = ?1 WHERE id = ?2",
                (phase.as_str().to_string(), id.as_str().to_string()),
            )
            .await
            .map_err(backend)?;
        ensure_found(affected)
    }

    async fn remove(&self, id: &IssueId) -> Result<(), IssueRepositoryError> {
        let affected = self
            .conn
            .execute("DELETE FROM issues WHERE id = ?1", [id.as_str()])
            .await
            .map_err(backend)?;
        ensure_found(affected)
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

/// Read an integer column as a `u64`.
fn number(row: &turso::Row, idx: usize) -> Result<u64, IssueRepositoryError> {
    let n = *row
        .get_value(idx)
        .map_err(backend)?
        .as_integer()
        .ok_or_else(|| IssueRepositoryError::Backend(format!("column {idx} is not an integer")))?;
    Ok(n as u64)
}

/// Rebuild an [`Issue`] from a result row.
fn row_to_issue(row: &turso::Row) -> Result<Issue, IssueRepositoryError> {
    Ok(Issue {
        id: IssueId::from(text(row, 0)?),
        number: number(row, 1)?,
        phase: PhaseId::from(text(row, 2)?),
        title: text(row, 3)?,
        description: text(row, 4)?,
    })
}

#[cfg(test)]
mod tests {
    use komrade_issue::IssueRepository;

    use crate::SqliteStore;

    use super::*;

    fn issue(id: &str, number: u64) -> Issue {
        Issue {
            id: IssueId::from(id),
            number,
            phase: PhaseId::new("backlog"),
            title: "First".into(),
            description: "desc".into(),
        }
    }

    async fn seeded() -> SqliteIssueRepository {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let repo = store.issues();
        repo.create(issue("t1", 1)).await.unwrap();
        repo
    }

    #[tokio::test]
    async fn create_then_list_and_get() {
        let repo = seeded().await;
        let all = repo.list().await.unwrap();
        assert_eq!(all.len(), 1);
        let got = repo.get(&IssueId::from("t1")).await.unwrap().unwrap();
        assert_eq!(got.title, "First");
        assert_eq!(got.number, 1);
        assert_eq!(got.phase, PhaseId::new("backlog"));
    }

    #[tokio::test]
    async fn get_missing_is_none() {
        let repo = seeded().await;
        assert!(repo.get(&IssueId::from("nope")).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn move_to_changes_phase() {
        let repo = seeded().await;
        repo.move_to(&IssueId::from("t1"), PhaseId::new("coding"))
            .await
            .unwrap();
        let got = repo.get(&IssueId::from("t1")).await.unwrap().unwrap();
        assert_eq!(got.phase, PhaseId::new("coding"));
    }

    #[tokio::test]
    async fn two_repositories_share_one_connection() {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let writer = store.issues();
        let reader = store.issues();
        writer.create(issue("shared", 7)).await.unwrap();
        // The second repository sees the first's write: same connection, same db.
        assert!(
            reader
                .get(&IssueId::from("shared"))
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn remove_deletes() {
        let repo = seeded().await;
        repo.remove(&IssueId::from("t1")).await.unwrap();
        assert!(repo.list().await.unwrap().is_empty());
    }
}
