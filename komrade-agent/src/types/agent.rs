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

impl Agent {
    /// Creates a builder for constructing an agent with the given id.
    pub fn builder(id: impl Into<AgentId>) -> AgentBuilder {
        AgentBuilder {
            id: id.into(),
            identity: AgentIdentity::default(),
            description: None,
            model: None,
            tools: Vec::new(),
            tags: Tags::default(),
            prompt: AgentPrompt::from(""),
        }
    }
}

pub struct AgentBuilder {
    id: AgentId,
    identity: AgentIdentity,
    description: Option<String>,
    model: Option<AgentModel>,
    tools: Vec<AgentTool>,
    tags: Tags,
    prompt: AgentPrompt,
}

impl AgentBuilder {
    pub fn name(mut self, name: impl Into<AgentName>) -> Self {
        self.identity.name = Some(name.into());
        self
    }

    pub fn emoji(mut self, emoji: Emoji) -> Self {
        self.identity.emoji = Some(emoji);
        self
    }

    pub fn role(mut self, role: impl Into<AgentRole>) -> Self {
        self.identity.role = Some(role.into());
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn model(mut self, model: AgentModel) -> Self {
        self.model = Some(model);
        self
    }

    pub fn tools(mut self, tools: Vec<AgentTool>) -> Self {
        self.tools = tools;
        self
    }

    pub fn tags(mut self, tags: impl Into<Tags>) -> Self {
        self.tags = tags.into();
        self
    }

    pub fn prompt(mut self, prompt: impl Into<AgentPrompt>) -> Self {
        self.prompt = prompt.into();
        self
    }

    pub fn build(self) -> Agent {
        Agent {
            id: self.id,
            identity: self.identity,
            description: self.description,
            model: self.model,
            tools: self.tools,
            tags: self.tags,
            prompt: self.prompt,
        }
    }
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
    fn agent_builder_full() {
        let agent = Agent::builder("architect")
            .name("Bob")
            .emoji(Emoji::Hammer)
            .role("Software Architect")
            .description("Designs system architecture")
            .model(AgentModel::Opus)
            .tools(vec![AgentTool::from("Read"), AgentTool::from("Grep")])
            .tags("design, review")
            .prompt("You are a senior software architect.")
            .build();
        assert_eq!(agent.id.as_str(), "architect");
        assert_eq!(agent.identity.name.unwrap().as_str(), "Bob");
        assert_eq!(agent.description, Some("Designs system architecture".to_string()));
        assert_eq!(agent.model, Some(AgentModel::Opus));
        assert_eq!(agent.tools.len(), 2);
        assert_eq!(agent.tags.len(), 2);
    }

    #[test]
    fn agent_builder_minimal() {
        let agent = Agent::builder("minimal")
            .prompt("You help.")
            .build();
        assert!(agent.identity.name.is_none());
        assert!(agent.model.is_none());
        assert!(agent.description.is_none());
        assert!(agent.tools.is_empty());
        assert!(agent.tags.is_empty());
    }
}
