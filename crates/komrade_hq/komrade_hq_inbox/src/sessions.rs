//! What is known of the sessions of the machine: what the daemon last said of each.

use std::collections::{BTreeMap, BTreeSet};

use komrade_hq_shell::StartedBy;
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
    /// Those that I am ending, or ended, which no card has a line for. No other session has the ID of one.
    ending: BTreeSet<SessionId>,
}

impl Sessions {
    pub(crate) fn get(&self, id: &SessionId) -> Option<&Session> {
        self.said.get(id)
    }

    /// The daemon lists the sessions that komrade started, and no other tmux session among them.
    pub(crate) fn started_by(&self, id: &SessionId) -> StartedBy {
        match self.get(id) {
            Some(_) => StartedBy::Komrade,
            None => StartedBy::NotKnown,
        }
    }

    pub(crate) fn ends(&mut self, id: SessionId) {
        self.ending.insert(id);
    }

    pub(crate) fn did_not_end(&mut self, id: &SessionId) {
        self.ending.remove(id);
    }

    pub(crate) fn is_ending(&self, id: &SessionId) -> bool {
        self.ending.contains(id)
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
