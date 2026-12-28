//! The sessions of `komrade-dev`, which run nowhere: they are listed, opening one shows nothing, and the terminal of
//! each is made up.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use komrade_control_server::AttachError;
use komrade_kernel::{SessionId, WorkspaceAddress};
use komrade_sessions_api::{
    Caller, EndSession, EndSessionError, OpenTerminal, OpenTerminalError, Opened, Place,
    PruneSessionsError, Pruned, ReadTerminalError, RenameSession, RenameSessionError, Screen,
    Session, StartSession, StartSessionError, StartShellError, StartTerminalError, StartedBy,
    StartedShell, StartedTerminal, Terminal, TerminalEnd, TerminalName, TerminalOf,
    TerminalOutcome, TerminalState, TerminalView, Timestamp, Window,
};
use komrade_sessions_server::{
    EndAllError, KeepPlacesError, ListSessionsError, SessionOfWorkspace, SessionsContext,
    SessionsSeen, TerminalsSeen, WhileWorking,
};

use crate::terminal::DevTerminal;

/// Why nothing but opening is done with a seeded session.
const RUNS_NOTHING: &str = "komrade-dev runs no sessions";

/// The seeded sessions, each free and live, next to a tmux session that I would have started by hand. Opening one is
/// written to the log, and none is started, renamed or ended.
pub struct DevSessions {
    seeded: Vec<Session>,
    by_hand: Terminal,
}

impl DevSessions {
    pub fn seeded() -> Self {
        let seeded = vec![
            seed(
                "0099aabb",
                "chore/cleanup",
                "remove dead code",
                "2026-06-20T11:00:00Z",
            ),
            seed(
                "a1b2c3d4",
                "feat/login",
                "add login form",
                "2026-06-25T14:32:00Z",
            ),
            seed(
                "e5f6a7b8",
                "fix/api-timeout",
                "fix the api timeout",
                "2026-06-26T09:10:00Z",
            ),
        ];
        let by_hand = Terminal {
            name: "notes".to_owned(),
            place: Place::Free,
            directory: "/dev/null/notes".into(),
            started_by: StartedBy::NotKnown,
            is_shell: true,
            attached: true,
            windows: vec![Window {
                index: 0,
                name: "vim".to_owned(),
                active: true,
            }],
        };
        Self { seeded, by_hand }
    }

    fn find(&self, id: &SessionId) -> Option<&Session> {
        self.seeded.iter().find(|session| session.id == *id)
    }

    fn holds(&self, id: &SessionId) -> bool {
        self.find(id).is_some()
    }

    fn runs(&self, terminal: &str) -> bool {
        self.by_hand.name == terminal || self.seeded.iter().any(|it| it.terminal == terminal)
    }
}

/// A free session that is live, in a directory that is nowhere.
fn seed(id: &str, branch: &str, prompt: &str, started_at: &str) -> Session {
    Session {
        id: SessionId::from(id),
        place: Place::Free,
        name: id.to_owned(),
        terminal: id.to_owned(),
        state: TerminalState::Live,
        directory: format!("/dev/null/{id}").into(),
        branch: Some(branch.to_owned()),
        prompt: Some(prompt.to_owned()),
        started_at: started_at.parse().unwrap_or(Timestamp::UNIX_EPOCH),
        agent: None,
        conversation: None,
    }
}

impl SessionsContext for DevSessions {
    type Attached = DevTerminal;

    async fn list(&self) -> Result<SessionsSeen, ListSessionsError> {
        Ok(SessionsSeen {
            sessions: self.seeded.clone(),
            terminals: TerminalsSeen::Listed(vec![self.by_hand.clone()]),
        })
    }

    async fn start(&self, _: StartSession) -> Result<Session, StartSessionError> {
        Err(StartSessionError::NotStarted {
            reason: RUNS_NOTHING.to_owned(),
        })
    }

    async fn rename(&self, rename: RenameSession) -> Result<Session, RenameSessionError> {
        if self.holds(&rename.id) {
            Err(RenameSessionError::NotRenamed {
                reason: RUNS_NOTHING.to_owned(),
            })
        } else {
            Err(RenameSessionError::UnknownSession)
        }
    }

    async fn end(&self, end: EndSession) -> Result<Session, EndSessionError> {
        if self.holds(&end.id) {
            Err(EndSessionError::NotEnded {
                reason: RUNS_NOTHING.to_owned(),
            })
        } else {
            Err(EndSessionError::UnknownSession)
        }
    }

    /// Every seeded session is live, so none is pruned.
    async fn prune(&self, _: Vec<SessionId>) -> Result<Pruned, PruneSessionsError> {
        Ok(Pruned {
            sessions: Vec::new(),
        })
    }

    async fn start_terminal(&self, id: SessionId) -> Result<StartedTerminal, StartTerminalError> {
        let session = self.find(&id).ok_or(StartTerminalError::UnknownSession)?;
        Ok(StartedTerminal {
            outcome: TerminalOutcome::Ran,
            session: session.clone(),
        })
    }

    async fn start_shell(&self, _: PathBuf) -> Result<StartedShell, StartShellError> {
        Err(StartShellError::NotStarted {
            reason: RUNS_NOTHING.to_owned(),
        })
    }

    async fn open(&self, open: OpenTerminal) -> Result<Opened, OpenTerminalError> {
        match &open.of {
            TerminalOf::Session { id } if !self.holds(id) => {
                return Err(OpenTerminalError::UnknownSession);
            }
            TerminalOf::Terminal { name } if !self.runs(name.as_str()) => {
                return Err(OpenTerminalError::UnknownTerminal);
            }
            TerminalOf::Shell { .. } => {
                return Err(OpenTerminalError::NotStarted {
                    reason: RUNS_NOTHING.to_owned(),
                });
            }
            of => tracing::info!(?of, client = ?open.client, "a terminal would be shown"),
        }
        Ok(Opened::Shown)
    }

    async fn read_terminal(&self, terminal: TerminalName) -> Result<Screen, ReadTerminalError> {
        if !self.runs(terminal.as_str()) {
            return Err(ReadTerminalError::UnknownTerminal);
        }
        Ok(Screen {
            text: format!("$ # the screen of {}\n", terminal.as_str()),
        })
    }

    async fn attach(
        &self,
        id: SessionId,
        view: TerminalView,
    ) -> Result<DevTerminal, AttachError<TerminalEnd>> {
        let session = self.find(&id).ok_or(AttachError::NotKnown)?;
        Ok(DevTerminal::of(&session.terminal, view))
    }

    async fn state_places(&self, _: BTreeMap<PathBuf, Place>) -> Result<(), KeepPlacesError> {
        Ok(())
    }

    async fn enroll(&self, _: WorkspaceAddress, _: &Path) -> Result<(), KeepPlacesError> {
        Ok(())
    }

    async fn keep_places(&self) -> Result<(), KeepPlacesError> {
        Ok(())
    }

    /// None of the seeded sessions is in a workspace, so each is vacant.
    async fn sessions_of(
        &self,
        _: &WorkspaceAddress,
        _: BTreeMap<PathBuf, Place>,
    ) -> Result<Vec<SessionOfWorkspace>, ListSessionsError> {
        Ok(Vec::new())
    }

    async fn end_all_of(
        &self,
        _: WorkspaceAddress,
        _: BTreeMap<PathBuf, Place>,
        _: Vec<PathBuf>,
        _: WhileWorking,
        _: Option<Caller>,
    ) -> Result<(), EndAllError> {
        Ok(())
    }
}
