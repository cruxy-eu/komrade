//! What the dialog that starts work asks of the daemon: which projects and branches there are, what would be made of
//! my words, and making it.
//!
//! The daemon makes a workspace and starts its first session in one operation, and says what is there when a part of
//! that failed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use komrade_control_client::{ControlClient, SendError, StreamError};
use komrade_fleet_client::FleetClient;
use komrade_hq_shell::{Failure, NewSession, StartAnswer};
use komrade_hq_start::{NoAnswer, Outcome, Places};
use komrade_review_client::{ItemText, ReadItemText, ReviewClient};
use komrade_sessions_client::{
    AgentCli, AgentToStart, Place, Session, SessionsClient, StartSession, StartSessionError,
    StartSessionWithAgent,
};
use komrade_start_api::{
    Runs, StartWithSessionError, StartWorkspaceWithSession, StartedWithSession,
};
use komrade_workspaces_client::{
    BranchesToStartFrom, ListBranches, Proposals, ProposeWorkspace, StartWorkspace,
    StartWorkspaceError, WorkspaceAddress, WorkspacesClient,
};

use crate::follow::not_answered;

/// How often a question is asked again while the daemon reads the workspaces of a project, as it does when it starts.
const READING_TRIES: usize = 10;
const READING_FIRST_WAIT: Duration = Duration::from_millis(200);
const READING_LONGEST_WAIT: Duration = Duration::from_secs(3);

/// The features of the daemon that starting work takes.
#[derive(Clone)]
pub(crate) struct Starting {
    pub(crate) fleet: FleetClient,
    pub(crate) sessions: SessionsClient,
    /// What only reads: an answer comes at once, or not at all.
    pub(crate) asking: WorkspacesClient,
    /// What makes one, which takes as long as cloning a repository does.
    pub(crate) making: ControlClient,
    pub(crate) review: ReviewClient,
    pub(crate) socket: PathBuf,
}

/// Why a question got no answer.
enum Unasked {
    Refused(StartWorkspaceError),
    NotSent(SendError),
}

impl Starting {
    /// The projects, with the folders that they have. When only those are not known, there are none to choose from.
    pub(crate) async fn places(&self) -> Result<Places, String> {
        let fleet = self.fleet.directory().await;
        let fleet = fleet.map_err(|error| no_projects(&error, &self.socket))?;
        let tree = self.asking.tree().await.unwrap_or_else(|error| {
            tracing::warn!("the folders of the projects are not known: {error}");
            komrade_workspaces_client::Tree::default()
        });
        Ok(Places::of(fleet, &tree))
    }

    pub(crate) async fn branches(
        &self,
        list: ListBranches,
    ) -> Result<BranchesToStartFrom, NoAnswer> {
        let ask = || async {
            match self.asking.list_branches(list.clone()).await {
                Ok(Ok(branches)) => Ok(branches),
                Ok(Err(refused)) => Err(Unasked::Refused(refused)),
                Err(error) => Err(Unasked::NotSent(error)),
            }
        };
        let answered = ask.retry(while_it_reads()).when(is_reading).await;
        answered.map_err(|error| self.no_answer(&error))
    }

    pub(crate) async fn proposals(&self, propose: ProposeWorkspace) -> Result<Proposals, NoAnswer> {
        let ask = || async {
            match self.asking.propose_workspace(propose.clone()).await {
                Ok(Ok(proposed)) => Ok(proposed),
                Ok(Err(refused)) => Err(Unasked::Refused(refused)),
                Err(error) => Err(Unasked::NotSent(error)),
            }
        };
        let answered = ask.retry(while_it_reads()).when(is_reading).await;
        answered.map_err(|error| self.no_answer(&error))
    }

    fn no_answer(&self, error: &Unasked) -> NoAnswer {
        match error {
            Unasked::Refused(
                refused @ (StartWorkspaceError::NotLoaded { .. }
                | StartWorkspaceError::Unavailable { .. }),
            ) => NoAnswer::NotNow {
                reason: refused.to_string(),
            },
            Unasked::Refused(refused @ StartWorkspaceError::OfOtherProject { project, .. }) => {
                NoAnswer::OfOtherProject {
                    project: project.clone(),
                    reason: refused.to_string(),
                }
            }
            Unasked::Refused(refused @ StartWorkspaceError::OfNoProject { repository }) => {
                NoAnswer::OfNoProject {
                    repository: repository.clone(),
                    reason: refused.to_string(),
                }
            }
            Unasked::Refused(refused) => NoAnswer::Refused {
                reason: refused.to_string(),
            },
            Unasked::NotSent(error) => NoAnswer::NotNow {
                reason: not_answered(error, &self.socket, "start a workspace"),
            },
        }
    }

