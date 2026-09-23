use serde::{Deserialize, Serialize};

/// AI model identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentModel {
    Opus,
    Sonnet,
    Haiku,
}

impl std::fmt::Display for AgentModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Opus => write!(f, "opus"),
            Self::Sonnet => write!(f, "sonnet"),
            Self::Haiku => write!(f, "haiku"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display() {
        assert_eq!(AgentModel::Opus.to_string(), "opus");
        assert_eq!(AgentModel::Sonnet.to_string(), "sonnet");
        assert_eq!(AgentModel::Haiku.to_string(), "haiku");
    }
}
