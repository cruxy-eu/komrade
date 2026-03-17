use serde::{Deserialize, Serialize};

use super::macros::newtype_string;
use crate::types::{Emoji, AgentModel, Tags};

newtype_string!(AgentId);
newtype_string!(AgentName);
newtype_string!(AgentRole);
newtype_string!(AgentTool);
newtype_string!(AgentPrompt);

/// The agent's persona identity.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentIdentity {
    #[serde(default)]
    pub name: Option<AgentName>,
    #[serde(default)]
    pub emoji: Option<Emoji>,
    #[serde(default)]
    pub role: Option<AgentRole>,
}

/// An agent definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub id: AgentId,
    pub identity: AgentIdentity,
    pub description: Option<String>,
    pub model: Option<AgentModel>,
    pub tools: Vec<AgentTool>,
    pub tags: Tags,
    pub prompt: AgentPrompt,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Tag;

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
            name: Some(AgentName::from("Bob")),
            emoji: Some(Emoji::Hammer),
            role: Some(AgentRole::from("Software Architect")),
        };
        assert_eq!(identity.name.unwrap().as_str(), "Bob");
        assert_eq!(identity.emoji, Some(Emoji::Hammer));
        assert_eq!(identity.role.unwrap().as_str(), "Software Architect");
    }

    #[test]
    fn agent_identity_defaults_to_none() {
        let identity = AgentIdentity::default();
        assert!(identity.name.is_none());
        assert!(identity.emoji.is_none());
        assert!(identity.role.is_none());
    }

    #[test]
    fn agent_construction() {
        let agent = Agent {
            id: AgentId::from("architect"),
            identity: AgentIdentity {
                name: Some(AgentName::from("Bob")),
                emoji: Some(Emoji::Hammer),
                role: Some(AgentRole::from("Software Architect")),
            },
            description: Some("Designs system architecture".to_string()),
            model: Some(AgentModel::Opus),
            tools: vec![AgentTool::from("Read"), AgentTool::from("Grep")],
            tags: Tags::new(vec![Tag::from("design"), Tag::from("review")]),
            prompt: AgentPrompt::from("You are a senior software architect."),
        };
        assert_eq!(agent.id.as_str(), "architect");
        assert_eq!(agent.identity.name.unwrap().as_str(), "Bob");
        assert_eq!(agent.description, Some("Designs system architecture".to_string()));
        assert_eq!(agent.model, Some(AgentModel::Opus));
        assert_eq!(agent.tools.len(), 2);
        assert_eq!(agent.tags.len(), 2);
    }

    #[test]
    fn agent_optional_fields_default_to_none_and_empty() {
        let agent = Agent {
            id: AgentId::from("minimal"),
            identity: AgentIdentity::default(),
            description: None,
            model: None,
            tools: vec![],
            tags: Tags::default(),
            prompt: AgentPrompt::from("You help."),
        };
        assert!(agent.identity.name.is_none());
        assert!(agent.model.is_none());
        assert!(agent.description.is_none());
        assert!(agent.tools.is_empty());
        assert!(agent.tags.is_empty());
    }
}
