//! How this process says what happened to the agent of a session.

use std::path::PathBuf;
use std::time::Duration;

use komrade_agent_status::AgentReport;
use komrade_agents::{AgentCli, AgentEvent, AgentState, BlockedOn, Speaker};
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_dirs::KomradeDirs;
use komrade_machine::agent_files::{AgentFiles, AgentFilesError};
use komrade_machine::dialog_files::DialogFiles;
use komrade_sessions_client::{self as wire, ReportAgent, SessionId, SessionsClient, Token};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::local_daemon::asking::Asks;

/// How long a report may take. Nobody waits longer for a daemon that hangs.
const REPORTED_WITHIN: Duration = Duration::from_secs(1);

/// Where a report goes.
#[derive(Clone)]
pub struct Reports {
    pub files: AgentFiles,
    pub dialogs: DialogFiles,
    /// The socket of the daemon.
    pub socket: PathBuf,
    /// Who reports.
    pub asks: Asks,
    /// [`REPORTED_WITHIN`], but for a test, which may run on a machine that is busy.
    pub within: Duration,
}

impl Reports {
    /// Those of the daemon that listens on `socket`, from whoever `asks`.
    pub fn to(dirs: &KomradeDirs, socket: PathBuf, asks: Asks) -> Self {
        Self {
            files: AgentFiles::new(dirs.agent_files()),
            dialogs: DialogFiles::new(dirs.dialogs()),
            socket,
            asks,
            within: REPORTED_WITHIN,
        }
    }

    /// Leaves `report` on disk, for a daemon that does not listen now, and then tells the one that does. What fails is
    /// left out: an agent goes on as if komrade were not there. Gives up at `told_by` on a daemon that does not take it.
    /// That one finds the report on disk when it looks at the session the next time.
    pub async fn send_and_tell_until(
        &self,
        session: SessionId,
        report: AgentReport,
        told_by: Instant,
    ) {
        let told_by = told_by.min(Instant::now() + self.within);
        let sent = self.leave_and_tell(session, report, told_by);
        let _ = tokio::time::timeout(self.within, sent).await;
    }

    /// The same without `told_by`, for the start or the end of an agent, which nobody reports again: a disk that is slow does not keep it
    /// from the daemon. Returns what still writes it, after the same time at most.
    pub async fn send_start_or_end(
        &self,
        session: SessionId,
        report: AgentReport,
    ) -> Option<JoinHandle<Result<(), AgentFilesError>>> {
        let now = Instant::now();
        let mut writing = self.leave(session.clone(), report.clone());
        let left = tokio::time::timeout_at(now + self.within / 2, &mut writing).await;
        let told_by = now + self.within;
        let told = self.tell(as_told(session, report), told_by);
        let _ = tokio::time::timeout_at(told_by, told).await;
        left.is_err().then_some(writing)
    }

    fn leave(
        &self,
        session: SessionId,
        report: AgentReport,
    ) -> JoinHandle<Result<(), AgentFilesError>> {
        let files = self.files.clone();
        tokio::task::spawn_blocking(move || files.take(&session, report))
    }

    async fn leave_and_tell(&self, session: SessionId, report: AgentReport, told_by: Instant) {
        let _ = self.leave(session.clone(), report.clone()).await;
        let told = self.tell(as_told(session, report), told_by);
        let _ = tokio::time::timeout_at(told_by, told).await;
    }

    /// Without a proof when the one with it does not arrive in half of the time: what an agent does counts all the same,
    /// and the daemon takes the same report twice as one.
    ///
    /// A command goes another way, as [`as_proven`](crate::local_daemon::asking::as_proven) says: it is me only when the
    /// daemon refuses its proof.
    async fn tell(&self, report: ReportAgent, told_by: Instant) {
        let now = Instant::now();
        let half = now + told_by.saturating_duration_since(now) / 2;
        let proven = tokio::time::timeout_at(half, self.tell_proven(report.clone())).await;
        if let Ok(Some(())) = proven {
            return;
        }
        if let Some(daemon) = self.daemon(None) {
            let _ = daemon.report_agent(report).await;
        }
    }

    /// `None` when there is no proof, and when the daemon did not take the report with it.
    async fn tell_proven(&self, report: ReportAgent) -> Option<()> {
        let daemon = self.daemon(Some(self.token().await?))?;
        daemon.report_agent(report).await.ok().map(|_| ())
    }

    async fn token(&self) -> Option<Token> {
        match &self.asks {
            Asks::WithToken(token) => Some(token.clone()),
            Asks::AsSession(session) => {
                let daemon = self.daemon(None)?;
                let taken = daemon.take_session_token(session.clone()).await;
                Some(taken.ok()?.ok()?.token)
            }
            Asks::Me => None,
        }
    }

