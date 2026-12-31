//! Why a command failed, in the words that its user reads.

use thiserror::Error;

#[derive(Error, Debug)]
pub enum CmdError {
    #[error("{0}")]
    Failed(String),
    /// A later komrade wrote the archive, so this one cannot be the daemon until that one is installed again.
    #[error("{0}")]
    ArchiveIsNewer(String),
}

impl CmdError {
    pub fn failed(msg: impl Into<String>) -> Self {
        CmdError::Failed(msg.into())
    }
}
