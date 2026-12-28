//! The connections to the database of the archive.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use tokio::sync::{Mutex, OwnedMutexGuard};
use turso::{Connection, Database};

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
