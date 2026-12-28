//! What the agents of the sessions on this machine do.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};
use komrade_agents::{AgentCli, AgentEvent, AgentState, BlockedOn};
use komrade_kernel::SessionId;
use komrade_machine::agent_files::AgentFiles;
use komrade_session::{AgentReport, AgentStanding};
use komrade_sessions_api as api;

/// What was heard of the agent of each session, held in memory. What the hooks left on disk fills in what this daemon
/// did not hear, as before it ran.
#[derive(Default)]
pub(crate) struct AgentsSeen {
    /// `None` when nothing is left anywhere, as in a test.
    files: Option<AgentFiles>,
    known: Mutex<BTreeMap<SessionId, AgentStanding>>,
}

impl AgentsSeen {
    pub(crate) fn over(files: AgentFiles) -> Self {
        Self {
            files: Some(files),
            known: Mutex::default(),
        }
    }

    /// Takes what happened to the agent of `session`, and says whether it does something else now. It waits for the disk.
    pub(crate) fn take(&self, session: SessionId, report: AgentReport) -> api::Reported {
        let left = self.left(&session);
        let mut known = self.known();
        let held = known.get(&session).cloned();
        let before = held.as_ref().and_then(AgentStanding::status);
        let Some(after) = AgentStanding::after(AgentStanding::later(held, left), report) else {
            return api::Reported::Unchanged;
        };
        let status = after.status();
        known.insert(session, after);
        if status == before {
            api::Reported::Unchanged
        } else {
            api::Reported::Changed
        }
    }

    /// What the agent of each of `sessions` does, which are all there are, at `now`. It waits for the disk.
    pub(crate) fn of_all(&self, sessions: &mut [api::Session], now: DateTime<Utc>) {
        let ids: BTreeSet<SessionId> = sessions.iter().map(|it| it.id.clone()).collect();
        if let Some(files) = &self.files
            && let Err(error) = files.keep_only(&ids)
        {
            tracing::warn!(%error, "what the agent of a session that ended left behind stays");
        }
        for session in sessions {
            session.agent = self.of(&session.id, now);
        }
        self.known().retain(|id, _| ids.contains(id));
    }

    fn of(&self, session: &SessionId, now: DateTime<Utc>) -> Option<api::Agent> {
        let left = self.left(session);
        let is_running = self.is_running(session);
        let mut known = self.known();
        let held = known.remove(session);
        let mut standing = AgentStanding::later(held, left)?;
        // An agent that started after it was looked for runs.
        if !is_running && standing.started_at < now {
            standing.end(now);
        }
        let said = standing.status().map(|status| api::Agent {
            cli: cli_to(standing.cli),
            status: state_to(status.state),
            since: status.since,
        });
        known.insert(session.clone(), standing);
        said
    }

    fn left(&self, session: &SessionId) -> Option<AgentStanding> {
        let read = self.files.as_ref()?.read(session);
        read.unwrap_or_else(|error| {
            tracing::warn!(%error, "what the hooks of an agent left is not known");
            None
        })
    }

    /// Whether the agent of `session` runs. It counts as running when that cannot be told: what it said last stands.
    fn is_running(&self, session: &SessionId) -> bool {
        let Some(files) = &self.files else {
            return true;
        };
        files.is_running(session).unwrap_or_else(|error| {
            tracing::warn!(%error, "whether an agent runs is not known");
            true
        })
    }

    fn known(&self) -> MutexGuard<'_, BTreeMap<SessionId, AgentStanding>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) fn report_from(report: api::ReportAgent) -> (SessionId, AgentReport) {
    let taken = AgentReport {
        cli: match report.cli {
            api::AgentCli::Claude => AgentCli::Claude,
        },
        at: report.at,
        event: match report.event {
            api::AgentEvent::Started => AgentEvent::Started,
            api::AgentEvent::Became { status, helper } => AgentEvent::Became {
                state: state_from(status),
                helper,
            },
            api::AgentEvent::Ended => AgentEvent::Ended,
        },
    };
    (report.session, taken)
}

fn cli_to(cli: AgentCli) -> api::AgentCli {
    match cli {
        AgentCli::Claude => api::AgentCli::Claude,
    }
}

