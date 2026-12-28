//! The contracts of the sessions in memory: for tests, and for `komrade-dev`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::poll_fn;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};

use komrade_kernel::{SessionId, SessionName};

use crate::contracts::{
    AnnounceError, AttachEnd, AttachTerminalError, AttachedTerminal, EndTerminalError,
    FromTerminal, ListTerminalsError, LiveTerminal, ReadTerminalError, RenameTerminalError,
    ResizeTerminalError, SendClientsError, SessionStore, SessionStoreError, SetSizingError, Show,
    ShowTerminalError, Sizing, StartTerminal, StartTerminalError, TerminalSize, Terminals,
    TokenKeyStore, TokenKeyStoreError, TypeBytesError,
};
use crate::place::Place;
use crate::session::Session;
use crate::terminal::TerminalName;
use crate::token::TokenKey;

/// A [`SessionStore`] that keeps its records in memory, for as long as it lives.
#[derive(Debug, Default)]
pub struct MemorySessionStore {
    sessions: Mutex<Vec<Session>>,
    unreadable: Mutex<BTreeSet<SessionId>>,
}

impl MemorySessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// A store that keeps `sessions` from the start.
    pub fn with(sessions: impl IntoIterator<Item = Session>) -> Self {
        Self {
            sessions: Mutex::new(sessions.into_iter().collect()),
            ..Self::default()
        }
    }

    /// Has the record of `id` be nothing that this build reads from now on.
    pub fn make_unreadable(&self, id: SessionId) {
        self.unreadable().insert(id);
    }

    fn unreadable(&self) -> MutexGuard<'_, BTreeSet<SessionId>> {
        self.unreadable
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn sessions(&self) -> MutexGuard<'_, Vec<Session>> {
        self.sessions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// A [`TokenKeyStore`] that keeps its key in memory, for as long as it lives.
#[derive(Debug, Default)]
pub struct MemoryTokenKeyStore {
    key: Mutex<Option<TokenKey>>,
}

impl MemoryTokenKeyStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(&self) -> MutexGuard<'_, Option<TokenKey>> {
        self.key
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl TokenKeyStore for MemoryTokenKeyStore {
    async fn load(&self) -> Result<Option<TokenKey>, TokenKeyStoreError> {
        Ok(self.key().clone())
    }

    async fn save(&self, key: &TokenKey) -> Result<(), TokenKeyStoreError> {
        let mut kept = self.key();
        if kept.is_some() {
            return Err(TokenKeyStoreError {
                reason: "a key is kept already".to_owned(),
            });
        }
        *kept = Some(key.clone());
        Ok(())
    }
}

impl SessionStore for MemorySessionStore {
    async fn load(&self) -> Result<Vec<Session>, SessionStoreError> {
        let mut sessions = self.sessions().clone();
        let unreadable = self.unreadable();
        sessions.retain(|session| !unreadable.contains(&session.id));
        sessions.sort_by_key(|session| std::cmp::Reverse(session.created_at));
        Ok(sessions)
    }

    async fn ids(&self) -> Result<BTreeSet<SessionId>, SessionStoreError> {
        Ok(self.sessions().iter().map(|it| it.id.clone()).collect())
    }

    async fn save(&self, session: &Session) -> Result<(), SessionStoreError> {
        let mut sessions = self.sessions();
        sessions.retain(|kept| kept.id != session.id);
        sessions.push(session.clone());
        Ok(())
    }

    async fn save_place(
        &self,
        id: &SessionId,
        place: &Place,
        renamed: Option<&SessionName>,
    ) -> Result<(), SessionStoreError> {
        let mut sessions = self.sessions();
        if let Some(kept) = sessions.iter_mut().find(|kept| &kept.id == id) {
            kept.place = place.clone();
            if let Some(name) = renamed {
                kept.name = Some(name.clone());
            }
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
    Attach {
        name: TerminalName,
        size: TerminalSize,
        sizing: Sizing,
    },
    /// Something was typed in one that is attached to.
    Type {
        name: TerminalName,
        bytes: Vec<u8>,
    },
    Resize {
        name: TerminalName,
        size: TerminalSize,
    },
    SetSizing {
        name: TerminalName,
        sizing: Sizing,
    },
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
///
/// Nothing runs in one. Whoever is attached to it sees what is typed, as a terminal shows it while nothing reads it, and
/// what [`print`](Self::print) is told.
#[derive(Debug, Default)]
pub struct MemoryTerminals {
    state: Arc<Mutex<State>>,
}

#[derive(Debug, Default)]
struct State {
    live: BTreeMap<TerminalName, LiveTerminal>,
    calls: Vec<TerminalCall>,
    /// Those that are attached, each by its number.
    attached: BTreeMap<u64, Attached>,
    /// How many were attached so far.
    numbers: u64,
}

/// What an attached terminal has to hand out.
#[derive(Debug)]
struct Attached {
    to: TerminalName,
    drawn: VecDeque<Vec<u8>>,
    ended: Option<AttachEnd>,
    waits: Option<Waker>,
}

impl State {
    fn attached_to(&mut self, name: &TerminalName) -> impl Iterator<Item = &mut Attached> {
        self.attached.values_mut().filter(move |a| &a.to == name)
    }

    fn print(&mut self, name: &TerminalName, bytes: &[u8]) {
        for attached in self.attached_to(name) {
            attached.drawn.push_back(bytes.to_vec());
            attached.wake();
        }
    }

    fn end(&mut self, name: &TerminalName, end: &AttachEnd) {
        for attached in self.attached_to(name) {
            attached.ended.get_or_insert_with(|| end.clone());
            attached.wake();
        }
    }
}

impl Attached {
    fn wake(&mut self) {
        if let Some(waits) = self.waits.take() {
            waits.wake();
        }
    }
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
            state: Arc::new(Mutex::new(State {
                live: live
                    .into_iter()
                    .map(|(name, directory)| (name.into(), LiveTerminal::started_in(directory)))
                    .collect(),
                ..State::default()
            })),
        }
    }

    /// Every call so far, in order.
    pub fn calls(&self) -> Vec<TerminalCall> {
        self.state().calls.clone()
    }

    /// Has the terminal `name` draw `bytes`, for everyone who is attached to it.
    pub fn print(&self, name: &TerminalName, bytes: &[u8]) {
        self.state().print(name, bytes);
    }

    /// Ends what is attached to the terminal `name`, which goes on.
    pub fn detach_all(&self, name: &TerminalName) {
        self.state().end(name, &AttachEnd::Detached);
    }

    /// How many are attached to the terminal `name`.
    pub fn attached_to(&self, name: &TerminalName) -> usize {
        let mut state = self.state();
        let open = state.attached_to(name).filter(|a| a.ended.is_none());
        open.count()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.state)
    }
}

