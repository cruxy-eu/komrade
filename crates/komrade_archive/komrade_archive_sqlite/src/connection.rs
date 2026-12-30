//! The connections to the database of the archive.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, PoisonError};

use tokio::runtime::Handle;
use tokio::sync::{Mutex, OwnedMutexGuard, oneshot};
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
    #[cfg(test)]
    pub(crate) disk: tests::Disk,
}

impl SharedDatabase {
    pub(crate) fn new(database: Database) -> Self {
        Self {
            database,
            turns: Arc::default(),
            #[cfg(test)]
            disk: tests::Disk::default(),
        }
    }

    /// Does `work`, which only reads, with a connection of its own. Whoever waits for it holds up no thread, though a read
    /// blocks the one it is on.
    pub(crate) async fn read<T, W>(&self, work: W) -> turso::Result<T>
    where
        T: Send + 'static,
        W: AsyncFnOnce(&mut Connection) -> T + Send + 'static,
    {
        let database = self.clone();
        on_the_pool(move |runtime| {
            let mut connection = database.connect()?;
            Ok(runtime.block_on(work(&mut connection)))
        })
        .await
    }

    /// Does the whole `work` with the one connection that writes, once every writer that asked before is done. Whoever
    /// waits for it holds up no thread. What has begun is done to its end, also when nobody waits for it any more. A `work`
    /// that asks for another connection to write with waits for ever.
    ///
    /// It is one job, and not one for each statement: a daemon that stops waits for a job, and would not begin the next.
    pub(crate) async fn write<T, W>(&self, work: W) -> turso::Result<T>
    where
        T: Send + 'static,
        W: AsyncFnOnce(&mut Connection) -> T + Send + 'static,
    {
        let database = self.clone();
        // Waited for here, so that the writers are in the order in which they asked, and none of them takes up a thread.
        let turn = self.turn().await;
        on_the_pool(move |runtime| {
            let mut writing = WritingConnection {
                connection: database.connect()?,
                _turn: turn,
            };
            Ok(runtime.block_on(work(&mut writing)))
        })
        .await
    }

    async fn turn(&self) -> OwnedMutexGuard<()> {
        Arc::clone(&self.turns).lock_owned().await
    }

    /// A connection to read with.
    pub(crate) fn connect(&self) -> turso::Result<Connection> {
        #[cfg(test)]
        self.disk.is_asked();
        self.database.connect()
    }

    /// A connection to write with, once every writer that asked before is done. Whoever holds one and asks for another
    /// waits for ever.
    pub(crate) async fn connect_to_write(&self) -> turso::Result<WritingConnection> {
        let turn = self.turn().await;
        Ok(WritingConnection {
            connection: self.connect()?,
            _turn: turn,
        })
    }
}

