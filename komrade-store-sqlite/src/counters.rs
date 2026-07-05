//! A SQLite-backed [`Counters`] registry over a `counters(name, value)` table.

use std::sync::Arc;

use komrade_counter::{Counter, CounterError, Counters};
use turso::Connection;

/// A registry of named counters sharing a [`SqliteStore`](crate::SqliteStore)'s connection.
#[derive(Clone)]
pub struct SqliteCounters {
    conn: Arc<Connection>,
}

impl SqliteCounters {
    /// Construct over `conn`. Called by the store.
    pub(crate) fn new(conn: Arc<Connection>) -> Self {
        Self { conn }
    }
}

impl Counters for SqliteCounters {
    type Counter = SqliteCounter;

    fn get(&self, name: &str) -> SqliteCounter {
        SqliteCounter {
            conn: Arc::clone(&self.conn),
            name: name.to_string(),
        }
    }
}

/// One named counter row.
pub struct SqliteCounter {
    conn: Arc<Connection>,
    name: String,
}

impl Counter for SqliteCounter {
    async fn next(&self) -> Result<u64, CounterError> {
        // Ensure the row exists at 0, bump it, then read it back. The shared
        // connection serializes these, so the read reflects this bump.
        self.conn
            .execute(
                "INSERT OR IGNORE INTO counters (name, value) VALUES (?1, 0)",
                [self.name.clone()],
            )
            .await
            .map_err(backend)?;
        self.conn
            .execute(
                "UPDATE counters SET value = value + 1 WHERE name = ?1",
                [self.name.clone()],
            )
            .await
            .map_err(backend)?;
        let mut rows = self
            .conn
            .query(
                "SELECT value FROM counters WHERE name = ?1",
                [self.name.clone()],
            )
            .await
            .map_err(backend)?;
        let row = rows
            .next()
            .await
            .map_err(backend)?
            .ok_or_else(|| CounterError::Backend("counter row missing".into()))?;
        let value = *row
            .get_value(0)
            .map_err(backend)?
            .as_integer()
            .ok_or_else(|| CounterError::Backend("counter is not an integer".into()))?;
        Ok(value as u64)
    }
}

/// Map a database error into a [`CounterError`].
fn backend(err: turso::Error) -> CounterError {
    CounterError::Backend(err.to_string())
}

#[cfg(test)]
mod tests {
    use komrade_counter::{Counter, Counters};

    use crate::SqliteStore;

    #[tokio::test]
    async fn named_counter_increments_from_one() {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let issue = store.counters().get("issue");
        assert_eq!(issue.next().await.unwrap(), 1);
        assert_eq!(issue.next().await.unwrap(), 2);
    }

    #[tokio::test]
    async fn counters_are_independent_by_name() {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let counters = store.counters();
        assert_eq!(counters.get("a").next().await.unwrap(), 1);
        assert_eq!(counters.get("b").next().await.unwrap(), 1);
        assert_eq!(counters.get("a").next().await.unwrap(), 2);
    }
}
