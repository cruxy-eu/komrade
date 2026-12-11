//! The contracts of the sessions in memory: for tests, and for `komrade-dev`.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard};

use komrade_kernel::SessionId;

use crate::contracts::{
    AnnounceError, EndTerminalError, ListTerminalsError, SendClientsError, SessionStore,
    SessionStoreError, Show, ShowTerminalError, StartTerminal, StartTerminalError, Terminals,
};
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
    live: BTreeSet<TerminalName>,
    calls: Vec<TerminalCall>,
}

impl MemoryTerminals {
    pub fn new() -> Self {
        Self::default()
    }

    /// Terminals of which `names` are alive from the start.
    pub fn with_live<N: Into<TerminalName>>(names: impl IntoIterator<Item = N>) -> Self {
        Self {
            state: Mutex::new(State {
                live: names.into_iter().map(Into::into).collect(),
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
    async fn live(&self) -> Result<BTreeSet<TerminalName>, ListTerminalsError> {
        Ok(self.state().live.clone())
    }

    async fn start(&self, start: &StartTerminal) -> Result<(), StartTerminalError> {
        let mut state = self.state();
        state.calls.push(TerminalCall::Start(start.clone()));
        if !state.live.insert(start.name.clone()) {
            return Err(StartTerminalError {
                name: start.name.clone(),
                reason: "a terminal of that name is alive".to_owned(),
            });
        }
        Ok(())
    }

    async fn show(&self, name: &TerminalName, how: Show) -> Result<(), ShowTerminalError> {
        let mut state = self.state();
        state.calls.push(TerminalCall::Show(name.clone(), how));
        if !state.live.contains(name) {
            return Err(ShowTerminalError {
                name: name.clone(),
                reason: "no terminal has that name".to_owned(),
            });
        }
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
        if !state.live.remove(name) {
            return Err(EndTerminalError {
                name: name.clone(),
                reason: "no terminal has that name".to_owned(),
            });
        }
        Ok(())
    }
}