fn locked(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A terminal in memory that is attached to.
#[derive(Debug)]
pub struct MemoryAttached {
    number: u64,
    state: Arc<Mutex<State>>,
}

impl MemoryAttached {
    /// The name of its terminal, which may be another one by now, unless it ended.
    fn open(&self, state: &State) -> Option<TerminalName> {
        let attached = state.attached.get(&self.number)?;
        attached.ended.is_none().then(|| attached.to.clone())
    }
}

impl AttachedTerminal for MemoryAttached {
    async fn next(&self) -> FromTerminal {
        poll_fn(|context| {
            let mut state = locked(&self.state);
            let Some(attached) = state.attached.get_mut(&self.number) else {
                return Poll::Ready(FromTerminal::Ended(AttachEnd::Detached));
            };
            if let Some(bytes) = attached.drawn.pop_front() {
                return Poll::Ready(FromTerminal::Bytes(bytes));
            }
            if let Some(end) = &attached.ended {
                return Poll::Ready(FromTerminal::Ended(end.clone()));
            }
            attached.waits = Some(context.waker().clone());
            Poll::Pending
        })
        .await
    }

    async fn type_bytes(&self, bytes: Vec<u8>) -> Result<(), TypeBytesError> {
        let mut state = locked(&self.state);
        let name = self.open(&state).ok_or(TypeBytesError)?;
        state.print(&name, &bytes);
        state.calls.push(TerminalCall::Type { name, bytes });
        Ok(())
    }

    async fn resize(&self, size: TerminalSize) -> Result<(), ResizeTerminalError> {
        let mut state = locked(&self.state);
        if let Some(name) = self.open(&state) {
            state.calls.push(TerminalCall::Resize { name, size });
        }
        Ok(())
    }

    async fn set_sizing(&self, sizing: Sizing) -> Result<(), SetSizingError> {
        let mut state = locked(&self.state);
        if let Some(name) = self.open(&state) {
            state.calls.push(TerminalCall::SetSizing { name, sizing });
        }
        Ok(())
    }
}

impl Drop for MemoryAttached {
    fn drop(&mut self) {
        locked(&self.state).attached.remove(&self.number);
    }
}

impl Terminals for MemoryTerminals {
    type Attached = MemoryAttached;

    async fn live(&self) -> Result<BTreeMap<TerminalName, LiveTerminal>, ListTerminalsError> {
        let mut state = self.state();
        let mut live = state.live.clone();
        for (name, terminal) in &mut live {
            terminal.attached |= state.attached_to(name).any(|a| a.ended.is_none());
        }
        Ok(live)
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

    async fn attach(
        &self,
        name: &TerminalName,
        size: TerminalSize,
        sizing: Sizing,
    ) -> Result<MemoryAttached, AttachTerminalError> {
        let mut state = self.state();
        state.calls.push(TerminalCall::Attach {
            name: name.clone(),
            size,
            sizing,
        });
        if !state.live.contains_key(name) {
            return Err(AttachTerminalError::NotThere { name: name.clone() });
        }
        state.numbers += 1;
        let number = state.numbers;
        let attached = Attached {
            to: name.clone(),
            drawn: VecDeque::new(),
            ended: None,
            waits: None,
        };
        state.attached.insert(number, attached);
        Ok(MemoryAttached {
            number,
            state: Arc::clone(&self.state),
        })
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
        for attached in state.attached_to(from) {
            attached.to = to.clone();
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
        state.live.remove(name);
        state.end(name, &AttachEnd::TerminalEnded);
        Ok(())
    }
}
