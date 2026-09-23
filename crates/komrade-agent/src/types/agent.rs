use serde::{Deserialize, Serialize};

use super::macros::newtype_string;
use crate::ShellCommand;
use crate::types::{AgentModel, Emoji, Harness, Tags};

newtype_string!(AgentId);
newtype_string!(AgentName);
newtype_string!(AgentRole);
newtype_string!(AgentTool);
newtype_string!(AgentPrompt);

/// A collection of tools.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Tools(Vec<AgentTool>);

impl Tools {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, AgentTool> {
        self.0.iter()
    }
}

impl std::ops::Index<usize> for Tools {
    type Output = AgentTool;

    fn index(&self, index: usize) -> &Self::Output {
        &self.0[index]
    }
}

impl From<&str> for Tools {
    /// Parses comma-separated tool names, trimming whitespace.
    fn from(s: &str) -> Self {
        if s.is_empty() {
            return Self::default();
        }
        Self(s.split(',').map(|t| AgentTool::from(t.trim())).collect())
    }
}

impl From<Vec<AgentTool>> for Tools {
    fn from(tools: Vec<AgentTool>) -> Self {
        Self(tools)
    }
}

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
    /// The model, as the harness names it.
    pub model: Option<AgentModel>,
    pub harness: Harness,
    pub tools: Tools,
    pub tags: Tags,
    pub prompt: AgentPrompt,
}

impl Agent {
    /// Creates an agent with the given id and defaults for everything else.
    pub fn new(id: impl Into<AgentId>) -> Self {
        Self {
            id: id.into(),
            identity: AgentIdentity::default(),
            description: None,
            model: None,
            harness: Harness::default(),
            tools: Tools::default(),
            tags: Tags::default(),
            prompt: AgentPrompt::from(""),
        }
    }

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

    pub fn model(mut self, model: impl Into<AgentModel>) -> Self {
        self.model = Some(model.into());
        self
    }

    pub fn harness(mut self, harness: Harness) -> Self {
        self.harness = harness;
        self
    }

    /// The command that runs this agent on `prompt`, through its harness.
    pub fn command(&self, prompt: &str) -> ShellCommand {
        self.harness.command(self, prompt)
    }

    pub fn tools(mut self, tools: impl Into<Tools>) -> Self {
        self.tools = tools.into();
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
    fn agent_full() {
        let agent = Agent::new("architect")
            .name("Bob")
            .emoji(Emoji::Hammer)
            .role("Software Architect")
            .description("Designs system architecture")
            .model("opus")
            .tools("Read, Grep")
            .tags("design, review")
            .prompt("You are a senior software architect.");
        assert_eq!(agent.id.as_str(), "architect");
        assert_eq!(agent.identity.name.unwrap().as_str(), "Bob");
        assert_eq!(
            agent.description,
            Some("Designs system architecture".to_string())
        );
        assert_eq!(agent.model, Some(AgentModel::from("opus")));
        assert_eq!(agent.tools.len(), 2);
        assert_eq!(agent.tags.len(), 2);
    }

    #[test]
    fn agent_minimal() {
        let agent = Agent::new("minimal").prompt("You help.");
        assert!(agent.identity.name.is_none());
        assert!(agent.model.is_none());
        assert!(agent.description.is_none());
        assert!(agent.tools.is_empty());
        assert!(agent.tags.is_empty());
    }

    #[test]
    fn tools_from_comma_separated() {
        let tools = Tools::from("Read, Grep, Write");
        assert_eq!(tools.len(), 3);
        assert_eq!(tools.iter().next().unwrap().as_str(), "Read");
    }

    #[test]
    fn tools_from_empty_string() {
        let tools = Tools::from("");
        assert!(tools.is_empty());
    }
}
