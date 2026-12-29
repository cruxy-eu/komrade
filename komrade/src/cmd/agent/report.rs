//! How this process says what happened to the agent of a session.

use std::path::PathBuf;
use std::time::Duration;

use komrade_agent_status::AgentReport;
use komrade_agents::{AgentCli, AgentEvent, AgentState, BlockedOn, Speaker};
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_dirs::KomradeDirs;
use komrade_machine::agent_files::AgentFiles;
use komrade_machine::dialog_files::DialogFiles;
use komrade_sessions_client::{self as wire, ReportAgent, SessionId, SessionsClient};
use tokio::time::Instant;

/// How long a report may take. Nobody waits longer for a daemon that hangs.
const REPORTED_WITHIN: Duration = Duration::from_secs(1);

/// Where a report goes.
#[derive(Clone)]
pub struct Reports {
    pub files: AgentFiles,
    pub dialogs: DialogFiles,
    /// The socket of the daemon.
    pub socket: PathBuf,
}

impl Reports {
    /// Those of the daemon that listens on `socket`.
    pub fn to(dirs: &KomradeDirs, socket: PathBuf) -> Self {
        Self {
            files: AgentFiles::new(dirs.agent_files()),
            dialogs: DialogFiles::new(dirs.dialogs()),
            socket,
        }
    }

    /// Leaves `report` on disk, for a daemon that does not listen now, and then tells the one that does. What fails is
    /// left out: an agent goes on as if komrade were not there.
    pub async fn send(&self, session: SessionId, report: AgentReport) {
        self.send_and_tell_until(session, report, Instant::now() + REPORTED_WITHIN)
            .await;
    }

    /// The same, and gives up at `told_by` on a daemon that does not take it. That one finds the report on disk when it
    /// looks at the session the next time.
    pub async fn send_and_tell_until(
        &self,
        session: SessionId,
        report: AgentReport,
        told_by: Instant,
    ) {
        let sent = self.leave_and_tell(session, report, told_by);
        let _ = tokio::time::timeout(REPORTED_WITHIN, sent).await;
    }

    async fn leave_and_tell(&self, session: SessionId, report: AgentReport, told_by: Instant) {
        let files = self.files.clone();
        let (id, left) = (session.clone(), report.clone());
        let _ = tokio::task::spawn_blocking(move || files.take(&id, left)).await;
        let configuration = ControlClientConfiguration {
            request_timeout: REPORTED_WITHIN,
            ..ControlClientConfiguration::new(self.socket.clone())
        };
        if let Ok(control) = ControlClient::new(configuration) {
            let told = SessionsClient::new(control);
            let report = as_told(session, report);
            let _ = tokio::time::timeout_at(told_by, told.report_agent(report)).await;
        }
    }
}

fn as_told(session: SessionId, report: AgentReport) -> ReportAgent {
    ReportAgent {
        session,
        cli: cli_as_told(report.cli),
        run: report.run.as_str().to_owned(),
        process: report.process,
        at: report.moment.at,
        order: report.moment.order,
        conversation: report.conversation.map(|id| id.as_str().to_owned()),
        event: match report.event {
            AgentEvent::Started => wire::AgentEvent::Started,
            AgentEvent::Became { state, who } => wire::AgentEvent::Became {
                status: state_as_told(state),
                who: match who {
                    Speaker::Agent => wire::Speaker::Agent,
                    Speaker::AgentAlone => wire::Speaker::AgentAlone,
                    Speaker::Helper { id } => wire::Speaker::Helper(id),
                },
            },
            AgentEvent::Opened => wire::AgentEvent::Opened,
            AgentEvent::Waits { on } => wire::AgentEvent::Waits { on: on_as_told(on) },
            AgentEvent::Ended => wire::AgentEvent::Ended,
        },
    }
}

pub fn cli_as_told(cli: AgentCli) -> wire::AgentCli {
    match cli {
        AgentCli::Claude => wire::AgentCli::Claude,
    }
}

