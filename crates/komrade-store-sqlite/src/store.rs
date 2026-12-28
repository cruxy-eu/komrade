//! The shared database handle and schema.
//!
//! [`SqliteStore`] owns a [`turso::Database`] handle (cheap to clone — it is an
//! `Arc` inside).  Each repository method opens its own [`turso::Connection`]
//! via [`connect`] so that concurrent callers never share a single connection.
//! Turso defaults to WAL journal mode, which allows readers to proceed
//! concurrently with the single serialized writer.  [`connect`] sets
//! `busy_timeout` so a second writer WAITS for the lock instead of returning
//! `SQLITE_BUSY` — no application-level lock or retry loop is required.

use std::path::{Path, PathBuf};
use std::time::Duration;

use turso::{Builder, Connection, Database};

/// How long a connection waits for a write lock before turso returns
/// `SQLITE_BUSY`.
pub(crate) const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Open a fresh connection with the busy timeout configured.
///
/// Every per-operation connection should be obtained through this helper so
/// that `busy_timeout` is always set.
pub(crate) fn connect(db: &Database) -> Result<Connection, turso::Error> {
    let conn = db.connect()?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    Ok(conn)
}

use crate::issue::SqliteIssueRepository;

/// An error from opening or migrating the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The directory for the database file could not be created.
    #[error("could not create data directory: {0}")]
    CreateDir(std::io::Error),

    /// The database rejected an operation (open, connect, migrate).
    #[error("database error: {0}")]
    Database(String),

    /// Another process has the database open, and one at a time can.
    #[error("another process has `{}` open", database.display())]
    InUse { database: PathBuf },
}

/// A shared handle to komrade's embedded database.
///
/// `SqliteStore` is cheap to clone — the inner [`turso::Database`] is an `Arc`.
/// Each repository derived from this store opens its own connection per
/// operation; turso's WAL mode lets reads and writes proceed without an
/// application-level serialization lock.
#[derive(Clone)]
pub struct SqliteStore {
    db: Database,
}

impl SqliteStore {
    /// Open the database file at `path`, creating its directory and the
    /// schema if absent.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(StoreError::CreateDir)?;
        }
        Self::open_at(path).await
    }

    /// Open the database at `path`.
    ///
    /// Pass `":memory:"` for an ephemeral database (used in tests).
    pub async fn open_at(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path
            .as_ref()
            .to_str()
            .ok_or_else(|| StoreError::Database("database path is not valid UTF-8".into()))?;
        let not_opened = |err: turso::Error| match db_err(err) {
            // Turso says only in words what kept it from locking a file.
            StoreError::Database(said) if said.ends_with("File is locked by another process") => {
                StoreError::InUse {
                    database: path.into(),
                }
            }
            err => err,
        };
        let db = Builder::new_local(path).build().await.map_err(not_opened)?;
        let conn = db.connect().map_err(not_opened)?;
        migrate(&conn).await?;
        drop(conn);
        Ok(Self { db })
    }

    /// A ticket repository over this store's database.
    pub fn issues(&self) -> SqliteIssueRepository {
        SqliteIssueRepository::new(self.db.clone())
    }

    /// A registry of named counters over this store's database.
    pub fn counters(&self) -> crate::counters::SqliteCounters {
        crate::counters::SqliteCounters::new(self.db.clone())
    }
}

/// Map a database error into a [`StoreError`].
fn db_err(err: turso::Error) -> StoreError {
    StoreError::Database(err.to_string())
}

/// Add `column` to `table` in databases created before it existed.
async fn add_column_if_missing(
    conn: &turso::Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), StoreError> {
    let mut rows = conn
        .query(&format!("PRAGMA table_info({table})"), ())
        .await
        .map_err(db_err)?;
    while let Some(row) = rows.next().await.map_err(db_err)? {
        let name = row.get_value(1).map_err(db_err)?;
        if name.as_text().is_some_and(|name| name == column) {
            return Ok(());
        }
    }
    conn.execute(
        &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
        (),
    )
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Create every table if it does not already exist.
async fn migrate(conn: &turso::Connection) -> Result<(), StoreError> {
    conn.execute(
        r#"CREATE TABLE IF NOT EXISTS issues (
            number      INTEGER PRIMARY KEY,
            phase       TEXT NOT NULL,
            title       TEXT NOT NULL,
            description TEXT NOT NULL,
            enabled     INTEGER NOT NULL DEFAULT 0,
            metadata    TEXT NOT NULL DEFAULT '{}'
        )"#,
        (),
    )
    .await
    .map_err(db_err)?;
    add_column_if_missing(conn, "issues", "enabled", "INTEGER NOT NULL DEFAULT 0").await?;
    add_column_if_missing(conn, "issues", "metadata", "TEXT NOT NULL DEFAULT '{}'").await?;
    conn.execute(
        r#"CREATE TABLE IF NOT EXISTS counters (
            name  TEXT PRIMARY KEY,
            value INTEGER NOT NULL
        )"#,
        (),
    )
    .await
    .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use komrade_issue::{IssueNumber, IssueRepository};

    use super::*;

    #[tokio::test]
    async fn opening_an_older_database_adds_the_enabled_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("komrade.db");
        {
            let db = Builder::new_local(path.to_str().unwrap())
                .build()
                .await
                .unwrap();
            let conn = db.connect().unwrap();
            conn.execute(
                "CREATE TABLE issues (number INTEGER PRIMARY KEY, phase TEXT NOT NULL, \
                 title TEXT NOT NULL, description TEXT NOT NULL)",
                (),
            )
            .await
            .unwrap();
            conn.execute(
                "INSERT INTO issues VALUES (1, 'backlog', 'Old issue', '')",
                (),
            )
            .await
            .unwrap();
        }

        let store = SqliteStore::open_at(&path).await.unwrap();
        let issue = store
            .issues()
            .get(&IssueNumber::from(1))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(issue.title.as_str(), "Old issue");
        assert!(!issue.enabled);
        assert_eq!(
            issue.metadata,
            kibernetika_apimachinery::ObjectMeta::default()
        );

        // Opening again is a no-op, not a duplicate-column error.
        SqliteStore::open_at(&path).await.unwrap();
    }
}
