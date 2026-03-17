use std::collections::HashMap;

use crate::agent::{Agent, AgentId, AgentTag};

/// In-memory store for agent definitions.
pub struct AgentRegistry {
    agents: HashMap<AgentId, Agent>,
}

impl AgentRegistry {
    pub fn new() -> Self {
        Self {
            agents: HashMap::new(),
        }
    }

    /// Inserts an agent by its id, overwriting on collision.
    pub fn register(&mut self, agent: Agent) {
        self.agents.insert(agent.id.clone(), agent);
    }

    pub fn get(&self, id: &AgentId) -> Option<&Agent> {
        self.agents.get(id)
    }

    /// Returns all registered agents in arbitrary order.
    pub fn list(&self) -> Vec<&Agent> {
        self.agents.values().collect()
    }

    /// Returns agents that have the given tag.
    pub fn find_by_tag(&self, tag: &AgentTag) -> Vec<&Agent> {
        self.agents
            .values()
            .filter(|a| a.tags.contains(tag))
            .collect()
    }
}

impl Default for AgentRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{AgentIdentity, AgentName, AgentPrompt, AgentRole, Emoji, Tags};

    fn make_agent(id: &str, tags: &[&str]) -> Agent {
        Agent {
            id: AgentId::from(id),
            identity: AgentIdentity {
                name: AgentName::from(id),
                emoji: Emoji::Sparkles,
                role: AgentRole::from("Test"),
            },
            description: String::new(),
            model: None,
            tools: vec![],
            tags: Tags::new(tags.iter().map(|t| AgentTag::from(*t)).collect()),
            prompt: AgentPrompt::from("prompt"),
        }
    }

    #[test]
    fn register_and_get() {
        let mut registry = AgentRegistry::new();
        registry.register(make_agent("architect", &[]));
        let agent = registry.get(&AgentId::from("architect")).unwrap();
        assert_eq!(agent.id.as_str(), "architect");
    }

    #[test]
    fn register_overwrites_on_collision() {
        let mut registry = AgentRegistry::new();
        let mut first = make_agent("architect", &[]);
        first.description = "first".to_string();
        registry.register(first);

        let mut second = make_agent("architect", &[]);
        second.description = "second".to_string();
        registry.register(second);

        let agent = registry.get(&AgentId::from("architect")).unwrap();
        assert_eq!(agent.description, "second");
    }

    #[test]
    fn list_returns_all_agents() {
        let mut registry = AgentRegistry::new();
        registry.register(make_agent("a", &[]));
        registry.register(make_agent("b", &[]));
        registry.register(make_agent("c", &[]));
        assert_eq!(registry.list().len(), 3);
    }

    #[test]
    fn find_by_tag() {
        let mut registry = AgentRegistry::new();
        registry.register(make_agent("a", &["design", "review"]));
        registry.register(make_agent("b", &["review"]));
        registry.register(make_agent("c", &["ops"]));

        let design = registry.find_by_tag(&AgentTag::from("design"));
        assert_eq!(design.len(), 1);
        assert_eq!(design[0].id.as_str(), "a");

        let review = registry.find_by_tag(&AgentTag::from("review"));
        assert_eq!(review.len(), 2);

        let missing = registry.find_by_tag(&AgentTag::from("nonexistent"));
        assert!(missing.is_empty());
    }

    #[test]
    fn empty_registry() {
        let registry = AgentRegistry::new();
        assert!(registry.list().is_empty());
        assert!(registry.get(&AgentId::from("nope")).is_none());
        assert!(registry.find_by_tag(&AgentTag::from("any")).is_empty());
    }
}
