//! The variables by which a command knows the agent that runs it.

use crate::AgentCli;

/// The ID of the session that an agent runs in, where its hooks find it.
pub const SESSION: &str = "KOMRADE_SESSION";

/// The start of an agent.
pub const RUN: &str = "KOMRADE_AGENT_RUN";

/// The address of the session that an agent runs in, for it to read. It is that of its start: the daemon never looks
/// at it.
pub const ADDRESS: &str = "KOMRADE_ADDRESS";

/// What proves that a command comes from the session of an agent.
pub const TOKEN: &str = "KOMRADE_TOKEN";

/// Every variable that makes a command one of an agent. Whatever outlives the agent and starts shells of mine, as a tmux
/// server does, is started without them: a shell that has them speaks as that agent.
pub const OF_AN_AGENT: [&str; 5] = [
    TOKEN,
    ADDRESS,
    SESSION,
    RUN,
    AgentCli::Claude.shell_variable(),
];
