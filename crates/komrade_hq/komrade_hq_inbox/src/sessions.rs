//! What is known of the sessions of the machine: what the daemon last said of each, and which of them wrote me a
//! message that waits for me.

use std::collections::BTreeMap;

use komrade_hq_shell::Timestamp;
use komrade_kernel::SessionId;
use komrade_sessions_api::Session;

use crate::mail::WaitingMail;
use crate::signs::Sign;
use crate::view::Stands;

/// Whether what the agents do counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentsAre {
    Known,
    /// The stream of the sessions ended. What waits for me does so still: my mailbox says that.
    NotSaid,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Sessions {
    said: BTreeMap<SessionId, Session>,
    /// Since when a message waits for me, by the session that wrote it.
    wait_since: BTreeMap<SessionId, Timestamp>,
}

impl Sessions {
    pub(crate) fn get(&self, id: &SessionId) -> Option<&Session> {
        self.said.get(id)
    }

    /// Each that somebody knows of. One may be named twice.
    pub(crate) fn every_id(&self) -> impl Iterator<Item = &SessionId> {
        self.said.keys().chain(self.wait_since.keys())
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

    /// Forgets what the agent of each session did. What waits for me is said by somebody else.
    pub(crate) fn drop_the_agents(&mut self) {
        for session in self.said.values_mut() {
            session.agent = None;
        }
    }

    pub(crate) fn wait_for(&mut self, mail: &[WaitingMail]) {
        self.wait_since.clear();
        for waiting in mail {
            if let Some(session) = &waiting.session {
                let since = self.wait_since.entry(session.clone());
                let since = since.or_insert(waiting.since);
                *since = waiting.since.min(*since);
            }
        }
    }

    /// The sign of the session `id`: that of its agent, or that it waits for me when a message of it does and its agent
    /// needs me less than that.
    pub(crate) fn sign(&self, id: &SessionId, agents: AgentsAre) -> Option<Sign> {
        let of_its_mail = self.wait_since.get(id).map(|_| Sign::Waits);
        let of_its_agent = match agents {
            AgentsAre::Known => self.sign_of_the_agent(id),
            AgentsAre::NotSaid => None,
        };
        of_its_agent.into_iter().chain(of_its_mail).min()
    }

    /// How the session `id` stands, when it is known.
    pub(crate) fn stands(&self, id: &SessionId) -> Option<Stands> {
        let session = self.get(id)?;
        let sign = self.sign(id, AgentsAre::Known);
        // An agent that waits says since when itself.
        let is_of_its_mail = sign == Some(Sign::Waits) && self.sign_of_the_agent(id) != sign;
        let since = self.wait_since.get(id).filter(|_| is_of_its_mail);
        Some(match since {
            Some(since) => Stands::waiting(*since, session.state),
            None => Stands::of(session),
        })
    }

    fn sign_of_the_agent(&self, id: &SessionId) -> Option<Sign> {
        Sign::of(self.get(id)?.agent?.status)
    }
}
