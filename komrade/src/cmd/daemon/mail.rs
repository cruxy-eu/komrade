//! The mail's parts, as `komrade daemon` builds them.

use komrade_archive_sqlite::SqliteArchive;
use komrade_walkie_talkie_server::WalkieTalkieContext;

/// What the mail of this daemon is handed: the archive.
pub struct MailParts {
    archive: SqliteArchive,
}

impl MailParts {
    pub fn new(archive: SqliteArchive) -> Self {
        Self { archive }
    }
}

impl WalkieTalkieContext for MailParts {
    /// The archive context of the daemon, of which the mail sees its own store.
    type Stores = SqliteArchive;

    fn stores(&self) -> &SqliteArchive {
        &self.archive
    }
}
