use serde::{Deserialize, Serialize};

macro_rules! newtype_string {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl From<String> for $name {
            fn from(s: String) -> Self {
                Self(s)
            }
        }

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                Self(s.to_string())
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
    };
}

newtype_string!(AgentId);
newtype_string!(AgentName);
newtype_string!(Emoji);
newtype_string!(AgentRole);
newtype_string!(AgentModel);
newtype_string!(AgentTool);
newtype_string!(AgentTag);
newtype_string!(AgentPrompt);

/// The agent's persona identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentIdentity {
    pub name: AgentName,
    pub emoji: Emoji,
    pub role: AgentRole,
}

/// The parsed content of an agent file, without an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSpec {
    pub identity: AgentIdentity,
    pub description: String,
    pub model: Option<AgentModel>,
    pub tools: Vec<AgentTool>,
    pub tags: Vec<AgentTag>,
    pub prompt: AgentPrompt,
}

impl AgentSpec {
    /// Attach an id to produce a full `Agent`.
    pub fn into_agent(self, id: AgentId) -> Agent {
        Agent {
            id,
            identity: self.identity,
            description: self.description,
            model: self.model,
            tools: self.tools,
            tags: self.tags,
            prompt: self.prompt,
        }
    }
}

/// An agent definition with its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub id: AgentId,
    pub identity: AgentIdentity,
    pub description: String,
    pub model: Option<AgentModel>,
    pub tools: Vec<AgentTool>,
    pub tags: Vec<AgentTag>,
    pub prompt: AgentPrompt,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_id_from_str() {
        let id = AgentId::from("architect");
        assert_eq!(id.as_str(), "architect");
    }

    #[test]
    fn agent_id_display() {
        let id = AgentId::from("architect");
        assert_eq!(id.to_string(), "architect");
    }

    #[test]
    fn agent_name_from_str() {
        let name = AgentName::from("Bob");
        assert_eq!(name.as_str(), "Bob");
    }

    #[test]
    fn emoji_from_str() {
        let emoji = Emoji::from("🏗️");
        assert_eq!(emoji.as_str(), "🏗️");
    }

    #[test]
    fn agent_id_equality() {
        let a = AgentId::from("architect");
        let b = AgentId::from("architect");
        let c = AgentId::from("reviewer");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn agent_identity_fields() {
        let identity = AgentIdentity {
            name: AgentName::from("Bob"),
            emoji: Emoji::from("🏗️"),
            role: AgentRole::from("Software Architect"),
        };
        assert_eq!(identity.name.as_str(), "Bob");
        assert_eq!(identity.emoji.as_str(), "🏗️");
        assert_eq!(identity.role.as_str(), "Software Architect");
    }

    #[test]
    fn agent_construction() {
        let agent = Agent {
            id: AgentId::from("architect"),
            identity: AgentIdentity {
                name: AgentName::from("Bob"),
                emoji: Emoji::from("🏗️"),
                role: AgentRole::from("Software Architect"),
            },
            description: "Designs system architecture".to_string(),
            model: Some(AgentModel::from("opus")),
            tools: vec![AgentTool::from("Read"), AgentTool::from("Grep")],
            tags: vec![AgentTag::from("design"), AgentTag::from("review")],
            prompt: AgentPrompt::from("You are a senior software architect."),
        };
        assert_eq!(agent.id.as_str(), "architect");
        assert_eq!(agent.identity.name.as_str(), "Bob");
        assert_eq!(agent.description, "Designs system architecture");
        assert!(agent.model.is_some());
        assert_eq!(agent.tools.len(), 2);
        assert_eq!(agent.tags.len(), 2);
    }

    #[test]
    fn agent_optional_fields_default_to_none_and_empty() {
        let agent = Agent {
            id: AgentId::from("minimal"),
            identity: AgentIdentity {
                name: AgentName::from("Eve"),
                emoji: Emoji::from("✨"),
                role: AgentRole::from("Assistant"),
            },
            description: String::new(),
            model: None,
            tools: vec![],
            tags: vec![],
            prompt: AgentPrompt::from("You help."),
        };
        assert!(agent.model.is_none());
        assert!(agent.tools.is_empty());
        assert!(agent.tags.is_empty());
    }
}