fn state_as_told(state: AgentState) -> wire::AgentState {
    match state {
        AgentState::Idle => wire::AgentState::Idle,
        AgentState::Working => wire::AgentState::Working,
        AgentState::Done => wire::AgentState::Done,
        AgentState::Blocked { on } => wire::AgentState::Blocked {
            on: on.map(on_as_told),
        },
        AgentState::Error => wire::AgentState::Error,
    }
}

fn on_as_told(on: BlockedOn) -> wire::BlockedOn {
    match on {
        BlockedOn::Permission => wire::BlockedOn::Permission,
        BlockedOn::Question => wire::BlockedOn::Question,
        BlockedOn::Auth => wire::BlockedOn::Auth,
    }
}

#[cfg(test)]
mod tests {
    use komrade_agent_status::{AgentRun, Moment};
    use komrade_sessions_client::Place;

    use super::*;
    use crate::local_daemon::fake::{FakeDaemon, session_in};
    use crate::local_daemon::tests::soon;

    fn works() -> AgentReport {
        AgentReport {
            cli: AgentCli::Claude,
            run: AgentRun::new("one"),
            process: Some(31),
            moment: Moment {
                at: "2026-12-28T09:15:00Z".parse().unwrap(),
                order: 9,
            },
            conversation: None,
            event: AgentEvent::Became {
                state: AgentState::Working,
                who: Speaker::Agent,
            },
        }
    }

    fn starts() -> AgentReport {
        AgentReport {
            process: None,
            moment: Moment {
                at: "2026-12-28T09:14:00Z".parse().unwrap(),
                order: 8,
            },
            conversation: None,
            event: AgentEvent::Started,
            ..works()
        }
    }

    #[tokio::test]
    async fn a_report_is_told_to_the_daemon_and_left_for_the_next_one() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let dir = tempfile::tempdir().unwrap();
        let socket = daemon.socket().socket.unwrap();
        let reports = Reports::to(&KomradeDirs::at(dir.path()), socket);
        let id = SessionId::from("a1b2c3d4");

        soon(reports.send(id.clone(), starts())).await;
        soon(reports.send(id.clone(), works())).await;

        assert_eq!(
            daemon.asked(),
            [
                r#"{"session":"a1b2c3d4","cli":"claude","run":"one","at":"2026-12-28T09:14:00Z","order":8,"event":{"kind":"started"}}"#,
                r#"{"session":"a1b2c3d4","cli":"claude","run":"one","process":31,"at":"2026-12-28T09:15:00Z","order":9,"event":{"kind":"became","status":{"state":"working"},"who":"agent"}}"#,
            ]
        );
        let left = reports.files.read(&id).unwrap().unwrap();
        assert_eq!(left.status().unwrap().state, AgentState::Working);
    }

    #[tokio::test(start_paused = true)]
    async fn a_report_gives_up_on_a_daemon_that_hangs_when_it_is_told_to_and_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("hangs.sock");
        // It connects, and nobody ever answers.
        let _hangs = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let reports = Reports::to(&KomradeDirs::at(dir.path()), socket);
        let id = SessionId::from("a1b2c3d4");
        let start = Instant::now();
        let told_by = start + REPORTED_WITHIN / 5;

        let sent = reports.send_and_tell_until(id.clone(), starts(), told_by);
        sent.await;

        let took = start.elapsed();
        assert!(
            took >= REPORTED_WITHIN / 5 && took < REPORTED_WITHIN / 2,
            "{took:?}"
        );
        assert!(reports.files.read(&id).unwrap().is_some());
    }

    #[tokio::test]
    async fn a_report_is_left_when_no_daemon_listens() {
        let dir = tempfile::tempdir().unwrap();
        let reports = Reports::to(&KomradeDirs::at(dir.path()), dir.path().join("none.sock"));
        let id = SessionId::from("a1b2c3d4");

        soon(reports.send(id.clone(), starts())).await;

        assert!(reports.files.read(&id).unwrap().is_some());
    }
}
