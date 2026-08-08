mod cd;
mod config;
mod global;
mod init;
mod list;
mod open;
mod prune;
mod rm;
mod start;
mod tree;

pub use cd::{CdArgs, cd};
pub use config::{ConfigViewArgs, view};
pub use init::{InitArgs, init};
pub use list::{ListArgs, list};
pub use open::{OpenArgs, open};
pub use prune::{PruneArgs, prune};
pub use rm::{RmArgs, rm};
pub use start::{StartArgs, start};
pub use tree::{TreeArgs, tree};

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
