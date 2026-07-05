//! A SQLite-backed [`Counters`] registry over a `counters(name, value)` table.

use komrade_counter::{Counter, CounterError, Counters};
use turso::Database;

/// A registry of named counters backed by a [`turso::Database`].
///
/// Each counter operation opens its own connection; turso's WAL mode serializes
/// concurrent writers at the database level.  When two writers collide, turso
/// returns `Busy`; the counter retries up to [`MAX_ATTEMPTS`] times, yielding
/// cooperatively to the async runtime before each retry so the writer holding
/// the lock can make progress.  No application-level lock is required.
#[derive(Clone)]
pub struct SqliteCounters {
    db: Database,
}

impl SqliteCounters {
    /// Construct over `db`. Called by the store.
    pub(crate) fn new(db: Database) -> Self {
        Self { db }
    }
}

impl Counters for SqliteCounters {
    type Counter = SqliteCounter;

    fn get(&self, name: &str) -> SqliteCounter {
        SqliteCounter {
            db: self.db.clone(),
            name: name.to_string(),
        }
    }
}

/// One named counter row.
pub struct SqliteCounter {
    db: Database,
    name: String,
}

/// Whether a mapped [`CounterError`] wraps a transient lock/busy condition that
/// warrants a retry.
fn is_busy_counter(err: &CounterError) -> bool {
    let CounterError::Backend(msg) = err;
    msg.contains("database is locked") || msg.contains("Busy") || msg.contains("SQLITE_BUSY")
}

/// Maximum number of times [`SqliteCounter::next`] will retry on a busy/locked
/// database before giving up with an error.
const MAX_ATTEMPTS: usize = 256;

/// Cooperatively yield `n` times to the async runtime, runtime-agnostic (no
/// tokio dependency).  Yielding multiple times gives writers holding the lock
/// enough async poll cycles to complete their multi-step operation (connect,
/// INSERT, UPDATE, fetch) before we retry.
async fn yield_n(n: usize) {
    for _ in 0..n {
        let mut yielded = false;
        std::future::poll_fn(|cx| {
            if yielded {
                std::task::Poll::Ready(())
            } else {
                yielded = true;
                cx.waker().wake_by_ref();
                std::task::Poll::Pending
            }
        })
        .await;
    }
}

impl Counter for SqliteCounter {
    async fn next(&self) -> Result<u64, CounterError> {
        let mut last_err = None;
        for _ in 0..MAX_ATTEMPTS {
            match self.try_next().await {
                Ok(v) => return Ok(v),
                Err(e) if is_busy_counter(&e) => {
                    last_err = Some(e);
                    // Yield multiple poll cycles so the writer holding the lock
                    // has time to complete its multi-step async operation before
                    // we retry.
                    yield_n(16).await;
                }
                Err(e) => return Err(e),
            }
        }
        Err(last_err
            .unwrap_or_else(|| CounterError::Backend("counter busy: retries exhausted".into())))
    }
}

impl SqliteCounter {
    /// One attempt at incrementing the counter; returns `Err` if the database
    /// was busy (caller retries) or on a real error.
    async fn try_next(&self) -> Result<u64, CounterError> {
        let conn = self.db.connect().map_err(backend)?;

        // Ensure the row exists at 0 (idempotent — safe under concurrent mints).
        conn.execute(
            "INSERT OR IGNORE INTO counters (name, value) VALUES (?1, 0)",
            [self.name.clone()],
        )
        .await
        .map_err(backend)?;

        // Atomically increment and return the new value in one statement.
        // `UPDATE ... RETURNING` is supported by turso 0.6.1 (libSQL parser
        // has the RETURNING clause).  Each mint runs on its own connection;
        // WAL serializes the concurrent writes so every call sees its own
        // distinct post-increment value.  When two writers collide the
        // second receives a Busy error; the outer `next()` loop retries.
        let mut rows = conn
            .query(
                "UPDATE counters SET value = value + 1 WHERE name = ?1 RETURNING value",
                [self.name.clone()],
            )
            .await
            .map_err(backend)?;

        let row = rows
            .next()
            .await
            .map_err(backend)?
            .ok_or_else(|| CounterError::Backend("counter row missing after UPDATE".into()))?;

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
    /// values `1..=50`. The atomic `UPDATE ... RETURNING` combined with
    /// retry-on-busy guarantees each mint sees its own post-increment value even
    /// under concurrent writers.
    ///
    /// Uses a temporary file rather than `:memory:` because SQLite in-memory
    /// databases do not support WAL mode; a file database exercises the full
    /// WAL-backed concurrent-write path.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_mints_are_unique() {
        use std::collections::HashSet;
        use std::sync::Arc;

        let tmp = tempfile::NamedTempFile::new().unwrap();
        let store = Arc::new(SqliteStore::open_at(tmp.path()).await.unwrap());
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
