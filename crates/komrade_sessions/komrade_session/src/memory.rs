//! The contracts of the sessions in memory: for tests, and for `komrade-dev`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use komrade_kernel::SessionId;

use crate::contracts::{
    AnnounceError, EndTerminalError, ListTerminalsError, LiveTerminal, ReadTerminalError,
    RenameTerminalError, SendClientsError, SessionStore, SessionStoreError, Show,
    ShowTerminalError, StartTerminal, StartTerminalError, Terminals,
};
use crate::place::Place;
use crate::session::Session;
use crate::terminal::TerminalName;

/// A [`SessionStore`] that keeps its records in memory, for as long as it lives.
#[derive(Debug, Default)]
pub struct MemorySessionStore {
    sessions: Mutex<Vec<Session>>,
}

impl MemorySessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that keeps `sessions` from the start.
    pub fn with(sessions: impl IntoIterator<Item = Session>) -> Self {
        Self {
            sessions: Mutex::new(sessions.into_iter().collect()),
        }
    }

    fn sessions(&self) -> MutexGuard<'_, Vec<Session>> {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl SessionStore for MemorySessionStore {
    async fn load(&self) -> Result<Vec<Session>, SessionStoreError> {
        let mut sessions = self.sessions().clone();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.created_at));
        Ok(sessions)
    }

    async fn save(&self, session: &Session) -> Result<(), SessionStoreError> {
        let mut sessions = self.sessions();
        sessions.retain(|kept| kept.id != session.id);
        sessions.push(session.clone());
        Ok(())
    }

    async fn save_place(&self, id: &SessionId, place: &Place) -> Result<(), SessionStoreError> {
        let mut sessions = self.sessions();
        if let Some(kept) = sessions.iter_mut().find(|kept| &kept.id == id) {
            kept.place = place.clone();
        }
        Ok(())
    }

    async fn remove(&self, id: &SessionId) -> Result<(), SessionStoreError> {
        self.sessions().retain(|kept| &kept.id != id);
        Ok(())
    }
}

/// What [`MemoryTerminals`] was asked, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalCall {
    Start(StartTerminal),
    Show(TerminalName, Show),
    Rename {
        from: TerminalName,
        to: TerminalName,
    },
    SendClients {
        from: TerminalName,
        to: TerminalName,
    },
    Announce(TerminalName, Vec<String>),
    End(TerminalName),
}

/// [`Terminals`] in memory: a terminal is alive from when it is started until it is ended,
/// and every call is written down.
#[derive(Debug, Default)]
pub struct MemoryTerminals {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    live: BTreeMap<TerminalName, LiveTerminal>,
    calls: Vec<TerminalCall>,
}

impl MemoryTerminals {
    pub fn new() -> Self {
        Self::default()
    }

    /// Terminals that are alive from the start, each by its name and the directory it was started for.
    pub fn with_live<N: Into<TerminalName>, D: Into<PathBuf>>(
        live: impl IntoIterator<Item = (N, D)>,
    ) -> Self {
        Self {
            state: Mutex::new(State {
                live: live
                    .into_iter()
                    .map(|(name, directory)| (name.into(), LiveTerminal::started_in(directory)))
                    .collect(),
                calls: Vec::new(),
            }),
        }
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<TerminalCall> {
        self.state().calls.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Terminals for MemoryTerminals {
    async fn live(&self) -> Result<BTreeMap<TerminalName, LiveTerminal>, ListTerminalsError> {
        Ok(self.state().live.clone())
    }

    /// Nothing runs in a terminal in memory, so its screen is empty.
    async fn read(&self, name: &TerminalName) -> Result<String, ReadTerminalError> {
        if self.state().live.contains_key(name) {
            Ok(String::new())
        } else {
            Err(ReadTerminalError::NotThere { name: name.clone() })
        }
    }

    async fn start(&self, start: &StartTerminal) -> Result<(), StartTerminalError> {
        let mut state = self.state();
        state.calls.push(TerminalCall::Start(start.clone()));
        if state.live.contains_key(&start.name) {
            return Err(StartTerminalError {
                name: start.name.clone(),
                reason: "a terminal of that name is alive".to_owned(),
            });
        }
        state.live.insert(
            start.name.clone(),
            LiveTerminal::started_in(&start.directory),
        );
        Ok(())
    }

    async fn show(&self, name: &TerminalName, how: Show) -> Result<(), ShowTerminalError> {
        let mut state = self.state();
        state.calls.push(TerminalCall::Show(name.clone(), how));
        if !state.live.contains_key(name) {
            return Err(ShowTerminalError {
                name: name.clone(),
                reason: "no terminal has that name".to_owned(),
            });
        }
        Ok(())
    }

    async fn rename(
        &self,
        from: &TerminalName,
        to: &TerminalName,
    ) -> Result<(), RenameTerminalError> {
        let mut state = self.state();
        state.calls.push(TerminalCall::Rename {
            from: from.clone(),
            to: to.clone(),
        });
        let failed = |reason: &str| RenameTerminalError {
            from: from.clone(),
            to: to.clone(),
            reason: reason.to_owned(),
        };
        if state.live.contains_key(to) {
            return Err(failed("a terminal of that name is alive"));
        }
        let terminal = state
            .live
            .remove(from)
            .ok_or_else(|| failed("no terminal has that name"))?;
        state.live.insert(to.clone(), terminal);
        Ok(())
    }

    async fn send_clients(
        &self,
        from: &TerminalName,
        to: &TerminalName,
    ) -> Result<(), SendClientsError> {
        self.state().calls.push(TerminalCall::SendClients {
            from: from.clone(),
            to: to.clone(),
        });
        Ok(())
    }

    async fn announce(&self, name: &TerminalName, lines: &[String]) -> Result<(), AnnounceError> {
        self.state()
            .calls
            .push(TerminalCall::Announce(name.clone(), lines.to_vec()));
        Ok(())
    }

    async fn end(&self, name: &TerminalName) -> Result<(), EndTerminalError> {
        let mut state = self.state();
        state.calls.push(TerminalCall::End(name.clone()));
        state.live.remove(name);
        Ok(())
    }
}
