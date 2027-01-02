//! The agents that start in new terminals, for which the daemon waits when it is told to stop.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use komrade_kernel::SessionId;
use tokio::sync::{Mutex, OwnedMutexGuard, watch};

/// The agents that did not say yet that they start: the command of each asks the daemon first. They are in memory alone,
/// since the next daemon finds the terminal alive.
#[derive(Clone, Default)]
pub(crate) struct AgentsAwaited(Arc<watch::Sender<Awaited>>);

#[derive(Default)]
struct Awaited {
    open: BTreeMap<u64, SessionId>,
    begun: u64,
    starts: Starts,
}

/// Whether terminals start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Starts {
    #[default]
    Go,
    /// For good: the agent of whoever still asks as the daemon goes would find nobody to ask.
    Stopped,
}

/// What whoever changes a session holds, and whoever starts a terminal.
#[derive(Default)]
pub(crate) struct Changing;

#[derive(Debug, thiserror::Error)]
#[error("the daemon stops, so it starts no terminal")]
pub(crate) struct DaemonStops;

/// It may still start after that.
#[derive(Debug, thiserror::Error)]
#[error("it did not say in time that it starts")]
pub(crate) struct NotStarted;

/// An agent is waited for until this is dropped, or it starts.
pub(crate) struct AgentAwaited {
    awaited: AgentsAwaited,
    number: u64,
}

impl AgentsAwaited {
    pub(crate) fn begin(&self, session: SessionId) -> AgentAwaited {
        let mut number = 0;
        self.0.send_modify(|awaited| {
            awaited.begun += 1;
            number = awaited.begun;
            awaited.open.insert(number, session);
        });
        AgentAwaited {
            awaited: self.clone(),
            number,
        }
    }

    /// A daemon that stops waits for the lock that `_changing` holds, so no terminal starts after that.
    pub(crate) fn may_start(
        &self,
        _changing: &OwnedMutexGuard<Changing>,
    ) -> Result<(), DaemonStops> {
        match self.0.borrow().starts {
            Starts::Go => Ok(()),
            Starts::Stopped => Err(DaemonStops),
        }
    }

    /// The agent of `session` starts, and its command asks nothing more.
    pub(crate) fn agent_starts(&self, session: &SessionId) {
        self.0
            .send_modify(|awaited| awaited.open.retain(|_, it| it != session));
    }

    async fn all_done(&self) {
        let mut awaited = self.0.subscribe();
        // It fails only once nobody holds them any more.
        let _ = awaited.wait_for(|awaited| awaited.open.is_empty()).await;
    }
}

impl AgentAwaited {
    /// Has the agent waited for until it starts, for `limit` at most: a command that failed says nothing.
    ///
    /// # Errors
    ///
    /// [`NotStarted`] when it did not start by then.
    pub(crate) async fn starts_within(self, limit: Duration) -> Result<(), NotStarted> {
        let mut awaited = self.awaited.0.subscribe();
        let starts = awaited.wait_for(|awaited| !awaited.open.contains_key(&self.number));
        let started = tokio::time::timeout(limit, starts).await;
        started.map(drop).map_err(|_| NotStarted)
    }
}

impl Drop for AgentAwaited {
    fn drop(&mut self) {
        self.awaited
            .0
            .send_modify(|awaited| drop(awaited.open.remove(&self.number)));
    }
}

/// What a daemon that is told to stop waits for while it still serves.
pub struct LastStarts {
    pub(crate) agents: AgentsAwaited,
    pub(crate) changing: Arc<Mutex<Changing>>,
}

/// Some agent did not start in time.
#[derive(Debug, thiserror::Error)]
#[error("an agent may not have started before the daemon stopped")]
pub struct StillStarting;

impl LastStarts {
    /// Has no terminal start any more, and waits until every agent starts, or could not.
    ///
    /// # Errors
    ///
    /// [`StillStarting`] when that takes longer than `limit`.
    pub async fn done(self, limit: Duration) -> Result<(), StillStarting> {
        self.agents
            .0
            .send_modify(|awaited| awaited.starts = Starts::Stopped);
        let done = async {
            // Whoever starts a terminal now asked whether it may before that.
            drop(self.changing.lock().await);
            self.agents.all_done().await;
        };
        let done = tokio::time::timeout(limit, done).await;
        done.map_err(|_| StillStarting)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_daemon_waits_for_every_agent_and_no_longer_than_it_may() {
        let agents = AgentsAwaited::default();
        let [one, other] = ["one", "other"].map(SessionId::from);
        let [first, _second] = [&one, &other].map(|id| agents.begin(id.clone()));
        let done = |limit| {
            let changing = Arc::default();
            let agents = agents.clone();
            LastStarts { agents, changing }.done(limit)
        };

        drop(first);
        let soon = Duration::from_millis(20);
        assert!(done(soon).await.is_err(), "one still starts");
        agents.agent_starts(&other);
        assert!(done(Duration::from_secs(10)).await.is_ok());
    }

    #[tokio::test]
    async fn an_agent_that_starts_is_told_from_one_that_does_not() {
        let agents = AgentsAwaited::default();
        let [one, other] = ["one", "other"].map(SessionId::from);
        let [starts, does_not] = [&one, &other].map(|id| agents.begin(id.clone()));

        agents.agent_starts(&one);

        assert!(starts.starts_within(Duration::from_secs(10)).await.is_ok());
        let soon = Duration::from_millis(20);
        assert!(does_not.starts_within(soon).await.is_err());
        assert!(agents.0.borrow().open.is_empty(), "neither is waited for");
    }

    #[test]
    fn the_agent_of_a_session_that_started_again_is_not_the_one_before() {
        let agents = AgentsAwaited::default();
        let id = SessionId::from("one");
        let before = agents.begin(id.clone());
        agents.agent_starts(&id);
        let _again = agents.begin(id);

        drop(before);

        assert_eq!(agents.0.borrow().open.len(), 1);
    }
}
