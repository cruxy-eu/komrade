//! What is known of the sessions of the machine: what the daemon last said of each.

use std::collections::BTreeMap;

use komrade_kernel::SessionId;
use komrade_sessions_api::Session;

use crate::signs::Sign;
use crate::view::Stands;

/// Whether what the agents do counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentsAre {
    Known,
    /// The stream of the sessions ended.
    NotSaid,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Sessions {
    said: BTreeMap<SessionId, Session>,
}

impl Sessions {
    pub(crate) fn get(&self, id: &SessionId) -> Option<&Session> {
        self.said.get(id)
    }

    pub(crate) fn every_id(&self) -> impl Iterator<Item = &SessionId> {
        self.said.keys()
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = &Session> {
        self.said.values()
    }

    pub(crate) fn state(&mut self, said: Vec<Session>) {
        self.said = said.into_iter().map(|it| (it.id.clone(), it)).collect();
    }

    pub(crate) fn change(&mut self, session: Session) {
        self.said.insert(session.id.clone(), session);
    }

    pub(crate) fn remove(&mut self, id: &SessionId) {
        self.said.remove(id);
    }

    /// Forgets what the agent of each session did.
    pub(crate) fn drop_the_agents(&mut self) {
        for session in self.said.values_mut() {
            session.agent = None;
        }
    }

    /// The sign of the session `id`, which is that of its agent.
    pub(crate) fn sign(&self, id: &SessionId, agents: AgentsAre) -> Option<Sign> {
        match agents {
            AgentsAre::Known => Sign::of(self.get(id)?.agent?.status),
            AgentsAre::NotSaid => None,
        }
    }

    /// How the session `id` stands, when it is known.
    pub(crate) fn stands(&self, id: &SessionId) -> Option<Stands> {
        self.get(id).map(Stands::of)
    }
}