fn state_to(state: AgentState) -> api::AgentState {
    match state {
        AgentState::Idle => api::AgentState::Idle,
        AgentState::Working => api::AgentState::Working,
        AgentState::Done => api::AgentState::Done,
        AgentState::Blocked { on } => api::AgentState::Blocked {
            on: on.map(|on| match on {
                BlockedOn::Permission => api::BlockedOn::Permission,
                BlockedOn::Question => api::BlockedOn::Question,
                BlockedOn::Auth => api::BlockedOn::Auth,
            }),
        },
        AgentState::Error => api::AgentState::Error,
    }
}

fn state_from(state: api::AgentState) -> AgentState {
    match state {
        api::AgentState::Idle => AgentState::Idle,
        api::AgentState::Working => AgentState::Working,
        api::AgentState::Done => AgentState::Done,
        api::AgentState::Blocked { on } => AgentState::Blocked {
            on: on.map(|on| match on {
                api::BlockedOn::Permission => BlockedOn::Permission,
                api::BlockedOn::Question => BlockedOn::Question,
                api::BlockedOn::Auth => BlockedOn::Auth,
            }),
        },
        api::AgentState::Error => AgentState::Error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> SessionId {
        SessionId::from("a1b2c3d4")
    }

    fn at(second: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(second, 0).unwrap()
    }

    fn report(second: i64, event: AgentEvent) -> AgentReport {
        AgentReport {
            cli: AgentCli::Claude,
            at: at(second),
            event,
        }
    }

    fn own(state: AgentState) -> AgentEvent {
        AgentEvent::Became {
            state,
            helper: None,
        }
    }

    fn state(agents: &AgentsSeen, now: i64) -> Option<api::AgentState> {
        Some(agents.of(&id(), at(now))?.status)
    }

    #[test]
    fn a_report_is_news_when_the_agent_does_something_else_after_it() {
        let agents = AgentsSeen::default();
        let working = || own(AgentState::Working);

        for (second, event, reported) in [
            (1, AgentEvent::Started, api::Reported::Unchanged),
            (2, working(), api::Reported::Changed),
            (3, working(), api::Reported::Unchanged),
            (4, own(AgentState::Done), api::Reported::Changed),
            (3, working(), api::Reported::Unchanged),
        ] {
            assert_eq!(agents.take(id(), report(second, event)), reported);
        }
        assert_eq!(state(&agents, 5), Some(api::AgentState::Done));
    }

    #[test]
    fn a_daemon_that_starts_again_knows_what_the_hooks_left() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let _runs = files.run(&id()).unwrap();
        files.take(&id(), report(1, AgentEvent::Started)).unwrap();
        let working = report(2, own(AgentState::Working));
        files.take(&id(), working).unwrap();
        let agents = AgentsSeen::over(files.clone());

        assert_eq!(state(&agents, 3), Some(api::AgentState::Working));

        // It hears more than was left.
        agents.take(id(), report(4, own(AgentState::Done)));
        assert_eq!(state(&agents, 5), Some(api::AgentState::Done));
        // It did not hear the last hook.
        let next = report(6, own(AgentState::Working));
        files.take(&id(), next).unwrap();
        assert_eq!(state(&agents, 7), Some(api::AgentState::Working));
    }

    #[test]
    fn an_agent_whose_process_is_gone_does_nothing_also_after_the_next_look() {
        let dir = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(dir.path());
        let runs = files.run(&id()).unwrap();
        files.take(&id(), report(1, AgentEvent::Started)).unwrap();
        let working = report(2, own(AgentState::Working));
        files.take(&id(), working).unwrap();
        let agents = AgentsSeen::over(files.clone());
        assert!(state(&agents, 3).is_some());

        drop(runs);
        assert_eq!(state(&agents, 4), None);
        // Another one starts, and did not say anything yet.
        let _runs = files.run(&id()).unwrap();
        assert_eq!(state(&agents, 5), None);
    }

    #[test]
    fn a_session_that_nobody_reported_of_has_no_agent_and_one_that_is_gone_is_forgotten() {
        let agents = AgentsSeen::default();
        assert_eq!(state(&agents, 1), None);

        agents.take(id(), report(1, AgentEvent::Started));
        agents.take(id(), report(2, own(AgentState::Working)));
        agents.of_all(&mut [], at(3));
        assert_eq!(state(&agents, 4), None);
    }
}