    fn daemon(&self, token: Option<Token>) -> Option<SessionsClient> {
        let control = ControlClient::new(ControlClientConfiguration {
            request_timeout: self.within,
            token,
            ..ControlClientConfiguration::new(self.socket.clone())
        });
        control.ok().map(SessionsClient::new)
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
        wants: report.wants.map(|it| wire::WantsToRun::new(it.as_str())),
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
    use crate::local_daemon::fake::{
        FakeDaemon, TOKEN_NOT_CHECKED, TOKEN_OF_THE_SESSION, TOKEN_THAT_HANGS, session_in,
    };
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
            wants: None,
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
            wants: None,
            event: AgentEvent::Started,
            ..works()
        }
    }

    async fn send(reports: &Reports, id: &SessionId, report: AgentReport) {
        let told_by = Instant::now() + reports.within;
        soon(reports.send_and_tell_until(id.clone(), report, told_by)).await;
    }

    #[tokio::test]
    async fn a_report_is_told_to_the_daemon_and_left_for_the_next_one() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let dir = tempfile::tempdir().unwrap();
        let socket = daemon.socket().socket.unwrap();
        let reports = Reports {
            within: Duration::from_secs(20),
            ..Reports::to(&KomradeDirs::at(dir.path()), socket, Asks::Me)
        };
        let id = SessionId::from("a1b2c3d4");

        send(&reports, &id, starts()).await;
        send(&reports, &id, works()).await;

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

    #[tokio::test]
    async fn the_end_of_an_agent_is_told_while_the_disk_is_slow_and_is_written_after_it() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let dir = tempfile::tempdir().unwrap();
        let dirs = KomradeDirs::at(dir.path());
        let reports = Reports {
            // The half of it is waited for in full.
            within: Duration::from_secs(4),
            ..Reports::to(&dirs, daemon.socket().socket.unwrap(), Asks::Me)
        };
        let id = SessionId::from("a1b2c3d4");
        reports.files.take(&id, starts()).unwrap();
        // Nothing is written while this is held, as on a disk that does not answer.
        let disk = std::fs::File::open(dirs.agent_files().join("writing.lock")).unwrap();
        disk.lock().unwrap();
        let ended = AgentReport {
            event: AgentEvent::Ended,
            ..works()
        };

        let writing = soon(reports.send_start_or_end(id.clone(), ended)).await;

        let asked = daemon.asked();
        assert!(
            asked[0].contains(r#""event":{"kind":"ended"}"#),
            "{asked:?}"
        );
        let ended = || reports.files.read(&id).unwrap().unwrap().ended;
        assert_eq!(ended(), None);
        disk.unlock().unwrap();
        soon(writing.unwrap()).await.unwrap().unwrap();
        assert_eq!(ended(), Some(9));
    }

    #[tokio::test]
    async fn an_agent_that_starts_on_a_slow_disk_is_told_and_its_first_hook_is_left() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let dir = tempfile::tempdir().unwrap();
        let dirs = KomradeDirs::at(dir.path());
        let reports = Reports {
            // The half of it is waited for in full.
            within: Duration::from_secs(4),
            ..Reports::to(&dirs, daemon.socket().socket.unwrap(), Asks::Me)
        };
        let (id, another) = (SessionId::from("a1b2c3d4"), SessionId::from("e5f6a7b8"));
        reports.files.take(&another, starts()).unwrap();
        // Nothing is written while this is held, as on a disk that does not answer.
        let disk = std::fs::File::open(dirs.agent_files().join("writing.lock")).unwrap();
        disk.lock().unwrap();

        let writing = soon(reports.send_start_or_end(id.clone(), starts())).await;

        assert!(writing.is_some(), "the disk answers");
        let asked = daemon.asked();
        assert!(
            asked[0].contains(r#""event":{"kind":"started"}"#),
            "{asked:?}"
        );
        disk.unlock().unwrap();

        // What still writes the start is gone once this process is the agent.
        let elsewhere = KomradeDirs::at(tempfile::tempdir_in(dir.path()).unwrap().path());
        let reports = Reports::to(&elsewhere, dir.path().join("none.sock"), Asks::Me);
        send(&reports, &id, works()).await;
        let left = reports.files.read(&id).unwrap().unwrap();
        assert_eq!(left.status().unwrap().state, AgentState::Working);
    }

    #[tokio::test(start_paused = true)]
    async fn a_report_gives_up_on_a_daemon_that_hangs_when_it_is_told_to_and_is_left() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("hangs.sock");
        // It connects, and nobody ever answers.
        let _hangs = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let reports = Reports::to(&KomradeDirs::at(dir.path()), socket, Asks::Me);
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
    async fn a_report_shows_who_it_is_from_and_counts_also_when_that_is_not_proven() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let dir = tempfile::tempdir().unwrap();
        let socket = daemon.socket().socket.unwrap();
        let id = SessionId::from("a1b2c3d4");
        let token = |token| Asks::WithToken(Token::new(token).unwrap());

        for asks in [
            token(TOKEN_OF_THE_SESSION),
            Asks::AsSession(id.clone()),
            token("a1b2c3d4.of-another-daemon"),
            token(TOKEN_NOT_CHECKED),
            token(TOKEN_THAT_HANGS),
            Asks::Me,
        ] {
            // The half of it is waited for in full where the daemon hangs.
            let within = match asks == token(TOKEN_THAT_HANGS) {
                true => Duration::from_secs(4),
                false => Duration::from_secs(20),
            };
            let reports = Reports {
                within,
                ..Reports::to(&KomradeDirs::at(dir.path()), socket.clone(), asks)
            };
            send(&reports, &id, starts()).await;
        }

        let report = daemon.asked().swap_remove(0);
        assert_eq!(daemon.asked(), vec![report; 6]);
        let shown = ["session", "session", "me", "me", "me", "me"];
        assert_eq!(daemon.reported_as(), shown);
    }

    #[tokio::test]
    async fn a_report_is_left_when_no_daemon_listens() {
        let dir = tempfile::tempdir().unwrap();
        let reports = Reports::to(
            &KomradeDirs::at(dir.path()),
            dir.path().join("none.sock"),
            Asks::Me,
        );
        let id = SessionId::from("a1b2c3d4");

        send(&reports, &id, starts()).await;

        assert!(reports.files.read(&id).unwrap().is_some());
    }
}
