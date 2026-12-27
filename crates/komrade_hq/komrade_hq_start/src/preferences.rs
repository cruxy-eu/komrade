//! What I chose for the last workspace that I made, which the next dialog starts with.

use komrade_sessions_api::CommandLine;

/// Who starts in a new workspace.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FirstSession {
    /// A plain shell.
    #[default]
    Shell,
    /// My shell, which runs a command first and stays when that ends.
    Command,
    /// Nobody: only the workspace is made.
    None,
}

impl FirstSession {
    pub(crate) const ALL: [Self; 3] = [Self::Shell, Self::Command, Self::None];
}

/// What the first session runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionRuns {
    /// My shell.
    Shell,
    /// My shell, with this command typed in it.
    Command { command: CommandLine },
}

/// What the next dialog starts with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartPreferences {
    pub session: FirstSession,
    /// The last command that a first session ran.
    pub command: String,
}
