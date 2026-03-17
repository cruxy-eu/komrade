mod macros;

pub mod agent;
pub mod fs;
pub mod loader;
pub mod parse;
pub mod prelude;
pub mod registry;

pub use agent::{
    Agent, AgentId, AgentIdentity, AgentModel, AgentName, AgentPrompt, AgentRole, AgentSpec,
    AgentTag, AgentTool, Emoji, Tags,
};
pub use fs::FsAgentLoader;
pub use loader::{AgentLoadError, AgentLoader};
pub use parse::{AgentParseError, AgentParser, MarkdownAgentParser};
pub use registry::AgentRegistry;
