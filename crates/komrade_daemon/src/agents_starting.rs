//! The agents that new sessions start with, until the command that becomes each asked what to start it with.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use komrade_kernel::SessionId;
use komrade_sessions_api::{
    AgentStartTaken, AgentToStart, StartTicket, TakeAgentStart, TakeAgentStartError,
};
use tokio::sync::oneshot;

/// They are in memory alone, each for as long as its [`Expected`] is there: nothing of a first message is kept.
#[derive(Default)]
pub(crate) struct AgentsStarting {
    asked: Mutex<BTreeMap<SessionId, Waiting>>,
    /// Those that go on with a conversation, once for each [`GoesOn`]. They ask for nothing.
    going_on: Mutex<Vec<SessionId>>,
}

struct Waiting {
    agent: AgentToStart,
    ticket: StartTicket,
    /// Hears that the agent was taken, or why it does not start.
    answer: oneshot::Sender<Result<(), String>>,
}

/// An agent goes on in a session, or may, until this is dropped.
pub(crate) struct GoesOn {
    starting: Arc<AgentsStarting>,
    session: SessionId,
}

/// An agent that is to be taken. It is forgotten when this is dropped.
pub(crate) struct Expected {
    starting: Arc<AgentsStarting>,
    session: SessionId,
    ticket: StartTicket,
    answer: oneshot::Receiver<Result<(), String>>,
}

impl AgentsStarting {
    /// Holds `agent` for the one who takes it in `session` with the ticket that this makes.
    pub(crate) fn expect(self: &Arc<Self>, session: SessionId, agent: AgentToStart) -> Expected {
        let (answer, hears) = oneshot::channel();
        let ticket = StartTicket::new(format!("{:032x}", rand::random::<u128>()));
        let waiting = Waiting {
            agent,
            ticket: ticket.clone(),
            answer,
        };
        self.waiting().insert(session.clone(), waiting);
        Expected {
            starting: Arc::clone(self),
            session,
            ticket,
            answer: hears,
        }
    }

    /// Says that an agent goes on in `session`, for as long as what this returns is there.
    pub(crate) fn goes_on(self: &Arc<Self>, session: SessionId) -> GoesOn {
        self.going_on().push(session.clone());
        GoesOn {
            starting: Arc::clone(self),
            session,
        }
    }

    /// Whether an agent is about to start in `session`: its shell runs its command, or will, and that did not take it yet.
    pub(crate) fn is_pending(&self, session: &SessionId) -> bool {
        self.waiting().contains_key(session) || self.going_on().contains(session)
    }

    /// Hands the agent out once. Whoever has no right to it takes it from nobody either.
    pub(crate) fn take(
        &self,
        take: TakeAgentStart,
    ) -> Result<AgentStartTaken, TakeAgentStartError> {
        let mut waiting = self.waiting();
        let is_for_them = waiting
            .get(&take.session)
            .is_some_and(|it| it.ticket == take.ticket && it.agent.cli == take.cli);
        let taken = is_for_them.then(|| waiting.remove(&take.session)).flatten();
        let Waiting { agent, answer, .. } = taken.ok_or(TakeAgentStartError::NothingAsked)?;
        // Whoever waited for it may have stopped.
        let (agent, said) = match take.refused {
            None => (Some(agent), Ok(())),
            Some(reason) => (None, Err(reason)),
        };
        let _ = answer.send(said);
        Ok(AgentStartTaken { agent })
    }

    fn waiting(&self) -> MutexGuard<'_, BTreeMap<SessionId, Waiting>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn going_on(&self) -> MutexGuard<'_, Vec<SessionId>> {
        self.going_on.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Expected {
    /// What whoever takes it has to say.
    pub(crate) fn ticket(&self) -> &StartTicket {
        &self.ticket
    }

    /// Returns once the agent was taken, or why it was not within `limit`.
    pub(crate) async fn within(mut self, limit: Duration) -> Result<(), String> {
        match tokio::time::timeout(limit, &mut self.answer).await {
            Ok(Ok(said)) => said,
            Ok(Err(_)) | Err(_) => Err(
                "its command did not answer in time, so the configuration of the shell in the terminal may still run, \
                 or have started another program in its place"
                    .to_owned(),
            ),
        }
    }
}

impl Drop for GoesOn {
    fn drop(&mut self) {
        let mut going_on = self.starting.going_on();
        if let Some(at) = going_on.iter().position(|it| *it == self.session) {
            going_on.swap_remove(at);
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

    fn take(ticket: &StartTicket, refused: Option<&str>) -> TakeAgentStart {
        TakeAgentStart {
            session: id(),
            ticket: ticket.clone(),
            cli: AgentCli::Claude,
            refused: refused.map(str::to_owned),
        }
    }

    #[tokio::test]
    async fn an_agent_is_taken_once() {
        let starting = Arc::new(AgentsStarting::default());
        let expected = starting.expect(id(), agent());

        let ticket = expected.ticket().clone();
        let taken = starting.take(take(&ticket, None)).unwrap();
        assert_eq!(taken.agent, Some(agent()));
        assert_eq!(
            starting.take(take(&ticket, None)),
            Err(TakeAgentStartError::NothingAsked)
        );
        assert_eq!(expected.within(SOON).await, Ok(()));
    }

    #[test]
    fn an_agent_is_pending_until_it_is_taken_and_one_that_goes_on_until_that_is_let_go() {
        let starting = Arc::new(AgentsStarting::default());
        assert!(!starting.is_pending(&id()));

        let expected = starting.expect(id(), agent());
        assert!(starting.is_pending(&id()));
        starting.take(take(expected.ticket(), None)).unwrap();
        assert!(!starting.is_pending(&id()));

        let goes_on = [starting.goes_on(id()), starting.goes_on(id())];
        let [first, second] = goes_on;
        drop(first);
        assert!(starting.is_pending(&id()), "it was started again since");
        drop(second);
        assert!(!starting.is_pending(&id()));
    }

    #[tokio::test]
    async fn one_without_the_ticket_gets_nothing_and_is_in_nobodys_way() {
        let starting = Arc::new(AgentsStarting::default());
        let expected = starting.expect(id(), agent());
        let other = starting.expect(SessionId::from("e5f6a7b8"), agent());

        for refused in [None, Some("not here")] {
            for ticket in [&StartTicket::new(""), other.ticket()] {
                assert_eq!(
                    starting.take(take(ticket, refused)),
                    Err(TakeAgentStartError::NothingAsked)
                );
            }
        }
        let taken = starting.take(take(expected.ticket(), None)).unwrap();
        assert_eq!(taken.agent, Some(agent()));
    }

    #[tokio::test]
    async fn whoever_waits_hears_why_an_agent_does_not_start_and_nobody_gets_its_message() {
        let starting = Arc::new(AgentsStarting::default());
        let expected = starting.expect(id(), agent());

        let taken = starting
            .take(take(expected.ticket(), Some("not here")))
            .unwrap();
        assert_eq!(taken.agent, None);
        assert_eq!(expected.within(SOON).await, Err("not here".to_owned()));
    }

    #[tokio::test]
    async fn an_agent_that_nobody_takes_is_forgotten() {
        let starting = Arc::new(AgentsStarting::default());
        let expected = starting.expect(id(), agent());

        let ticket = expected.ticket().clone();
        assert!(expected.within(SOON).await.is_err());
        assert_eq!(
            starting.take(take(&ticket, None)),
            Err(TakeAgentStartError::NothingAsked)
        );
    }
}