/// Does `job` on the threads that may be blocked.
///
/// A runtime that stops begins no other job there, and still waits for those that have begun. What one of these asks for
/// is done on a thread of its own then: a session that is being ended is ended to the end.
async fn on_the_pool<T: Send + 'static>(
    job: impl FnOnce(Handle) -> turso::Result<T> + Send + 'static,
) -> turso::Result<T> {
    let runtime = Handle::current();
    // Kept here too, because a job that never began is dropped.
    let job = Arc::new(std::sync::Mutex::new(Some(move || job(runtime))));
    let take = |job: &std::sync::Mutex<Option<_>>| {
        let mut job = job.lock().unwrap_or_else(PoisonError::into_inner);
        job.take()
    };
    let on_the_pool = Arc::clone(&job);
    let done = tokio::task::spawn_blocking(move || take(&on_the_pool).map(|job| job())).await;
    let broke_off = match done {
        Ok(Some(done)) => return done,
        Ok(None) => "somebody else did it".to_owned(),
        Err(error) => error.to_string(),
    };
    let Some(job) = take(&job) else {
        return Err(turso::Error::Error(broke_off));
    };
    let (says, said) = oneshot::channel();
    // Whoever asked may have left.
    std::thread::spawn(move || says.send(job()).is_ok());
    let done = said.await;
    done.unwrap_or_else(|error| Err(turso::Error::Error(error.to_string())))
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
pub(crate) mod tests {
    use std::sync::mpsc;
    use std::thread::JoinHandle;
    use std::time::Duration;

    use turso::Builder;
    use turso::transaction::TransactionBehavior;

    use super::*;

    /// Where the database is, which a test can have stand still. Whoever asks it then blocks their thread.
    #[derive(Clone, Default)]
    pub(crate) struct Disk(Arc<std::sync::Mutex<()>>);

    impl Disk {
        pub(crate) fn is_asked(&self) {
            drop(self.0.lock().expect("no test failed with it"));
        }

        /// It goes on once it is told to, or by itself after some seconds: a test whose own thread is blocked can tell
        /// nobody, and has to end.
        pub(crate) fn stands_still(&self) -> StandsStill {
            let (goes_on, told) = mpsc::channel();
            let (stands, still) = mpsc::channel();
            let disk = Self::clone(self);
            let was_told = std::thread::spawn(move || {
                let _held = disk.0.lock().expect("no test failed with it");
                stands.send(()).expect("the test waits for it");
                told.recv_timeout(Duration::from_secs(5)).is_ok()
            });
            still.recv().expect("it stands still");
            StandsStill { goes_on, was_told }
        }
    }

    pub(crate) struct StandsStill {
        goes_on: mpsc::Sender<()>,
        was_told: JoinHandle<bool>,
    }

    impl StandsStill {
        /// Whether this was called before it went on by itself.
        pub(crate) fn goes_on(self) -> bool {
            // Nobody listens once it went on.
            let _ = self.goes_on.send(());
            self.was_told.join().expect("the disk")
        }
    }

    /// What `asks` comes to, over a disk that stands still until what else its thread has to do is done.
    pub(crate) async fn while_the_disk_stands_still<T>(
        database: &SharedDatabase,
        asks: impl Future<Output = T>,
    ) -> T {
        let disk = database.disk.stands_still();
        let (answer, goes_on) = tokio::join!(biased; asks, async { disk.goes_on() });
        assert!(goes_on, "it held up the thread that waits for it");
        answer
    }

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

    async fn add(connection: &Connection) {
        let added = connection.execute("INSERT INTO numbers (number) VALUES (NULL)", ());
        assert_eq!(added.await.expect("written"), 1);
    }

    /// Some stores still write with a connection that they ask for.
    #[tokio::test]
    async fn those_that_write_in_either_way_take_turns() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let database = database(&directory).await;

        let writing = database.connect_to_write().await.expect("a connection");
        let second = database.write(async |connection| add(connection).await);
        let mut second = std::pin::pin!(second);
        let waits = tokio::time::timeout(Duration::from_millis(50), &mut second).await;
        assert!(waits.is_err(), "another one writes");
        drop(writing);
        second.await.expect("written");

        let (begins, has_begun) = tokio::sync::oneshot::channel();
        let (ends, may_end) = tokio::sync::oneshot::channel::<()>();
        let writing = tokio::spawn({
            let database = database.clone();
            async move {
                let written = database.write(async move |connection| {
                    begins.send(()).expect("the test waits for it");
                    may_end.await.expect("the test lets it end");
                    add(connection).await;
                });
                written.await
            }
        });
        has_begun.await.expect("it begins");
        let mut third = std::pin::pin!(database.connect_to_write());
        let waits = tokio::time::timeout(Duration::from_millis(50), &mut third).await;
        assert!(waits.is_err(), "another one writes");
        ends.send(()).expect("it waits for this");
        let third = third.await.expect("a connection");
        writing.await.expect("no panic").expect("written");
        assert_eq!(count(&third).await, 5);
    }

    #[test]
    fn a_save_that_has_begun_is_kept_when_the_daemon_stops() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let runtime = || tokio::runtime::Runtime::new().expect("a runtime");
        let stops = runtime();
        let database = stops.block_on(database(&directory));
        let (begins, has_begun) = mpsc::channel();
        let (ends, may_end) = mpsc::channel::<()>();
        stops.spawn({
            let database = database.clone();
            async move {
                let written = database.write(async move |connection| {
                    let transaction = connection.transaction().await.expect("a transaction");
                    add(&transaction).await;
                    begins.send(()).expect("the test waits for it");
                    may_end.recv().expect("the test lets it end");
                    add(&transaction).await;
                    transaction.commit().await.expect("kept");
                });
                written.await
            }
        });
        has_begun.recv().expect("it begins");

        let lets_it_end = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            ends.send(()).expect("it waits for this");
        });
        stops.shutdown_timeout(Duration::from_secs(10));

        lets_it_end.join().expect("no panic");
        let reading = database.connect().expect("a connection");
        assert_eq!(runtime().block_on(count(&reading)), 5);
    }

    /// The work on the sessions is a job on the pool itself, and asks for one after another.
    #[test]
    fn what_a_job_asks_for_is_done_also_when_the_daemon_stops() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let runtime = || tokio::runtime::Runtime::new().expect("a runtime");
        let stops = runtime();
        let database = stops.block_on(database(&directory));
        let handle = stops.handle().clone();
        let (begins, has_begun) = mpsc::channel();
        let (says, said) = mpsc::channel();
        stops.spawn_blocking({
            let database = database.clone();
            move || {
                handle.block_on(async move {
                    begins.send(()).expect("the test waits for it");
                    // No other job begins once the runtime stops.
                    while tokio::task::spawn_blocking(|| {}).await.is_ok() {}
                    let written = database.write(async |connection| add(connection).await);
                    let written = written.await;
                    let read = database.read(async |connection| count(connection).await);
                    says.send((written, read.await)).expect("the test waits");
                });
            }
        });
        has_begun.recv().expect("it begins");

        stops.shutdown_timeout(Duration::from_secs(10));

        let (written, read) = said.recv().expect("it was waited for");
        written.expect("written");
        assert_eq!(read.expect("read"), 4);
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