    /// What a pull request or an issue says now, or why that cannot be read.
    pub(crate) async fn item_text(&self, read: ReadItemText) -> Result<ItemText, String> {
        match self.review.read_item_text(read).await {
            Ok(read) => read.map_err(|error| error.to_string()),
            Err(error) => Err(match &*error {
                // What the others say is about something that is done.
                SendError::Unanswered { .. } => "the daemon gave no answer".to_owned(),
                SendError::Unavailable { .. } => error.to_string(),
                error => not_answered(
                    error,
                    &self.socket,
                    "read the text of a pull request or an issue",
                ),
            }),
        }
    }

    /// Makes the workspace, and starts a session in it that runs `session`, or none.
    pub(crate) async fn workspace(&self, start: StartWorkspace, session: Option<Runs>) -> Outcome {
        let Some(runs) = session else {
            return match self.making.send(start).await {
                Ok(Ok(workspace)) => Outcome::Made {
                    workspace: workspace.address,
                    session: None,
                },
                Ok(Err(refused)) => not_made(refused),
                Err(error) => self.no_outcome(&error),
            };
        };
        let start = StartWorkspaceWithSession {
            workspace: start,
            runs,
        };
        match self.making.send(start).await {
            Ok(Ok(StartedWithSession { workspace, session })) => Outcome::Made {
                workspace: workspace.address,
                session: Some(session.id),
            },
            Ok(Err(StartWithSessionError::NotMade { error })) => not_made(*error),
            Ok(Err(StartWithSessionError::NoDirectory { workspace })) => {
                Outcome::SessionNotStarted {
                    workspace: workspace.address,
                    directory: None,
                    reason: "it has no directory on this machine".to_owned(),
                }
            }
            Ok(Err(StartWithSessionError::SessionNotStarted { workspace, error })) => {
                not_started(workspace.address, workspace.directory, error)
            }
            Err(error) => match &*error {
                SendError::Unavailable { .. } => Outcome::NotAnswered {
                    reason: "the daemon runs, but its workspaces or its sessions do not, or they broke off. Its log \
                             says why."
                        .to_owned(),
                },
                error => self.no_outcome(error),
            },
        }
    }

    /// What is known of a workspace when the daemon gave no answer of its own.
    fn no_outcome(&self, error: &SendError) -> Outcome {
        let reason = not_answered(error, &self.socket, "start a workspace");
        match may_be_done(error) {
            true => Outcome::NotAnswered { reason },
            false => Outcome::NotMade { reason },
        }
    }

    /// Starts a session in `workspace`, which is at `directory`, after the first one did not start.
    pub(crate) async fn session(
        &self,
        workspace: WorkspaceAddress,
        directory: PathBuf,
        runs: Runs,
    ) -> Outcome {
        let place = Place::Workspace {
            workspace: workspace.clone(),
        };
        let what = what_starts(&runs);
        match self.start(directory.clone(), Some(place), runs).await {
            Ok(Ok(session)) => Outcome::Made {
                workspace,
                session: Some(session.id),
            },
            Ok(Err(refused)) => not_started(workspace, Some(directory), refused),
            Err(error) => {
                let reason = not_answered(&error, &self.socket, what);
                match may_be_done(&error) {
                    true => Outcome::SessionNotAnswered { workspace, reason },
                    false => Outcome::SessionNotStarted {
                        workspace,
                        directory: Some(directory),
                        reason,
                    },
                }
            }
        }
    }

