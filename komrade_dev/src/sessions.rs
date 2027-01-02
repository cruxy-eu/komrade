//! The sessions of `komrade-dev`, which run nowhere: they are listed, opening one shows nothing, and the terminal of
//! each is made up.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use komrade_control_api::{Actor, Token};
use komrade_control_server::{AttachError, NotProven};
use komrade_kernel::{AskedBy, SessionAddress, SessionId, WorkspaceAddress};
use komrade_session::{TokenKey, proven_by};
use komrade_sessions_api::{
    Caller, EndSession, EndSessionError, OpenTerminal, OpenTerminalError, Opened, Place,
    PruneSessionsError, Pruned, ReadTerminalError, RenameSession, RenameSessionError, Running,
    Screen, Session, SessionToken, SetMainSessionError, StartSession, StartSessionError,
    StartShellError, StartTerminalError, StartedBy, StartedShell, StartedTerminal,
    TakeSessionTokenError, Terminal, TerminalEnd, TerminalName, TerminalOf, TerminalOutcome,
    TerminalState, TerminalView, Timestamp, WhatRunsError, Window,
};
use komrade_sessions_server::{
    AgentIs, EndAllError, KeepPlacesError, ListSessionsError, SessionAddresses, SessionOfWorkspace,
    SessionsContext, SessionsSeen, TerminalsSeen, WhileWorking,
};

use crate::fleet::ROOT;
use crate::terminal::DevTerminal;

/// Why nothing but opening is done with a seeded session.
const RUNS_NOTHING: &str = "komrade-dev runs no sessions";

/// Why no session has a token.
const NO_KEY: &str = "komrade-dev could not make the key of the tokens";

/// The seeded sessions, each live, next to a tmux session that I would have started by hand. Three are free, and two
/// are in a workspace, so they have an address. Opening one is written to the log, and none is started, renamed or
/// ended. Each has a token, as a real one does.
pub struct DevSessions {
    token_key: Option<TokenKey>,
    seeded: Vec<Session>,
    by_hand: Terminal,
}

impl DevSessions {
    /// The tokens are signed with `token_key`, and there are none without it.
    pub fn seeded(token_key: Option<TokenKey>) -> Self {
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
            seed_in("widgets/main", "b7c8d9e0", "main"),
            seed_in("widgets/auth", "c3d4e5f6", "feat/auth"),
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
        Self {
            token_key,
            seeded,
            by_hand,
        }
    }

    fn find(&self, id: &SessionId) -> Option<&Session> {
        self.seeded.iter().find(|session| session.id == *id)
    }

    fn holds(&self, id: &SessionId) -> bool {
        self.find(id).is_some()
    }

    fn in_workspace(&self, address: &WorkspaceAddress) -> impl Iterator<Item = &Session> {
        self.seeded.iter().filter(move |session| {
            matches!(&session.place, Place::Workspace { workspace } if workspace == address)
        })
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
        role: komrade_sessions_api::SessionRole::Other,
    }
}

/// The session `claude` of a seeded workspace.
fn seed_in(workspace: &str, id: &str, branch: &str) -> Session {
    let place = Place::Workspace {
        workspace: workspace.parse().expect("an address"),
    };
    Session {
        place,
        name: "claude".to_owned(),
        terminal: format!("{workspace}/claude"),
        directory: format!("{ROOT}/{workspace}").into(),
        ..seed(id, branch, "", "2026-06-26T10:00:00Z")
    }
}

/// The address of `session`, when it is in a workspace.
fn address_of(session: &Session) -> Option<SessionAddress> {
    let Place::Workspace { workspace } = &session.place else {
        return None;
    };
    Some(SessionAddress {
        session: session.name.parse().ok()?,
        workspace: workspace.clone(),
    })
}

impl SessionsContext for DevSessions {
    type Attached = DevTerminal;

