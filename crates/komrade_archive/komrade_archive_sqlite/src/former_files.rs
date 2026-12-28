//! What a daemon kept in files before its archive had it, for the archive to take over.

use komrade_fleet::PollingChoice;
use komrade_session::Session;

/// Reads what was kept elsewhere before the archive had it. The archive does not know where that was.
///
/// Each is asked once at most: when the archive is locked and is to take the step that brings the table of it, before
/// anything changes. The reason that one fails with is that of the error with which the archive is not opened.
pub trait FormerFiles {
    fn sessions(&self) -> Result<Vec<Session>, String>;

    /// What the daemon was last told to poll, or `None` where nothing says so.
    fn polling(&self) -> Result<Option<PollingChoice>, String>;
}

/// Nothing was kept elsewhere before.
#[derive(Debug, Clone, Copy)]
pub struct NoFormerFiles;

impl FormerFiles for NoFormerFiles {
    fn sessions(&self) -> Result<Vec<Session>, String> {
        Ok(Vec::new())
    }

    fn polling(&self) -> Result<Option<PollingChoice>, String> {
        Ok(None)
    }
}

/// What was read of it.
#[derive(Default)]
pub(crate) struct ToTakeOver {
    pub(crate) sessions: Vec<Session>,
    pub(crate) polling: Option<PollingChoice>,
}
