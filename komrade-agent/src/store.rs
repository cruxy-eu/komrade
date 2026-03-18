use std::collections::HashMap;

use futures::stream;

use crate::prelude::*;

/// Registers agent definitions.
pub trait AgentRegistry {
    fn register(&mut self, agent: Agent);
}

/// In-memory store for agent definitions.
///
/// Holds loaders and implements `AgentLoader` by combining all their streams.
pub struct AgentStore {
    agents: HashMap<AgentId, Agent>,
    loaders: Vec<Box<dyn AgentLoader + Send>>,
}

impl AgentStore {
    pub fn new() -> Self {
        Self {
            agents: HashMap::new(),
            loaders: Vec::new(),
        }
    }

    pub fn add_loader(&mut self, loader: impl AgentLoader + Send + 'static) {
        self.loaders.push(Box::new(loader));
    }

    pub fn get(&self, id: &AgentId) -> Option<&Agent> {
        self.agents.get(id)
    }

    /// Returns all registered agents in arbitrary order.
    pub fn list(&self) -> Vec<&Agent> {
        self.agents.values().collect()
    }

    /// Returns agents that have the given tag.
    pub fn find_by_tag(&self, tag: &Tag) -> Vec<&Agent> {
        self.agents
            .values()
            .filter(|a| a.tags.contains(tag))
            .collect()
    }
}

impl AgentRegistry for AgentStore {
    fn register(&mut self, agent: Agent) {
        self.agents.insert(agent.id.clone(), agent);
    }
}

impl AgentLoader for AgentStore {
    fn load(&self) -> AgentStream {
        let streams: Vec<_> = self.loaders.iter().map(|l| l.load()).collect();
        Box::pin(stream::select_all(streams))
    }
}

impl Default for AgentStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use futures::TryStreamExt;

    use super::*;
    use crate::prelude::*;

    #[test]
    fn register_and_get() {
        let mut store = AgentStore::new();
        store.register(Agent::builder("architect").build());
        let agent = store.get(&AgentId::from("architect")).unwrap();
        assert_eq!(agent.id.as_str(), "architect");
    }

    #[test]
    fn register_overwrites_on_collision() {
        let mut store = AgentStore::new();
        store.register(Agent::builder("architect").description("first").build());
        store.register(Agent::builder("architect").description("second").build());

        let agent = store.get(&AgentId::from("architect")).unwrap();
        assert_eq!(agent.description, Some("second".to_string()));
    }

    #[test]
    fn list_returns_all_agents() {
        let mut store = AgentStore::new();
        store.register(Agent::builder("a").build());
        store.register(Agent::builder("b").build());
        store.register(Agent::builder("c").build());
        assert_eq!(store.list().len(), 3);
    }

    #[test]
    fn find_by_tag() {
        let mut store = AgentStore::new();
        store.register(Agent::builder("a").tags("design, review").build());
        store.register(Agent::builder("b").tags("review").build());
        store.register(Agent::builder("c").tags("ops").build());

        let design = store.find_by_tag(&Tag::from("design"));
        assert_eq!(design.len(), 1);
        assert_eq!(design[0].id.as_str(), "a");

        let review = store.find_by_tag(&Tag::from("review"));
        assert_eq!(review.len(), 2);

        let missing = store.find_by_tag(&Tag::from("nonexistent"));
        assert!(missing.is_empty());
    }

    #[test]
    fn empty_store() {
        let store = AgentStore::new();
        assert!(store.list().is_empty());
        assert!(store.get(&AgentId::from("nope")).is_none());
        assert!(store.find_by_tag(&Tag::from("any")).is_empty());
    }

    #[tokio::test]
    async fn load_combines_loaders() {
        let dir1 = tempfile::TempDir::new().unwrap();
        let dir2 = tempfile::TempDir::new().unwrap();

        std::fs::write(
            dir1.path().join("a.md"),
            "---\nidentity:\n  name: Alice\n  emoji: sparkles\n  role: Helper\n---\nHi.\n",
        )
        .unwrap();
        std::fs::write(
            dir2.path().join("b.md"),
            "---\nidentity:\n  name: Bob\n  emoji: hammer\n  role: Builder\n---\nHey.\n",
        )
        .unwrap();

        let mut store = AgentStore::new();
        store.add_loader(FsAgentLoader::new(dir1.path()));
        store.add_loader(FsAgentLoader::new(dir2.path()));

        let agents: Vec<_> = store.load().try_collect().await.unwrap();
        assert_eq!(agents.len(), 2);
    }
}