    /// No agent runs in a session that is made up.
    async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
        Ok(None)
    }

    async fn take_token(&self, id: SessionId) -> Result<SessionToken, TakeSessionTokenError> {
        let not_given = |reason: String| TakeSessionTokenError::NotGiven { reason };
        let session = self
            .find(&id)
            .ok_or(TakeSessionTokenError::UnknownSession)?;
        let key = self.token_key.as_ref();
        let key = key.ok_or_else(|| not_given(NO_KEY.to_owned()))?;
        Ok(SessionToken {
            token: Token::new(key.token_of(&id)).map_err(|error| not_given(error.to_string()))?,
            address: address_of(session),
        })
    }

    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        let key = self.token_key.as_ref().ok_or_else(|| NotProven::NotKnown {
            reason: NO_KEY.to_owned(),
        })?;
        let session = key.session_of(token.reveal()).and_then(|id| self.find(&id));
        let record = session.map(|session| {
            komrade_session::Session::builder()
                .id(session.id.clone())
                .path(&session.directory)
                .branch(session.branch.clone().unwrap_or_default())
                .created_at(session.started_at)
                .build()
        });
        let id = proven_by(key, token.reveal(), record.as_ref()).map_err(|refused| {
            NotProven::DoesNotHold {
                reason: refused.to_string(),
            }
        })?;
        Ok(Actor::Session {
            id,
            address: session.and_then(address_of),
        })
    }

    async fn list(&self) -> Result<SessionsSeen, ListSessionsError> {
        Ok(SessionsSeen {
            sessions: self.seeded.clone(),
            terminals: TerminalsSeen::Listed(vec![self.by_hand.clone()]),
        })
    }

    async fn addresses(&self) -> Result<SessionAddresses, ListSessionsError> {
        let of = self.seeded.iter().map(|it| (it.id.clone(), address_of(it)));
        Ok(SessionAddresses {
            of: of.collect(),
            not_read: BTreeSet::new(),
            mains: BTreeMap::new(),
        })
    }

    async fn start(&self, _: AskedBy, _: StartSession) -> Result<Session, StartSessionError> {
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

    async fn set_main(&self, id: SessionId) -> Result<Session, SetMainSessionError> {
        if self.holds(&id) {
            Err(SetMainSessionError::NotSaved {
                reason: RUNS_NOTHING.to_owned(),
            })
        } else {
            Err(SetMainSessionError::UnknownSession)
        }
    }

    async fn end(&self, _: AskedBy, end: EndSession) -> Result<Session, EndSessionError> {
        if self.holds(&end.id) {
            Err(EndSessionError::NotEnded {
                reason: RUNS_NOTHING.to_owned(),
            })
        } else {
            Err(EndSessionError::UnknownSession)
        }
    }

    /// Every seeded session is live, so none is pruned.
    async fn prune(&self, _: AskedBy, _: Vec<SessionId>) -> Result<Pruned, PruneSessionsError> {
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

    /// An agent is the only program that is made up.
    async fn what_runs(&self, id: SessionId) -> Result<Running, WhatRunsError> {
        let session = self.find(&id).ok_or(WhatRunsError::UnknownSession)?;
        Ok(match session.agent {
            Some(_) => Running::AProgram,
            None => Running::Nothing,
        })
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
        let session = self.find(&id).ok_or(AttachError::UnknownSubject)?;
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

    /// No agent was ever in a seeded session, so none works.
    async fn sessions_of(
        &self,
        workspace: &WorkspaceAddress,
        _: BTreeMap<PathBuf, Place>,
    ) -> Result<Vec<SessionOfWorkspace>, ListSessionsError> {
        let of_it = self
            .in_workspace(workspace)
            .map(|session| SessionOfWorkspace {
                id: session.id.clone(),
                terminal: session.terminal.clone(),
                agent: AgentIs::NotWorking,
            });
        Ok(of_it.collect())
    }

    async fn end_all_of(
        &self,
        _: AskedBy,
        workspace: WorkspaceAddress,
        _: BTreeMap<PathBuf, Place>,
        _: Vec<PathBuf>,
        _: WhileWorking,
        _: Option<Caller>,
    ) -> Result<(), EndAllError> {
        if self.in_workspace(&workspace).next().is_some() {
            return Err(EndAllError::NothingEnded {
                reason: RUNS_NOTHING.to_owned(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: TokenKey = TokenKey::from_bytes([7; TokenKey::LENGTH]);

    #[tokio::test]
    async fn a_seeded_session_proves_itself_with_its_token_and_has_its_address() {
        let sessions = DevSessions::seeded(Some(KEY));

        for (id, address) in [
            ("b7c8d9e0", Some("claude@widgets/main")),
            ("a1b2c3d4", None),
        ] {
            let taken = sessions.take_token(id.into()).await.unwrap();
            let Ok(Actor::Session {
                id: of,
                address: its,
            }) = sessions.prove(taken.token).await
            else {
                panic!("the token of `{id}` proves no session")
            };
            assert_eq!(of, id.into());
            assert_eq!(its, taken.address);
            assert_eq!(its.map(|it| it.to_string()).as_deref(), address);
        }
    }

    #[tokio::test]
    async fn a_workspace_has_its_seeded_session_in_which_no_agent_works() {
        let sessions = DevSessions::seeded(None);
        let there = async |workspace: &str| {
            let workspace = workspace.parse().unwrap();
            sessions.sessions_of(&workspace, BTreeMap::new()).await
        };

        let seeded = SessionOfWorkspace {
            id: "b7c8d9e0".into(),
            terminal: "widgets/main/claude".to_owned(),
            agent: AgentIs::NotWorking,
        };
        assert_eq!(there("widgets/main").await, Ok(vec![seeded]));
        assert_eq!(there("widgets/none").await, Ok(vec![]));
    }

    #[tokio::test]
    async fn a_token_of_no_seeded_session_and_one_that_is_changed_prove_nothing() {
        let sessions = DevSessions::seeded(Some(KEY));

        for token in [KEY.token_of(&"ffffffff".into()), "b7c8d9e0.77".to_owned()] {
            let refused = sessions.prove(Token::new(token).unwrap()).await;
            assert!(refused.is_err(), "{refused:?}");
        }
    }
}
