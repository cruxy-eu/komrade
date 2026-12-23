//! A daemon with one session, which answers what a test tells it to, and says what it was asked.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use komrade_control_api::{Revision, RunId, Snapshot};
use komrade_control_server::{
    ControlPlane as Served, ControlServer, ControlServerConfiguration, FeatureServer, Publisher,
    Reply, SnapshotError,
};
use komrade_sessions_api::{
    EndSession, EndSessionError, EndSessionWithWorktree, Place, Session, SessionList,
    SessionListChange, Sessions, SessionsOperation, TerminalState, Timestamp, WorkToLose,
};
use komrade_workspaces_api::{
    EndWorkspaceError, Ended, RemoveWorkspace, Tree, TreeChange, Workspaces, WorkspacesOperation,
};
use tokio::net::UnixListener;

use crate::cmd::local_daemon::ControlPlane;
use crate::cmd::local_daemon::tests::at;

/// The session of the daemon, which lives in `place`, in a worktree that was made for it.
pub fn session_in(place: Place) -> Session {
    Session {
        id: "a1b2c3d4".into(),
        place,
        name: "login".to_owned(),
        terminal: "login".to_owned(),
        state: TerminalState::Live,
        directory: "/git/login".into(),
        branch: Some("login".to_owned()),
        prompt: None,
        started_at: Timestamp::UNIX_EPOCH,
    }
}

/// That the worktree of the session holds `uncommitted` files.
pub fn holding(uncommitted: usize) -> EndSessionError {
    EndSessionError::WorkWouldBeLost {
        directory: "/git/login".into(),
        lose: Box::new(WorkToLose {
            uncommitted,
            ..WorkToLose::default()
        }),
    }
}

/// What it answers, and what it was asked.
#[derive(Default)]
struct Script {
    sessions: Vec<Session>,
    with_worktree: Mutex<VecDeque<Result<(), EndSessionError>>>,
    of_workspace: Mutex<VecDeque<Result<Ended, EndWorkspaceError>>>,
    asked: Mutex<Vec<String>>,
}

impl Script {
    fn ask(&self, asked: impl Into<String>) {
        self.asked.lock().unwrap().push(asked.into());
    }
}

struct ScriptedSessions(Arc<Script>, Publisher<SessionListChange>);

impl FeatureServer for ScriptedSessions {
    type Feature = Sessions;

    async fn carry_out(&self, operation: SessionsOperation) -> Reply {
        let session = self.0.sessions[0].clone();
        match operation {
            SessionsOperation::EndSession(_) => {
                self.0.ask("end the session");
                Reply::of::<EndSession>(Ok(session))
            }
            SessionsOperation::EndSessionWithWorktree(end) => {
                let lose = end.lose.map_or(0, |lose| lose.uncommitted);
                self.0
                    .ask(format!("end the session and its worktree, losing {lose}"));
                let answer = self.0.with_worktree.lock().unwrap().pop_front();
                Reply::of::<EndSessionWithWorktree>(
                    answer.expect("an answer in the script").map(|()| session),
                )
            }
            other => panic!("the script has no answer to {other:?}"),
        }
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<SessionList>, SnapshotError> {
        Ok(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::INITIAL,
            state: SessionList {
                sessions: self.0.sessions.clone(),
                terminals: Vec::new(),
            },
        })
    }

    fn publisher(&self) -> &Publisher<SessionListChange> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

struct ScriptedWorkspaces(Arc<Script>, Publisher<TreeChange>);

impl FeatureServer for ScriptedWorkspaces {
    type Feature = Workspaces;

    async fn carry_out(&self, operation: WorkspacesOperation) -> Reply {
        match operation {
            WorkspacesOperation::RemoveWorkspace(remove) => {
                self.0.ask(format!("remove `{}`", remove.workspace));
                let answer = self.0.of_workspace.lock().unwrap().pop_front();
                Reply::of::<RemoveWorkspace>(answer.expect("an answer in the script"))
            }
            other => panic!("the script has no answer to {other:?}"),
        }
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<Tree>, SnapshotError> {
        Ok(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::INITIAL,
            state: Tree::default(),
        })
    }

    fn publisher(&self) -> &Publisher<TreeChange> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

/// The daemon, for as long as it is held.
pub struct ScriptedDaemon {
    pub plane: ControlPlane,
    script: Arc<Script>,
    _server: ControlServer,
    _directory: tempfile::TempDir,
}

impl ScriptedDaemon {
    /// It has `session`, and gives these answers, in order, to whoever ends it with its worktree, and to whoever
    /// removes a workspace.
    pub fn start(
        session: Session,
        with_worktree: impl IntoIterator<Item = Result<(), EndSessionError>>,
        of_workspace: impl IntoIterator<Item = Result<Ended, EndWorkspaceError>>,
    ) -> Self {
        let script = Arc::new(Script {
            sessions: vec![session],
            with_worktree: Mutex::new(with_worktree.into_iter().collect()),
            of_workspace: Mutex::new(of_workspace.into_iter().collect()),
            asked: Mutex::default(),
        });
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("daemon.sock");
        let mut served = Served::new(ControlServerConfiguration::default());
        let sessions = ScriptedSessions(Arc::clone(&script), Publisher::new());
        let workspaces = ScriptedWorkspaces(Arc::clone(&script), Publisher::new());
        served.mount(sessions).unwrap();
        served.mount(workspaces).unwrap();
        Self {
            plane: ControlPlane::at(at(&socket)).unwrap(),
            script,
            _server: ControlServer::start(served, UnixListener::bind(&socket).unwrap()),
            _directory: directory,
        }
    }

    /// What it was asked to do, in order.
    pub fn asked(&self) -> Vec<String> {
        self.script.asked.lock().unwrap().clone()
    }
}
