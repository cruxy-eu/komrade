//! A SQLite-backed [`Counters`] registry over a `counters(name, value)` table.

use std::sync::Arc;

use komrade_counter::{Counter, CounterError, Counters};
use tokio::sync::Mutex;
use turso::Connection;

/// A registry of named counters sharing a [`SqliteStore`](crate::SqliteStore)'s connection.
#[derive(Clone)]
pub struct SqliteCounters {
    conn: Arc<Connection>,
    /// Serialization gate shared with all other repositories on the same
    /// [`SqliteStore`].  Turso's connection allows only one active operation at
    /// a time, so every caller must hold this lock while the connection is in
    /// use.
    db_lock: Arc<Mutex<()>>,
}

impl SqliteCounters {
    /// Construct over `conn` and the store-wide `db_lock`. Called by the store.
    pub(crate) fn new(conn: Arc<Connection>, db_lock: Arc<Mutex<()>>) -> Self {
        Self { conn, db_lock }
    }
}

impl Counters for SqliteCounters {
    type Counter = SqliteCounter;

    fn get(&self, name: &str) -> SqliteCounter {
        SqliteCounter {
            conn: Arc::clone(&self.conn),
            name: name.to_string(),
            db_lock: Arc::clone(&self.db_lock),
        }
    }
}

/// One named counter row.
pub struct SqliteCounter {
    conn: Arc<Connection>,
    name: String,
    /// Store-wide serialization gate; see [`SqliteCounters`].
    db_lock: Arc<Mutex<()>>,
}

impl Counter for SqliteCounter {
    async fn next(&self) -> Result<u64, CounterError> {
        // Hold the store-wide lock for the duration of all three statements so
        // that no two tasks interleave their INSERT/UPDATE/SELECT sequences.
        // The turso connection rejects concurrent use entirely, and even with a
        // permissive driver a separate UPDATE then SELECT would have a
        // read-after-write race; the mutex eliminates both problems.
        let _guard = self.db_lock.lock().await;

        // Ensure the row exists at 0 (idempotent).
        self.conn
            .execute(
                "INSERT OR IGNORE INTO counters (name, value) VALUES (?1, 0)",
                [self.name.clone()],
            )
            .await
            .map_err(backend)?;
        // Bump the counter.
        self.conn
            .execute(
                "UPDATE counters SET value = value + 1 WHERE name = ?1",
                [self.name.clone()],
            )
            .await
            .map_err(backend)?;
        // Read back the (now exclusive) new value.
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

    /// Regression test: 50 concurrent `next()` calls must all return distinct
    /// values `1..=50`. A non-atomic bump+read (UPDATE then SELECT) can produce
    /// duplicate values when two tasks interleave between the two statements.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_mints_are_unique() {
        use std::collections::HashSet;
        use std::sync::Arc;

        let store = Arc::new(SqliteStore::open_at(":memory:").await.unwrap());
        const N: usize = 50;

        let handles: Vec<_> = (0..N)
            .map(|_| {
                let store = Arc::clone(&store);
                tokio::spawn(async move { store.counters().get("issue").next().await.unwrap() })
            })
            .collect();

        let mut values = HashSet::new();
        for handle in handles {
            let v = handle.await.unwrap();
            values.insert(v);
        }

        assert_eq!(
            values.len(),
            N,
            "duplicate counter values detected: {values:?}"
        );
        assert_eq!(
            values,
            (1..=(N as u64)).collect::<HashSet<_>>(),
            "counter values are not exactly 1..={N}"
        );
    }
}
