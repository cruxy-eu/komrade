mod agent;
mod asking;
mod config;
mod daemon;
mod factory;
mod global;
mod here;
mod hq;
mod init;
mod journal;
mod live;
mod local_daemon;
mod machine;
mod menubar;
mod pick;
mod project;
mod radio;
#[cfg(test)]
mod scripted_daemon;
mod service;
pub mod session;
mod stop;
mod whoami;
mod workspace;

pub use agent::{AgentClaudeArgs, AgentCliArg, AgentWatchArgs, agent_claude, agent_watch, hook};
pub use config::{ConfigViewArgs, view};
pub use daemon::{DaemonArgs, daemon, daemon_install, daemon_uninstall};
pub use factory::{
    FactoryAddArgs, FactoryRmArgs, FactorySetArgs, FactoryShowArgs, factory_add, factory_list,
    factory_rm, factory_set, factory_show,
};
pub use hq::hq;
pub use init::{InitArgs, init};
pub use journal::{JournalArgs, journal};
pub use local_daemon::SocketArgs;
pub use machine::{
    MachineAddArgs, MachineArgs, MachineRmArgs, machine_add, machine_list, machine_pair, machine_rm,
};
pub use menubar::{MenubarArgs, menubar_install, menubar_uninstall};
pub use pick::{PickArgs, lobby, pick};
pub use project::{
    ProjectAddArgs, ProjectArgs, ProjectRmArgs, ProjectSetArgs, project_add, project_list,
    project_rm, project_set,
};
pub use radio::{
    Heard, RadioAskArgs, RadioCheckArgs, RadioListArgs, RadioListenArgs, RadioReplyArgs,
    RadioSendArgs, RadioShowArgs, RadioTakeBackArgs, RadioWentOnArgs, radio_ask, radio_check,
    radio_list, radio_listen, radio_reply, radio_send, radio_show, radio_take_back, radio_went_on,
};
pub use session::{
    ListArgs, OpenArgs, PruneArgs, RmArgs, SessionEndArgs, SessionReadArgs, SessionRenameArgs,
    SessionStartArgs, list, open, prune, rm, session_end, session_read, session_rename,
    session_start,
};
pub use stop::{StopArgs, StopAskArgs, stop, stop_ask};
pub use whoami::{WhoamiArgs, whoami};
pub use workspace::{
    WorkspaceAddRepoArgs, WorkspaceAdoptArgs, WorkspaceArchiveArgs, WorkspaceForgetArgs,
    WorkspaceListArgs, WorkspaceOpenArgs, WorkspaceRenameArgs, WorkspaceRmArgs, WorkspaceShowArgs,
    WorkspaceStartArgs, workspace_add_repo, workspace_adopt, workspace_archive, workspace_forget,
    workspace_list, workspace_open, workspace_rename, workspace_rm, workspace_show,
    workspace_start,
};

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
