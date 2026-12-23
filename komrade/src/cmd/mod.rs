mod config;
mod daemon;
mod end_session;
mod end_workspace;
mod factory;
mod fleet;
mod global;
mod init;
mod list;
mod lobby;
mod local_daemon;
mod machine;
mod menubar;
mod open;
mod pick;
mod prune;
mod review;
mod rm;
#[cfg(test)]
mod scripted_daemon;
mod service;
mod session_start;
pub mod sessions;
mod start;
mod stop;
mod stop_ask;
mod tmux;
mod workspace;
mod workspace_list;
mod workspaces;

pub use config::{ConfigViewArgs, view};
pub use daemon::{DaemonArgs, daemon, daemon_install, daemon_uninstall};
pub use factory::{
    FactoryAddArgs, FactoryArgs, FactoryRmArgs, FactorySetArgs, factory_add, factory_list,
    factory_rm, factory_set,
};
pub use init::{InitArgs, init};
pub use list::{ListArgs, list};
pub use lobby::lobby;
pub use machine::{
    MachineAddArgs, MachineArgs, MachineRmArgs, machine_add, machine_list, machine_pair, machine_rm,
};
pub use menubar::{MenubarArgs, menubar_install, menubar_uninstall};
pub use open::{OpenArgs, open};
pub use pick::{PickArgs, pick};
pub use prune::{PruneArgs, prune};
pub use rm::{RmArgs, rm};
pub use session_start::{SessionStartArgs, session_start};
pub use start::{StartArgs, start};
pub use stop::{StopArgs, stop};
pub use stop_ask::{StopAskArgs, stop_ask};
pub use workspace::{
    WorkspaceAdoptArgs, WorkspaceArchiveArgs, WorkspaceForgetArgs, WorkspaceRmArgs,
    workspace_adopt, workspace_archive, workspace_forget, workspace_rm,
};
pub use workspace_list::{WorkspaceListArgs, workspace_list};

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
