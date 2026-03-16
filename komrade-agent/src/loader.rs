use thiserror::Error;

use crate::agent::Agent;
use crate::parse::{AgentParseError, AgentParser};

#[derive(Error, Debug)]
pub enum AgentLoadError {
    #[error("failed to read agent directory")]
    ReadDir(#[from] std::io::Error),

    #[error("failed to parse agent file '{path}'")]
    Parse {
        path: String,
        source: AgentParseError,
    },
}

/// Loads agent definitions from a source.
pub trait AgentLoader {
    fn load<P: AgentParser>(&self, parser: &P) -> Result<Vec<Agent>, AgentLoadError>;
}
