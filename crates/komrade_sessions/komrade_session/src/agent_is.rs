use komrade_agent_status::AgentStanding;

use crate::session::Session;
use crate::sessions::TerminalState;

/// Whether an agent works in a session, itself or a helper of it, also while another of them waits for me.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentIs {
    Working,
    NotWorking,
    /// There was one, and nothing is known of it now: it may have exited.
    NotKnown,
}

impl AgentIs {
    /// What the agent of `session` does, whose terminal is in `state`, by what is known of its `standing`.
    pub fn of(session: &Session, state: TerminalState, standing: Option<&AgentStanding>) -> Self {
        if standing.is_some_and(AgentStanding::works) {
            return Self::Working;
        }
        let spoke = standing.is_some_and(|it| it.conversation.is_some());
        let had_one = session.conversation.is_some() || spoke;
        let says_nothing = standing.is_none_or(|it| it.status().is_none());
        let may_run = matches!(state, TerminalState::Live | TerminalState::Unknown);
        match had_one && says_nothing && may_run {
            true => Self::NotKnown,
            false => Self::NotWorking,
        }
    }
}

/// What became of an agent of which nothing is known any more: after a power cut nothing is left of what its hooks said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnheardAgent {
    /// It went with its terminal.
    Gone,
    NotKnown,
}

impl UnheardAgent {
    /// What became of the agent of a session whose terminal is in `state`.
    pub fn of(state: TerminalState) -> Self {
        match state {
            TerminalState::Down | TerminalState::Unreachable => Self::Gone,
            // A directory that is gone says nothing of the terminal.
            TerminalState::Live | TerminalState::Unknown | TerminalState::Gone => Self::NotKnown,
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;
    use komrade_agent_status::{AgentReport, AgentRun, Conversation, Moment};
    use komrade_agents::{AgentCli, AgentEvent, AgentState, ConversationId, Speaker};

    use super::*;
    use crate::session::any_session;

    fn after(events: &[(u64, AgentEvent)]) -> Option<AgentStanding> {
        events.iter().fold(None, |before, (order, event)| {
            let report = AgentReport {
                cli: AgentCli::Claude,
                run: AgentRun::new("one"),
                process: Some(100),
                moment: Moment {
                    at: DateTime::UNIX_EPOCH,
                    order: *order,
                },
                conversation: None,
                wants: None,
                event: event.clone(),
            };
            AgentStanding::after(before, report)
        })
    }

    fn own(state: AgentState) -> AgentEvent {
        let who = Speaker::Agent;
        AgentEvent::Became { state, who }
    }

    #[test]
    fn an_agent_of_which_nothing_is_known_is_gone_only_when_its_terminal_is_known_to_be() {
        for (state, became) in [
            (TerminalState::Down, UnheardAgent::Gone),
            (TerminalState::Unreachable, UnheardAgent::Gone),
            (TerminalState::Live, UnheardAgent::NotKnown),
            (TerminalState::Unknown, UnheardAgent::NotKnown),
            (TerminalState::Gone, UnheardAgent::NotKnown),
        ] {
            assert_eq!(UnheardAgent::of(state), became, "{state:?}");
        }
    }

    #[test]
    fn an_agent_is_not_known_only_when_one_was_there_that_says_nothing_and_may_run() {
        let id = ConversationId::new("7c41e0b2").unwrap();
        let cli = AgentCli::Claude;
        let none_yet = any_session().build();
        let had_one = Session {
            conversation: Some(Conversation { cli, id }),
            ..none_yet.clone()
        };
        let started = (1, AgentEvent::Started);
        let silent = after(std::slice::from_ref(&started));
        let works = after(&[started.clone(), (2, own(AgentState::Working))]);
        let done = after(&[started, (2, own(AgentState::Done))]);
        let (live, down) = (TerminalState::Live, TerminalState::Down);

        for (session, state, standing, is) in [
            (&none_yet, live, &None, AgentIs::NotWorking),
            (&none_yet, live, &silent, AgentIs::NotWorking),
            (&had_one, live, &None, AgentIs::NotKnown),
            (&had_one, TerminalState::Unknown, &silent, AgentIs::NotKnown),
            (&had_one, down, &silent, AgentIs::NotWorking),
            (&had_one, live, &done, AgentIs::NotWorking),
            (&none_yet, live, &works, AgentIs::Working),
        ] {
            let said = AgentIs::of(session, state, standing.as_ref());
            assert_eq!(said, is, "{state:?} {standing:?}");
        }
    }
}
