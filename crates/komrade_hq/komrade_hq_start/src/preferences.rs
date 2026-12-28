//! Who starts in a new workspace, and with what: as I choose it, as it is started, and as the next dialog starts with it.

use komrade_agents::ModelSize;
use komrade_sessions_api::{AgentToStart, CommandLine};

/// Who starts in a new workspace.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FirstSession {
    #[default]
    Claude,
    /// My shell, which runs a command first when I typed one, and stays when that ends.
    Shell,
    /// Nobody: only the workspace is made.
    None,
}

impl FirstSession {
    pub(crate) const ALL: [Self; 3] = [Self::Claude, Self::Shell, Self::None];
}

/// The model that an agent starts with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Model {
    /// The one that the agent CLI takes by itself.
    #[default]
    ItsDefault,
    Largest,
    Fastest,
}

impl Model {
    pub(crate) const ALL: [Self; 3] = [Self::ItsDefault, Self::Largest, Self::Fastest];

    pub(crate) fn size(self) -> Option<ModelSize> {
        match self {
            Self::ItsDefault => None,
            Self::Largest => Some(ModelSize::Largest),
            Self::Fastest => Some(ModelSize::Fastest),
        }
    }
}

/// What an agent is told first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Told {
    /// The pull request, the issue or my words that the workspace starts from.
    #[default]
    WhatItStartsFrom,
    Nothing,
}

impl Told {
    pub(crate) const ALL: [Self; 2] = [Self::WhatItStartsFrom, Self::Nothing];
}

/// One thing that I choose of how an agent starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Model(Model),
    Told(Told),
}

impl Setting {
    /// Each one that can be chosen, in the order in which they are listed.
    pub(crate) fn all() -> impl Iterator<Item = Self> {
        let models = Model::ALL.into_iter().map(Self::Model);
        models.chain(Told::ALL.into_iter().map(Self::Told))
    }
}

/// What the first session runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionRuns {
    /// My shell.
    Shell,
    /// My shell, with this command typed in it.
    Command { command: CommandLine },
    /// My shell, which runs this agent first.
    Agent { agent: AgentToStart },
}

/// What the next dialog starts with: what I chose for the last workspace that I made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartPreferences {
    pub session: FirstSession,
    pub model: Model,
    pub told: Told,
    /// What the last plain shell ran first, or nothing.
    pub command: String,
}
