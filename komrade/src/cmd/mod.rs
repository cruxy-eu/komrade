mod config;
mod daemon;
mod global;
mod init;
mod list;
mod open;
mod pick;
mod prune;
mod rm;
mod session_start;
mod start;

pub use config::{ConfigViewArgs, view};
pub use daemon::{DaemonArgs, daemon, daemon_install, daemon_uninstall};
pub use init::{InitArgs, init};
pub use list::{ListArgs, list};
pub use open::{OpenArgs, open};
pub use pick::{PickArgs, pick};
pub use prune::{PruneArgs, prune};
pub use rm::{RmArgs, rm};
pub use session_start::{SessionStartArgs, session_start};
pub use start::{StartArgs, start};

use thiserror::Error;

#[derive(Error, Debug)]
pub enum CmdError {
    #[error("{0}")]
    Failed(String),
}

impl CmdError {
    pub fn failed(msg: impl Into<String>) -> Self {
        CmdError::Failed(msg.into())
    }
}
