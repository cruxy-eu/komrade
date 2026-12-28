//! The agents that new sessions start with, until the command that becomes each asked what to start it with.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use komrade_kernel::SessionId;
use komrade_sessions_api::{AgentStartTaken, AgentToStart, TakeAgentStart, TakeAgentStartError};
use tokio::sync::oneshot;

/// They are in memory alone, each for as long as its [`Expected`] is there: nothing of a first message is kept.
#[derive(Default)]
pub(crate) struct AgentsStarting(Mutex<BTreeMap<SessionId, Waiting>>);

struct Waiting {
    agent: AgentToStart,
    /// Hears that the agent was taken, or why it does not start.
    answer: oneshot::Sender<Result<(), String>>,
}

/// An agent that is to be taken. It is forgotten when this is dropped.
pub(crate) struct Expected {
    starting: Arc<AgentsStarting>,
    session: SessionId,
    answer: oneshot::Receiver<Result<(), String>>,
}

impl AgentsStarting {
    /// Holds `agent` for whoever takes it in `session`.
    pub(crate) fn expect(self: &Arc<Self>, session: SessionId, agent: AgentToStart) -> Expected {
        let (answer, hears) = oneshot::channel();
        self.waiting()
            .insert(session.clone(), Waiting { agent, answer });
        Expected {
            starting: Arc::clone(self),
            session,
            answer: hears,
        }
    }

    pub(crate) fn take(
        &self,
        take: TakeAgentStart,
    ) -> Result<AgentStartTaken, TakeAgentStartError> {
        let mut waiting = self.waiting();
        let is_asked = waiting
            .get(&take.session)
            .is_some_and(|it| it.agent.cli == take.cli);
        let taken = waiting.remove(&take.session).filter(|_| is_asked);
        let Waiting { agent, answer } = taken.ok_or(TakeAgentStartError::NothingAsked)?;
        // Whoever waited for it may have stopped.
        let (agent, said) = match take.refused {
            None => (Some(agent), Ok(())),
            Some(reason) => (None, Err(reason)),
        };
        let _ = answer.send(said);
        Ok(AgentStartTaken { agent })
    }

    fn waiting(&self) -> MutexGuard<'_, BTreeMap<SessionId, Waiting>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Expected {
    /// Returns once the agent was taken, or why it was not within `limit`.
    pub(crate) async fn within(mut self, limit: Duration) -> Result<(), String> {
        match tokio::time::timeout(limit, &mut self.answer).await {
            Ok(Ok(said)) => said,
            Ok(Err(_)) | Err(_) => Err("its command did not answer in the terminal".to_owned()),
        }
    }
}

impl Drop for Expected {
    fn drop(&mut self) {
        self.starting.waiting().remove(&self.session);
    }
}

#[cfg(test)]
mod tests {
    use komrade_sessions_api::{AgentCli, FirstMessage};

    use super::*;

    const SOON: Duration = Duration::from_millis(20);

    fn id() -> SessionId {
        SessionId::from("a1b2c3d4")
    }

    fn agent() -> AgentToStart {
        AgentToStart {
            cli: AgentCli::Claude,
            model: None,
            message: Some(FirstMessage::new("fix\nit").unwrap()),
        }
    }

    fn take(refused: Option<&str>) -> TakeAgentStart {
        TakeAgentStart {
            session: id(),
            cli: AgentCli::Claude,
            refused: refused.map(str::to_owned),
        }
    }

    #[tokio::test]
    async fn an_agent_is_taken_once() {
        let starting = Arc::new(AgentsStarting::default());
        let expected = starting.expect(id(), agent());

        let taken = starting.take(take(None)).unwrap();
        assert_eq!(taken.agent, Some(agent()));
        assert_eq!(
            starting.take(take(None)),
            Err(TakeAgentStartError::NothingAsked)
        );
        assert_eq!(expected.within(SOON).await, Ok(()));
    }

    #[tokio::test]
    async fn whoever_waits_hears_why_an_agent_does_not_start_and_nobody_gets_its_message() {
        let starting = Arc::new(AgentsStarting::default());
        let expected = starting.expect(id(), agent());

        let taken = starting.take(take(Some("not here"))).unwrap();
        assert_eq!(taken.agent, None);
        assert_eq!(expected.within(SOON).await, Err("not here".to_owned()));
    }

    #[tokio::test]
    async fn an_agent_that_nobody_takes_is_forgotten() {
        let starting = Arc::new(AgentsStarting::default());
        let expected = starting.expect(id(), agent());

        assert!(expected.within(SOON).await.is_err());
        assert_eq!(
            starting.take(take(None)),
            Err(TakeAgentStartError::NothingAsked)
        );
    }
}
