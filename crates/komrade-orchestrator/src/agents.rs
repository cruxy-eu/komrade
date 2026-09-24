//! The agents a phase can name.

use std::collections::HashMap;
use std::future::Future;

use komrade_agent::{Agent, AgentId};

/// The agents known right now, by id.
#[derive(Debug, Clone, Default)]
pub struct Agents(HashMap<AgentId, Agent>);

impl Agents {
    /// The agent called `id`, if it is defined.
    pub fn get(&self, id: &str) -> Option<&Agent> {
        self.0.get(&AgentId::from(id))
    }
}

impl FromIterator<Agent> for Agents {
    fn from_iter<I: IntoIterator<Item = Agent>>(agents: I) -> Self {
        Self(agents.into_iter().map(|a| (a.id.clone(), a)).collect())
    }
}

/// Where agent definitions come from.
///
/// Read on every pass, so a newly defined agent unblocks its phase without a
/// restart.
pub trait AgentCatalog: Send + Sync {
    /// Every agent defined right now; definitions that fail to load are left out.
    fn agents(&self) -> impl Future<Output = Agents> + Send;
}

/// A context that provides the agent catalog.
pub trait HasAgents: Send + Sync {
    type Agents: AgentCatalog;

    /// The agent catalog.
    fn agents(&self) -> Self::Agents;
}
