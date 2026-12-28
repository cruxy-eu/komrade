//! Each agent CLI that komrade knows, as data: what it is started with, and what its hooks mean.
//!
//! | Type | Is |
//! |---|---|
//! | [`AgentCli`] | An agent CLI, with its [program](AgentCli::program), its [arguments](AgentCli::arguments) and the [files](AgentCli::plugin) that hand it komrade's hooks. |
//! | [`AgentState`], [`BlockedOn`] | What an agent does: the states and the kinds of the Program Status Protocol. |
//! | [`AgentEvent`] | What happened to an agent. [`AgentCli::read_hook`] reads one from what a hook is told. |
//!
//! It starts no process and writes no file.
//!
//! # What it reads
//!
//! A hook is told my prompt, what a tool is called with and what the agent said. Of all that, an [`AgentEvent`] holds
//! nothing: it says which state follows, and which helper of the agent it is about.
//!
//! ```
//! use komrade_agents::{AgentCli, AgentEvent, AgentState, Speaker};
//!
//! let told = r#"{ "hook_event_name": "UserPromptSubmit", "prompt": "fix the inbox" }"#;
//! let event = AgentCli::Claude.read_hook(told);
//! let working = AgentEvent::Became { state: AgentState::Working, who: Speaker::AgentAlone };
//! assert_eq!(event, Some(working));
//! ```

mod claude;

use std::path::Path;

/// An agent CLI that komrade starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentCli {
    /// Claude Code.
    Claude,
}

/// What an agent does. These are the states of the Program Status Protocol, OSC 7501.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    /// It waits for my next prompt.
    Idle,
    /// A turn of it runs.
    Working,
    /// Its turn ended.
    Done,
    /// It cannot go on without me. `None` when nothing says on what.
    Blocked { on: Option<BlockedOn> },
    /// Its turn failed.
    Error,
}

/// What a blocked agent needs of me. These are the kinds of the Program Status Protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockedOn {
    /// That I allow something.
    Permission,
    /// That I answer a question.
    Question,
    /// A login or a credential.
    Auth,
}

/// What happened to the agent of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    /// komrade starts it. What it does is not known until it says so.
    Started,
    /// `who` is in `state` now.
    Became { state: AgentState, who: Speaker },
    /// It exited.
    Ended,
}

/// Whose state an [`AgentEvent`] says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Speaker {
    /// The agent itself. What its helpers do is not said.
    Agent,
    /// The agent itself, and no helper of it waits for me any more.
    AgentAlone,
    /// A helper of the agent, which works by itself, by the ID that the agent CLI gave it.
    Helper { id: String },
}

/// A file of the plugin that hands an agent CLI its hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluginFile {
    /// Below the directory of the plugin.
    pub path: &'static str,
    pub text: &'static str,
}

impl AgentCli {
    /// What it is called in a command and in a file.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
        }
    }

    /// The program that is started, to be found on my `PATH`.
    pub const fn program(self) -> &'static str {
        match self {
            Self::Claude => "claude",
        }
    }

    /// The files of its plugin, the same for every session. Its hooks run the program that `KOMRADE_BIN` names.
    pub const fn plugin(self) -> &'static [PluginFile] {
        match self {
            Self::Claude => claude::PLUGIN,
        }
    }

    /// What makes it load the plugin in the directory `plugin`, for the one session that is started.
    pub fn arguments(self, plugin: &Path) -> Vec<std::ffi::OsString> {
        match self {
            Self::Claude => claude::arguments(plugin),
        }
    }

    /// The variable in which it tells its hooks its own process ID.
    pub const fn process_variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_PID",
        }
    }

    /// What it means that a hook of it was told `input`. `None` when that changes nothing, or cannot be read.
    pub fn read_hook(self, input: &str) -> Option<AgentEvent> {
        match self {
            Self::Claude => claude::read_hook(input),
        }
    }
}
