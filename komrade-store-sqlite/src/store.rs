//! The shared database handle and schema.
//!
//! [`SqliteStore`] owns a single connection and the schema; repositories are
//! cheap handles derived from it (e.g. [`SqliteStore::tickets`]), so several
//! repositories read and write the same database over the same connection.

use std::path::Path;
use std::sync::Arc;

use tokio::sync::Mutex;
use turso::{Builder, Connection};

use crate::issue::SqliteIssueRepository;

/// An error from opening or migrating the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// No XDG data directory could be located.
    #[error("no data directory available")]
    NoDataDir,

    /// The directory for the database file could not be created.
    #[error("could not create data directory: {0}")]
    CreateDir(std::io::Error),

    /// The database rejected an operation (open, connect, migrate).
    #[error("database error: {0}")]
    Database(String),
}

/// A shared handle to komrade's embedded database.
///
/// The underlying turso connection rejects concurrent access ("concurrent use
/// forbidden"), so all callers that share the same [`SqliteStore`] must
/// serialize their operations through [`SqliteStore::db_lock`].
#[derive(Clone)]
pub struct SqliteStore {
    conn: Arc<Connection>,
    /// Single serialization gate shared across all repositories derived from
    /// this store.
    ///
    /// Turso's in-process SQLite connection permits only one active operation
    /// at a time.  Repositories clone this `Arc` and hold the guard for the
    /// duration of each database operation.
    pub(crate) db_lock: Arc<Mutex<()>>,
}

impl SqliteStore {
    /// Open the database at komrade's default location, creating the directory
    /// and schema if absent.
    ///
    /// The file lives next to the session registry, under
    /// `<data dir>/komrade/komrade.db`.
    pub async fn open() -> Result<Self, StoreError> {
        let dir = dirs::data_dir()
            .ok_or(StoreError::NoDataDir)?
            .join("komrade");
        std::fs::create_dir_all(&dir).map_err(StoreError::CreateDir)?;
        Self::open_at(dir.join("komrade.db")).await
    }

    /// Open the database at `path`.
    ///
    /// Pass `":memory:"` for an ephemeral database (used in tests).
    pub async fn open_at(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path
            .as_ref()
            .to_str()
            .ok_or_else(|| StoreError::Database("database path is not valid UTF-8".into()))?;
        let db = Builder::new_local(path).build().await.map_err(db_err)?;
        let conn = db.connect().map_err(db_err)?;
        migrate(&conn).await?;
        Ok(Self {
            conn: Arc::new(conn),
            db_lock: Arc::new(Mutex::new(())),
        })
    }

    /// A ticket repository over this store's connection.
    pub fn issues(&self) -> SqliteIssueRepository {
        SqliteIssueRepository::new(Arc::clone(&self.conn))
    }

    /// A registry of named counters over this store's connection.
    pub fn counters(&self) -> crate::counters::SqliteCounters {
        crate::counters::SqliteCounters::new(Arc::clone(&self.conn), Arc::clone(&self.db_lock))
    }
}

/// Map a database error into a [`StoreError`].
fn db_err(err: turso::Error) -> StoreError {
    StoreError::Database(err.to_string())
}

/// Create every table if it does not already exist.
async fn migrate(conn: &Connection) -> Result<(), StoreError> {
    conn.execute(
        r#"CREATE TABLE IF NOT EXISTS issues (
            number      INTEGER PRIMARY KEY,
            phase       TEXT NOT NULL,
            title       TEXT NOT NULL,
            description TEXT NOT NULL
        )"#,
        (),
    )
    .await
    .map_err(db_err)?;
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