    /// Starts a session in `directory`, in the place that the directory is of.
    pub(crate) async fn in_place(&self, directory: PathBuf, runs: NewSession) -> StartAnswer {
        let runs = match runs {
            NewSession::Claude => Runs::Agent {
                agent: AgentToStart {
                    cli: AgentCli::Claude,
                    model: None,
                    message: None,
                },
            },
            NewSession::Shell => Runs::Shell,
        };
        let what = what_starts(&runs);
        match self.start(directory, None, runs).await {
            Ok(Ok(session)) => StartAnswer::Started(session.id),
            Ok(Err(StartSessionError::AgentNotStarted { id, reason })) => {
                StartAnswer::WithoutItsAgent {
                    session: id,
                    reason,
                }
            }
            Ok(Err(StartSessionError::NotKnown { reason })) => {
                StartAnswer::Failed(Failure::NotKnown { reason })
            }
            Ok(Err(refused)) => StartAnswer::Failed(refused_with(&refused)),
            Err(error) => StartAnswer::Failed(failure(&error, &self.socket, what)),
        }
    }

    async fn start(
        &self,
        directory: PathBuf,
        place: Option<Place>,
        runs: Runs,
    ) -> exn::Result<Result<Session, StartSessionError>, SendError> {
        let command = match runs {
            Runs::Shell => None,
            Runs::Command { command } => Some(command),
            Runs::Agent { agent } => {
                let start = StartSessionWithAgent {
                    directory,
                    place,
                    name: None,
                    agent,
                };
                return self.sessions.start_session_with_agent(start).await;
            }
        };
        let start = StartSession {
            directory,
            place,
            name: None,
            prompt: None,
            command,
        };
        self.sessions.start_session(start).await
    }
}

/// Why the workspaces made none, or not all of it.
fn not_made(refused: StartWorkspaceError) -> Outcome {
    match refused {
        StartWorkspaceError::NotFinished { workspace, reason } => {
            Outcome::Unfinished { workspace, reason }
        }
        refused => Outcome::NotMade {
            reason: refused.to_string(),
        },
    }
}

/// Why `workspace`, which is at `directory`, has no session that runs what I asked for.
fn not_started(
    workspace: WorkspaceAddress,
    directory: Option<PathBuf>,
    refused: StartSessionError,
) -> Outcome {
    match refused {
        StartSessionError::CommandNotStarted { id, reason } => Outcome::CommandNotStarted {
            workspace,
            session: id,
            reason,
        },
        StartSessionError::AgentNotStarted { id, reason } => Outcome::AgentNotStarted {
            workspace,
            session: id,
            reason,
        },
        StartSessionError::NotKnown { reason } => Outcome::SessionNotAnswered { workspace, reason },
        refused @ (StartSessionError::DirectoryUnusable { .. }
        | StartSessionError::WorktreeNotMade { .. }
        | StartSessionError::NotStarted { .. }) => Outcome::SessionNotStarted {
            workspace,
            directory,
            reason: refused.to_string(),
        },
    }
}

/// What a daemon that is too old for it cannot do.
fn what_starts(runs: &Runs) -> &'static str {
    match runs {
        Runs::Shell | Runs::Command { .. } => "start a session",
        Runs::Agent { .. } => "start an agent",
    }
}

fn while_it_reads() -> ExponentialBuilder {
    ExponentialBuilder::default()
        .with_min_delay(READING_FIRST_WAIT)
        .with_max_delay(READING_LONGEST_WAIT)
        .with_max_times(READING_TRIES)
}

fn is_reading(error: &Unasked) -> bool {
    matches!(
        error,
        Unasked::Refused(StartWorkspaceError::NotLoaded { .. })
    )
}

/// What the daemon refused to do, in its words.
pub(crate) fn refused_with(refused: &impl std::fmt::Display) -> Failure {
    Failure::NotDone {
        reason: refused.to_string(),
    }
}

/// What came of asking the daemon on `socket` to do `what` when it gave no answer of its own.
pub(crate) fn failure(error: &SendError, socket: &Path, what: &str) -> Failure {
    let reason = not_answered(error, socket, what);
    match may_be_done(error) {
        true => Failure::NotKnown { reason },
        false => Failure::NotDone { reason },
    }
}

/// Whether the daemon may have done what it did not answer.
fn may_be_done(error: &SendError) -> bool {
    match error {
        SendError::Unanswered { .. } | SendError::Unreadable | SendError::Unavailable { .. } => {
            true
        }
        SendError::Unreachable
        | SendError::NotServed { .. }
        | SendError::NotRead { .. }
        | SendError::NotProven { .. } => false,
    }
}

