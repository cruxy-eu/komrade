//! The sessions of `komrade-dev`, which run nowhere: they are listed, and opening one shows nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use komrade_kernel::{SessionId, WorkspaceAddress};
use komrade_sessions_api::{
    EndSessionError, OpenSessionError, Opened, Place, RenameSession, RenameSessionError, Session,
    StartSession, StartSessionError, TerminalState,
};
use komrade_sessions_server::{
    EndAllError, KeepPlacesError, ListSessionsError, SessionsContext, SessionsSeen, TerminalsSeen,
};

/// Why nothing but opening is done with a seeded session.
const RUNS_NOTHING: &str = "komrade-dev runs no sessions";

/// The seeded sessions, each free and live. Opening one is written to the log, and none is started, renamed or ended.
pub struct DevSessions {
    seeded: Vec<Session>,
}

impl DevSessions {
    pub fn seeded(seeded: Vec<SessionId>) -> Self {
        let mut seeded: Vec<Session> = seeded
            .into_iter()
            .map(|id| Session {
                place: Place::Free,
                name: id.to_string(),
                terminal: id.to_string(),
                state: TerminalState::Live,
                directory: format!("/dev/null/{id}").into(),
                id,
            })
            .collect();
        seeded.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
        Self { seeded }
    }

    fn holds(&self, id: &SessionId) -> bool {
        self.seeded.iter().any(|session| session.id == *id)
    }
}

impl SessionsContext for DevSessions {
    async fn list(&self) -> Result<SessionsSeen, ListSessionsError> {
        Ok(SessionsSeen {
            sessions: self.seeded.clone(),
            terminals: TerminalsSeen::Listed(Vec::new()),
        })
    }

    async fn start(&self, _: StartSession) -> Result<Session, StartSessionError> {
        Err(StartSessionError::NotStarted {
            reason: RUNS_NOTHING.to_owned(),
        })
    }

    async fn open(&self, id: SessionId) -> Result<Opened, OpenSessionError> {
        if self.holds(&id) {
            tracing::info!(%id, "a session would be opened");
            Ok(Opened::Shown)
        } else {
            Err(OpenSessionError::UnknownSession)
        }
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

    async fn end(&self, id: SessionId) -> Result<Session, EndSessionError> {
        if self.holds(&id) {
            Err(EndSessionError::NotEnded {
                reason: RUNS_NOTHING.to_owned(),
            })
        } else {
            Err(EndSessionError::UnknownSession)
        }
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
    async fn end_all_of(
        &self,
        _: WorkspaceAddress,
        _: BTreeMap<PathBuf, Place>,
        _: Vec<PathBuf>,
    ) -> Result<(), EndAllError> {
        Ok(())
    }
}
