//! The connections to the database of the archive.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use tokio::sync::{Mutex, OwnedMutexGuard};
use turso::{Connection, Database, IntoParams, Row};

/// The open database, as the stores of the archive share it. A clone is the same one, and queues with it.
///
/// One connection at a time writes to a database, whichever its table. Turso refuses another one at once, and one that
/// it lets wait asks again and again without a pause, so the writers queue here. This process alone has the database
/// open, so a writer whose turn it is meets no lock. A connection that reads waits for nobody that writes.
#[derive(Clone)]
pub(crate) struct SharedDatabase {
    database: Database,
    turns: Arc<Mutex<()>>,
}

impl SharedDatabase {
    pub(crate) fn new(database: Database) -> Self {
        Self {
            database,
            turns: Arc::default(),
        }
    }

    /// A connection to read with.
    pub(crate) fn connect(&self) -> turso::Result<Connection> {
        self.database.connect()
    }

    /// A connection to write with, once every writer that asked before is done. Whoever holds one and asks for another
    /// waits for ever.
    pub(crate) async fn connect_to_write(&self) -> turso::Result<WritingConnection> {
        let turn = Arc::clone(&self.turns).lock_owned().await;
        Ok(WritingConnection {
            connection: self.connect()?,
            _turn: turn,
        })
    }
}

/// Why nothing more comes of `error`, when the file itself is damaged: it says the same each time, until a copy is put
/// back. Any other error may be over the next time.
pub(crate) fn damage(error: &turso::Error) -> Option<String> {
    let is_damage = matches!(error, turso::Error::Corrupt(_) | turso::Error::NotAdb(_));
    is_damage.then(|| format!("the file of the archive is damaged: {error}"))
}

/// The first row that `query` selects, of a statement that is read to its end.
///
/// Turso counts the first statement that reads in a transaction begun without a lock (`BEGIN DEFERRED`) as the one that
/// owns it, and rolls the whole transaction back when that statement is dropped with a row left to read, or before it
/// said that there is none. What is read after it no longer belongs together then, and the commit fails.
pub(crate) async fn first_row(
    connection: &Connection,
    query: &str,
    values: impl IntoParams,
) -> turso::Result<Option<Row>> {
    let mut rows = connection.query(query, values).await?;
    let first = rows.next().await?;
    while rows.next().await?.is_some() {}
    Ok(first)
}

/// The one connection that writes, until it is dropped.
pub(crate) struct WritingConnection {
    // Dropped before the turn ends, which lets go of the lock of a write that was cut off.
    connection: Connection,
    _turn: OwnedMutexGuard<()>,
}

impl Deref for WritingConnection {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        &self.connection
    }
}

impl DerefMut for WritingConnection {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.connection
    }
}

#[cfg(test)]
mod tests {
    use turso::Builder;
    use turso::transaction::TransactionBehavior;

    use super::*;

    async fn database(directory: &tempfile::TempDir) -> SharedDatabase {
        let path = directory.path().join("numbers.db");
        let builder = Builder::new_local(path.to_str().expect("a path of text"));
        let database = SharedDatabase::new(builder.build().await.expect("a database"));
        let connection = database.connect().expect("a connection");
        for statement in [
            "CREATE TABLE numbers (number INTEGER PRIMARY KEY)",
            "INSERT INTO numbers VALUES (1), (2), (3)",
        ] {
            connection.execute(statement, ()).await.expect("written");
        }
        database
    }

    async fn count(connection: &Connection) -> i64 {
        let count = first_row(connection, "SELECT COUNT(*) FROM numbers", ()).await;
        let row = count.expect("read").expect("a row");
        row.get(0).expect("a number")
    }

    #[tokio::test]
    async fn the_first_row_leaves_the_transaction_it_is_read_in() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let database = database(&directory).await;
        let mut reading = database.connect().expect("a connection");
        let transaction = reading.transaction().await.expect("a transaction");

        let first = first_row(&transaction, "SELECT number FROM numbers", ()).await;
        let writing = database.connect_to_write().await.expect("a connection");
        let written = writing.execute("INSERT INTO numbers VALUES (4)", ()).await;

        assert_eq!(first.unwrap().unwrap().get::<i64>(0).unwrap(), 1);
        assert_eq!(written.expect("written"), 1);
        assert_eq!(count(&transaction).await, 3, "it reads what was there");
        transaction.commit().await.expect("it is still there");
    }

    /// Every store that writes several statements together relies on it: what is written after a read that was left
    /// is still in the transaction, and goes with it.
    #[tokio::test]
    async fn a_read_that_is_left_half_way_does_not_end_a_transaction_that_writes() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let database = database(&directory).await;
        for (commits, then) in [(false, 3), (true, 4)] {
            let mut writing = database.connect_to_write().await.expect("a connection");
            let transaction = writing
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .await
                .expect("a transaction");
            let mut rows = transaction
                .query("SELECT number FROM numbers", ())
                .await
                .expect("read");
            assert!(rows.next().await.expect("read").is_some());
            drop(rows);
            let written = transaction.execute("INSERT INTO numbers VALUES (4)", ());
            written.await.expect("written");

            let ended = if commits {
                transaction.commit().await
            } else {
                transaction.rollback().await
            };

            ended.expect("the transaction was still there");
            drop(writing);
            let reading = database.connect().expect("a connection");
            assert_eq!(count(&reading).await, then);
        }
    }
}
