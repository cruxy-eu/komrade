mod agent;
mod agent_report;
mod asking;
mod config;
mod daemon;
mod end_session;
mod end_workspace;
mod factory;
mod fleet;
mod global;
mod here;
mod hook;
mod hq;
mod init;
mod journal;
mod list;
mod live;
mod lobby;
mod local_daemon;
mod machine;
mod mail;
mod menubar;
mod open;
mod pick;
mod project;
mod prune;
mod radio;
mod review;
mod rm;
#[cfg(test)]
mod scripted_daemon;
mod service;
mod session;
mod session_start;
pub mod sessions;
mod stop;
mod stop_ask;
mod whoami;
mod workspace;
mod workspace_list;
mod workspace_open;
mod workspace_show;
mod workspace_start;
mod workspaces;

pub use agent::{AgentClaudeArgs, AgentWatchArgs, agent_claude, agent_watch};
pub use config::{ConfigViewArgs, view};
pub use daemon::{DaemonArgs, daemon, daemon_install, daemon_uninstall};
pub use factory::{
    FactoryAddArgs, FactoryRmArgs, FactorySetArgs, FactoryShowArgs, factory_add, factory_list,
    factory_rm, factory_set, factory_show,
};
pub use hook::{AgentCliArg, hook};
pub use hq::hq;
pub use init::{InitArgs, init};
pub use journal::{JournalArgs, journal};
pub use list::{ListArgs, list};
pub use lobby::lobby;
pub use local_daemon::SocketArgs;
pub use machine::{
    MachineAddArgs, MachineArgs, MachineRmArgs, machine_add, machine_list, machine_pair, machine_rm,
};
pub use menubar::{MenubarArgs, menubar_install, menubar_uninstall};
pub use open::{OpenArgs, open};
pub use pick::{PickArgs, pick};
pub use project::{
    ProjectAddArgs, ProjectArgs, ProjectRmArgs, ProjectSetArgs, project_add, project_list,
    project_rm, project_set,
};
pub use prune::{PruneArgs, prune};
pub use radio::{
    Heard, RadioAskArgs, RadioCheckArgs, RadioListArgs, RadioListenArgs, RadioReplyArgs,
    RadioSendArgs, RadioShowArgs, RadioTakeBackArgs, RadioWentOnArgs, radio_ask, radio_check,
    radio_list, radio_listen, radio_reply, radio_send, radio_show, radio_take_back, radio_went_on,
};
pub use rm::{RmArgs, rm};
pub use session::{
    SessionEndArgs, SessionReadArgs, SessionRenameArgs, session_end, session_read, session_rename,
};
pub use session_start::{SessionStartArgs, session_start};
pub use stop::{StopArgs, stop};
pub use stop_ask::{StopAskArgs, stop_ask};
pub use whoami::{WhoamiArgs, whoami};
pub use workspace::{
    WorkspaceAddRepoArgs, WorkspaceAdoptArgs, WorkspaceArchiveArgs, WorkspaceForgetArgs,
    WorkspaceRenameArgs, WorkspaceRmArgs, workspace_add_repo, workspace_adopt, workspace_archive,
    workspace_forget, workspace_rename, workspace_rm,
};
pub use workspace_list::{WorkspaceListArgs, workspace_list};
pub use workspace_open::{WorkspaceOpenArgs, workspace_open};
pub use workspace_show::{WorkspaceShowArgs, workspace_show};
pub use workspace_start::{WorkspaceStartArgs, workspace_start};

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
