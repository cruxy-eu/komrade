//! The mail's parts, as `komrade daemon` builds them.

use komrade_walkie_talkie_server::WalkieTalkieContext;

use crate::runtime::Archive;

/// What the mail of this daemon is handed: the archive.
pub struct MailParts {
    archive: Archive,
}

impl MailParts {
    pub fn new(archive: Archive) -> Self {
        Self { archive }
    }
}

impl WalkieTalkieContext for MailParts {
    /// The archive context of the daemon, of which the mail sees its own store.
    type Stores = Archive;

    fn stores(&self) -> &Archive {
        &self.archive
    }
}