/// Why it is not known which projects there are.
fn no_projects(error: &StreamError, socket: &Path) -> String {
    match error {
        StreamError::Unreachable => not_answered(&SendError::Unreachable, socket, ""),
        StreamError::NotServed { .. } => "The daemon is older than this app and knows no \
             projects. Start it again with this komrade."
            .to_owned(),
        error => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use komrade_control_api::{Actor, Revision, RunId, Snapshot};
    use komrade_control_client::ControlClientConfiguration;
    use komrade_control_server::{
        ControlPlane, ControlServer, ControlServerConfiguration, FeatureServer, MayFollow,
        Publisher, Reply, SnapshotError,
    };
    use komrade_sessions_client::TerminalState;
    use komrade_start_api::{Start, StartOperation};
    use komrade_workspaces_client::{Placement, Workspace};
    use tokio::net::UnixListener;

    use super::*;

    type Answer = Result<StartedWithSession, StartWithSessionError>;

    /// The service of a daemon that starts a workspace with its session, which gives one answer. None says that it does
    /// not run.
    struct Service {
        answer: Mutex<Option<Answer>>,
        publisher: Publisher<()>,
    }

    impl FeatureServer for Service {
        type Feature = Start;

        async fn carry_out(&self, _: Actor, operation: StartOperation) -> Reply {
            let StartOperation::StartWorkspaceWithSession(start) = operation;
            assert_eq!(start.runs, Runs::Shell);
            match self.answer.lock().unwrap().take() {
                Some(answer) => Reply::of::<StartWorkspaceWithSession>(answer),
                None => Reply::unavailable(),
            }
        }

        fn may_follow(&self, _: &Actor) -> MayFollow {
            MayFollow::No
        }

        async fn snapshot(&self) -> exn::Result<Snapshot<()>, SnapshotError> {
            Ok(Snapshot {
                run: RunId::from_random_bits(1),
                revision: Revision::INITIAL,
                state: (),
            })
        }

        fn publisher(&self) -> &Publisher<()> {
            &self.publisher
        }

        fn followers_changed(&self, _: usize) {}
    }

    /// What HQ makes of `answer` to a workspace with a shell.
    async fn outcome_of(answer: Option<Answer>) -> Outcome {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane
            .mount(Service {
                answer: Mutex::new(answer),
                publisher: Publisher::new(),
            })
            .unwrap();
        let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
        let control = ControlClient::new(ControlClientConfiguration::new(&socket)).unwrap();
        let starting = Starting {
            fleet: FleetClient::new(control.clone()),
            sessions: SessionsClient::new(control.clone()),
            asking: WorkspacesClient::new(control.clone()),
            review: ReviewClient::new(control.clone()),
            making: control,
            socket,
        };
        let start = StartWorkspace {
            project: "kp".parse().unwrap(),
            folders: vec![],
            prompt: "metrics".to_owned(),
            name: None,
            branch: None,
            repositories: vec![],
            base: None,
            parent: None,
            placement: Placement::default(),
            first_session: None,
        };
        let outcome = starting.workspace(start, Some(Runs::Shell)).await;
        server.stop().await;
        outcome
    }

    fn address() -> WorkspaceAddress {
        "kp/metrics".parse().unwrap()
    }

    fn workspace(directory: Option<&str>) -> Workspace {
        Workspace {
            address: address(),
            placed_at: None,
            title: "metrics".to_owned(),
            prompt: None,
            placement: Placement::default(),
            machine: "laptop".parse().unwrap(),
            directory: directory.map(Into::into),
            parent: None,
            first_session: None,
            repositories: vec![],
            can_join: vec![],
            worktrees: vec![],
            archived_at: None,
            unfinished: None,
        }
    }

    fn session() -> Session {
        Session {
            id: "a1b2c3d4".into(),
            place: Place::Workspace {
                workspace: address(),
            },
            name: "terminal".to_owned(),
            terminal: "kp/metrics/terminal".to_owned(),
            state: TerminalState::Live,
            directory: "/git/kp/metrics".into(),
            branch: None,
            prompt: None,
            started_at: komrade_sessions_client::Timestamp::UNIX_EPOCH,
            agent: None,
            conversation: None,
            role: komrade_sessions_client::SessionRole::Other,
        }
    }

    #[tokio::test]
    async fn one_question_makes_the_workspace_and_its_session() {
        let made = StartedWithSession {
            workspace: workspace(Some("/git/kp/metrics")),
            session: session(),
        };

        assert_eq!(
            outcome_of(Some(Ok(made))).await,
            Outcome::Made {
                workspace: address(),
                session: Some(session().id),
            }
        );
    }

    #[tokio::test]
    async fn without_an_answer_it_is_not_known_whether_the_workspace_was_made() {
        let outcome = outcome_of(None).await;

        let Outcome::NotAnswered { reason } = outcome else {
            panic!("it may be there: {outcome:?}");
        };
        assert!(
            reason.contains("its workspaces or its sessions"),
            "{reason}"
        );
    }

    #[tokio::test]
    async fn a_workspace_that_is_not_finished_is_there_and_one_that_is_refused_is_not() {
        let not_made = |error| {
            Some(Err(StartWithSessionError::NotMade {
                error: Box::new(error),
            }))
        };
        let reason = || "the disk is full".to_owned();
        let not_finished = StartWorkspaceError::NotFinished {
            workspace: address(),
            reason: reason(),
        };
        let refused = StartWorkspaceError::NoRepository {
            project: "kp".parse().unwrap(),
        };
        let said = refused.to_string();

        assert_eq!(
            outcome_of(not_made(not_finished)).await,
            Outcome::Unfinished {
                workspace: address(),
                reason: reason(),
            }
        );
        assert_eq!(
            outcome_of(not_made(refused)).await,
            Outcome::NotMade { reason: said }
        );
    }

    #[tokio::test]
    async fn what_is_there_without_its_session_says_so_and_where_it_can_start_again() {
        let directory = "/git/kp/metrics";
        let reason = || "no tmux".to_owned();
        let failed = |error| {
            Some(Err(StartWithSessionError::SessionNotStarted {
                workspace: Box::new(workspace(Some(directory))),
                error,
            }))
        };
        let id = || session().id;

        let not_started = StartSessionError::NotStarted { reason: reason() };
        let said = not_started.to_string();
        assert_eq!(
            outcome_of(failed(not_started)).await,
            Outcome::SessionNotStarted {
                workspace: address(),
                directory: Some(directory.into()),
                reason: said,
            }
        );
        let not_known = StartSessionError::NotKnown { reason: reason() };
        assert_eq!(
            outcome_of(failed(not_known)).await,
            Outcome::SessionNotAnswered {
                workspace: address(),
                reason: reason(),
            },
            "starting it again could make two"
        );
        let without_agent = StartSessionError::AgentNotStarted {
            id: id(),
            reason: reason(),
        };
        assert_eq!(
            outcome_of(failed(without_agent)).await,
            Outcome::AgentNotStarted {
                workspace: address(),
                session: id(),
                reason: reason(),
            }
        );
        let nowhere = StartWithSessionError::NoDirectory {
            workspace: Box::new(workspace(None)),
        };
        assert_eq!(
            outcome_of(Some(Err(nowhere))).await,
            Outcome::SessionNotStarted {
                workspace: address(),
                directory: None,
                reason: "it has no directory on this machine".to_owned(),
            }
        );
    }

    #[test]
    fn a_daemon_that_was_never_reached_did_nothing_and_one_that_fell_silent_may_have() {
        assert!(!may_be_done(&SendError::Unreachable));
        let not_served = SendError::NotServed {
            feature: "workspaces",
            operation: "start-workspace",
        };
        assert!(!may_be_done(&not_served));
        let unanswered = SendError::Unanswered {
            feature: "workspaces",
            operation: "start-workspace",
        };
        assert!(may_be_done(&unanswered));

        let socket = Path::new("/run/daemon.sock");
        let of = |error: &SendError| failure(error, socket, "start a session");
        assert!(matches!(of(&unanswered), Failure::NotKnown { .. }));
        assert!(matches!(
            of(&SendError::Unreachable),
            Failure::NotDone { .. }
        ));
    }
}
