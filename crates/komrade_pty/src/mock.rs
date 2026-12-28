use crate::{
    AliveError, AlivePty, AliveWindow, AnnounceError, AttachError, ConnectError, KillError, Pty,
    PtyBackend, PtyName, PtySize, PtyStream, PtyWindow, RenameError, ResizeStreamError,
    ScreenError, SetSizingError, Sizing, SpawnError, StartedBy, StreamEnd, StreamError, Streamed,
    TypeError, WindowError, WindowState, WriteStreamError,
};
use exn::{Result, bail};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

/// Recorded call to the mock PTY backend or one of its handles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockPtyCall {
    Spawn {
        cmd: String,
        name: PtyName,
        cwd: PathBuf,
    },
    SpawnShell {
        name: PtyName,
        cwd: PathBuf,
    },
    Connect {
        name: PtyName,
    },
    Attach {
        name: PtyName,
    },
    Stream {
        name: PtyName,
        size: PtySize,
        sizing: Sizing,
    },
    /// Something was typed in a stream of the session.
    WriteStream {
        name: PtyName,
        bytes: Vec<u8>,
    },
    ResizeStream {
        name: PtyName,
        size: PtySize,
    },
    SetSizing {
        name: PtyName,
        sizing: Sizing,
    },
    SwitchTo {
        name: PtyName,
    },
    SwitchClient {
        name: PtyName,
        client: String,
    },
    TypeLine {
        name: PtyName,
        line: String,
    },
    SendClientsTo {
        name: PtyName,
        to: PtyName,
    },
    KeepKeysOut {
        name: PtyName,
        why: String,
    },
    LetKeysIn {
        name: PtyName,
    },
    Announce {
        name: PtyName,
        lines: Vec<String>,
    },
    Rename {
        name: PtyName,
        to: PtyName,
    },
    IsAlive {
        name: PtyName,
    },
    Kill {
        name: PtyName,
    },
    RunWindow {
        name: PtyName,
        window: String,
        cmd: String,
    },
    KillWindow {
        name: PtyName,
        window: String,
    },
    RenameWindow {
        name: PtyName,
        window: String,
        to: String,
    },
}

#[derive(Debug, Default)]
struct Inner {
    calls: Vec<MockPtyCall>,
    alive: HashSet<PtyName>,
    /// The session of each directory one was started in.
    dirs: HashMap<PathBuf, PtyName>,
    /// Those that were started through this backend.
    started: HashSet<PtyName>,
    spawn_errors: HashSet<PtyName>,
    kill_errors: HashSet<PtyName>,
    /// Why the sessions cannot be listed, when they cannot.
    not_listed: Option<String>,
    windows: HashMap<PtyName, Vec<PtyWindow>>,
    screens: HashMap<PtyName, String>,
    /// Why nothing can be typed in a session, when nothing can.
    not_typed: Option<String>,
    /// How often a shell is still starting when something is to be typed in it.
    not_ready: usize,
    /// The terminal clients that a session can be shown in by name.
    clients: HashSet<String>,
    /// The streams that were opened, by the number of each.
    streams: Vec<StreamState>,
}

/// One stream of a session: what it did not hand out yet, and why it ended.
#[derive(Debug)]
struct StreamState {
    of: PtyName,
    waiting: VecDeque<Vec<u8>>,
    ended: Option<StreamEnd>,
}

impl Inner {
    fn is_listed(&self) -> Result<(), ConnectError> {
        if let Some(reason) = self.not_listed.clone() {
            bail!(ConnectError::NotListed { reason });
        }
        Ok(())
    }

    fn end_streams(&mut self, of: &PtyName, end: &StreamEnd) {
        for stream in self.streams.iter_mut().filter(|stream| &stream.of == of) {
            stream.ended.get_or_insert_with(|| end.clone());
        }
    }
}

/// Mock PTY backend for testing.
///
/// Handles share the backend's call log and liveness, so calls made through a
/// handle (attach, switch, kill) are visible on the backend.
#[derive(Debug, Default)]
pub struct MockPtyBackend {
    inner: Arc<Mutex<Inner>>,
    /// Told each time something changes for a stream.
    streamed: Arc<Condvar>,
}

impl MockPtyBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mark a session as alive (connect will succeed).
    pub fn with_alive(self, name: impl Into<PtyName>) -> Self {
        self.inner.lock().unwrap().alive.insert(name.into());
        self
    }

    /// Mark the session called `name` as alive and as the one that belongs
    /// to the directory `dir`.
    pub fn with_alive_at(self, dir: impl Into<PathBuf>, name: impl Into<PtyName>) -> Self {
        let name = name.into();
        let mut inner = self.inner.lock().unwrap();
        inner.alive.insert(name.clone());
        inner.dirs.insert(dir.into(), name);
        drop(inner);
        self
    }

    /// Have the session called `name` show `screen`. Any other shows nothing.
    pub fn with_screen(self, name: impl Into<PtyName>, screen: &str) -> Self {
        let mut inner = self.inner.lock().unwrap();
        inner.screens.insert(name.into(), screen.to_string());
        drop(inner);
        self
    }

    /// Have a terminal client called `client`, which a session can be shown in.
    pub fn with_client(self, client: &str) -> Self {
        self.inner
            .lock()
            .unwrap()
            .clients
            .insert(client.to_string());
        self
    }

    /// Configure spawn to fail for a given session name.
    pub fn with_spawn_error(self, name: impl Into<PtyName>) -> Self {
        self.inner.lock().unwrap().spawn_errors.insert(name.into());
        self
    }

    /// Have the session called `name` live on when it is killed.
    pub fn fail_to_kill(&self, name: &PtyName) {
        self.inner.lock().unwrap().kill_errors.insert(name.clone());
    }

    /// Have typing in any session fail with `reason`.
    pub fn fail_to_type(&self, reason: &str) {
        self.inner.lock().unwrap().not_typed = Some(reason.to_owned());
    }

    /// Have the shell of a session not read yet, the next `times` that something is to be typed in it.
    pub fn is_not_ready(&self, times: usize) {
        self.inner.lock().unwrap().not_ready = times;
    }

    /// Have no session listed or found by its name from now on, because of `reason`.
    pub fn fail_to_list(&self, reason: &str) {
        self.inner.lock().unwrap().not_listed = Some(reason.to_string());
    }

    /// Get all recorded calls.
    pub fn calls(&self) -> Vec<MockPtyCall> {
        self.inner.lock().unwrap().calls.clone()
    }

    /// Get names from all `Spawn` and `SpawnShell` calls.
    pub fn spawns(&self) -> Vec<PtyName> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                MockPtyCall::Spawn { name, .. } | MockPtyCall::SpawnShell { name, .. } => {
                    Some(name)
                }
                _ => None,
            })
            .collect()
    }

    /// Get names from all `Connect` calls.
    pub fn connects(&self) -> Vec<PtyName> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                MockPtyCall::Connect { name } => Some(name),
                _ => None,
            })
            .collect()
    }

    /// Get names from all `SwitchTo` calls.
    pub fn switches(&self) -> Vec<PtyName> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                MockPtyCall::SwitchTo { name } => Some(name),
                _ => None,
            })
            .collect()
    }

    /// The sessions that a client was switched to by name, each with that client.
    pub fn switched_clients(&self) -> Vec<(PtyName, String)> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                MockPtyCall::SwitchClient { name, client } => Some((name, client)),
                _ => None,
            })
            .collect()
    }

    /// The sessions whose clients were sent elsewhere, each with where to.
    pub fn sent_clients(&self) -> Vec<(PtyName, PtyName)> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                MockPtyCall::SendClientsTo { name, to } => Some((name, to)),
                _ => None,
            })
            .collect()
    }

    /// Get names from all `Attach` calls.
    pub fn attaches(&self) -> Vec<PtyName> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                MockPtyCall::Attach { name } => Some(name),
                _ => None,
            })
            .collect()
    }

    /// Have the session called `name` print `bytes`: every stream of it hands them out as one chunk.
    pub fn print(&self, name: &PtyName, bytes: &[u8]) {
        let mut inner = self.inner.lock().unwrap();
        for stream in inner.streams.iter_mut() {
            if &stream.of == name && stream.ended.is_none() {
                stream.waiting.push_back(bytes.to_vec());
            }
        }
        drop(inner);
        self.streamed.notify_all();
    }

    /// End the streams of the session called `name` and nothing else, as detaching them from inside the session does.
    pub fn end_streams(&self, name: &PtyName, end: StreamEnd) {
        self.inner.lock().unwrap().end_streams(name, &end);
        self.streamed.notify_all();
    }

    /// How many streams of the session called `name` are open.
    pub fn open_streams(&self, name: &PtyName) -> usize {
        let inner = self.inner.lock().unwrap();
        let is_open = |stream: &&StreamState| &stream.of == name && stream.ended.is_none();
        inner.streams.iter().filter(is_open).count()
    }

    /// How many chunks the streams of the session called `name` did not hand out yet.
    pub fn waiting_in_streams(&self, name: &PtyName) -> usize {
        let inner = self.inner.lock().unwrap();
        let of_it = inner.streams.iter().filter(|stream| &stream.of == name);
        of_it.map(|stream| stream.waiting.len()).sum()
    }

    /// Assert that a `Spawn` call was recorded for the given name.
    #[track_caller]
    pub fn assert_spawned(&self, name: &PtyName) {
        assert!(
            self.spawns().contains(name),
            "expected Spawn for {name}, got: {:?}",
            self.calls()
        );
    }

    /// Remove a session from alive tracking (simulates it having been killed).
    pub fn mark_dead(&self, name: &PtyName) {
        let mut inner = self.inner.lock().unwrap();
        inner.alive.remove(name);
        inner.end_streams(name, &StreamEnd::SessionEnded);
        drop(inner);
        self.streamed.notify_all();
    }

    /// Assert that a `Connect` call was recorded for the given name.
    #[track_caller]
    pub fn assert_connected(&self, name: &PtyName) {
        assert!(
            self.connects().contains(name),
            "expected Connect for {name}, got: {:?}",
            self.calls()
        );
    }

    /// The windows of session `name`.
    pub fn windows_of(&self, name: &PtyName) -> Vec<PtyWindow> {
        self.inner
            .lock()
            .unwrap()
            .windows
            .get(name)
            .cloned()
            .unwrap_or_default()
    }

    /// Set the state of window `window` in session `name` (e.g. simulate the
    /// command exiting).
    pub fn set_window_state(&self, name: &PtyName, window: &str, state: WindowState) {
        let mut inner = self.inner.lock().unwrap();
        if let Some(w) = inner
            .windows
            .get_mut(name)
            .and_then(|ws| ws.iter_mut().find(|w| w.name == window))
        {
            w.state = state;
        }
    }

    fn handle(&self, name: &PtyName) -> MockPty {
        MockPty {
            name: name.clone(),
            inner: Arc::clone(&self.inner),
            streamed: Arc::clone(&self.streamed),
        }
    }
}

impl PtyBackend for MockPtyBackend {
    type Pty = MockPty;

    fn spawn(&self, cmd: &str, name: &PtyName, cwd: &Path) -> Result<MockPty, SpawnError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::Spawn {
            cmd: cmd.to_string(),
            name: name.clone(),
            cwd: cwd.to_path_buf(),
        });
        if inner.spawn_errors.contains(name) {
            bail!(SpawnError::Failed(cmd.to_string()));
        }
        inner.alive.insert(name.clone());
        inner.dirs.insert(cwd.to_path_buf(), name.clone());
        inner.started.insert(name.clone());
        drop(inner);
        Ok(self.handle(name))
    }

    fn spawn_shell(&self, name: &PtyName, cwd: &Path) -> Result<MockPty, SpawnError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::SpawnShell {
            name: name.clone(),
            cwd: cwd.to_path_buf(),
        });
        if inner.spawn_errors.contains(name) {
            bail!(SpawnError::ShellFailed(name.clone()));
        }
        inner.alive.insert(name.clone());
        inner.dirs.insert(cwd.to_path_buf(), name.clone());
        inner.started.insert(name.clone());
        drop(inner);
        Ok(self.handle(name))
    }

    fn connect(&self, name: &PtyName) -> Result<MockPty, ConnectError> {
        let mut inner = self.inner.lock().unwrap();
        inner
            .calls
            .push(MockPtyCall::Connect { name: name.clone() });
        inner.is_listed()?;
        if !inner.alive.contains(name) {
            bail!(ConnectError::NotFound);
        }
        drop(inner);
        Ok(self.handle(name))
    }

    /// A session that was only marked alive belongs to no directory: its path is empty.
    /// No client shows any, and the windows are those that were run in it.
    fn alive(&self) -> Result<Vec<AlivePty>, ConnectError> {
        let inner = self.inner.lock().unwrap();
        inner.is_listed()?;
        Ok(inner
            .alive
            .iter()
            .map(|name| AlivePty {
                name: name.clone(),
                directory: inner
                    .dirs
                    .iter()
                    .find(|(_, of)| *of == name)
                    .map(|(directory, _)| directory.clone())
                    .unwrap_or_default(),
                is_marked: inner.dirs.values().any(|of| of == name),
                started_by: if inner.started.contains(name) {
                    StartedBy::Komrade
                } else {
                    StartedBy::NotKnown
                },
                attached: false,
                last_active: 0,
                windows: (0..)
                    .zip(inner.windows.get(name).into_iter().flatten())
                    .map(|(index, window)| AliveWindow {
                        index,
                        name: window.name.clone(),
                        active: index == 0,
                    })
                    .collect(),
            })
            .collect())
    }
}

/// Mock PTY session handle.
#[derive(Debug)]
pub struct MockPty {
    name: PtyName,
    inner: Arc<Mutex<Inner>>,
    streamed: Arc<Condvar>,
}

impl MockPty {
    fn record(&self, call: MockPtyCall) {
        self.inner.lock().unwrap().calls.push(call);
    }
}

/// A stream of a mock session: it hands out what the backend is told to [`print`](MockPtyBackend::print).
#[derive(Debug)]
pub struct MockPtyStream {
    number: usize,
    inner: Arc<Mutex<Inner>>,
    streamed: Arc<Condvar>,
}

impl PtyStream for MockPtyStream {
    fn next(&self) -> Streamed {
        let mut inner = self.inner.lock().unwrap();
        loop {
            let stream = &mut inner.streams[self.number];
            if let Some(bytes) = stream.waiting.pop_front() {
                return Streamed::Bytes(bytes);
            }
            if let Some(end) = &stream.ended {
                return Streamed::Ended(end.clone());
            }
            inner = self.streamed.wait(inner).unwrap();
        }
    }

    fn write(&self, bytes: &[u8]) -> std::result::Result<(), WriteStreamError> {
        let mut inner = self.inner.lock().unwrap();
        let stream = &inner.streams[self.number];
        if stream.ended.is_some() {
            return Err(WriteStreamError::Ended);
        }
        let call = MockPtyCall::WriteStream {
            name: stream.of.clone(),
            bytes: bytes.to_vec(),
        };
        inner.calls.push(call);
        Ok(())
    }

    fn resize(&self, size: PtySize) -> std::result::Result<(), ResizeStreamError> {
        let mut inner = self.inner.lock().unwrap();
        let stream = &inner.streams[self.number];
        if stream.ended.is_none() {
            let name = stream.of.clone();
            inner.calls.push(MockPtyCall::ResizeStream { name, size });
        }
        Ok(())
    }

    fn set_sizing(&self, sizing: Sizing) -> std::result::Result<(), SetSizingError> {
        let mut inner = self.inner.lock().unwrap();
        let stream = &inner.streams[self.number];
        if stream.ended.is_none() {
            let name = stream.of.clone();
            inner.calls.push(MockPtyCall::SetSizing { name, sizing });
        }
        Ok(())
    }

    fn detach(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.streams[self.number]
            .ended
            .get_or_insert(StreamEnd::Detached);
        drop(inner);
        self.streamed.notify_all();
    }
}

impl Drop for MockPtyStream {
    fn drop(&mut self) {
        self.detach();
    }
}

impl Pty for MockPty {
    type Stream = MockPtyStream;

    fn attach(&self) -> Result<(), AttachError> {
        self.record(MockPtyCall::Attach {
            name: self.name.clone(),
        });
        Ok(())
    }

    fn stream(&self, size: PtySize, sizing: Sizing) -> Result<MockPtyStream, StreamError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::Stream {
            name: self.name.clone(),
            size,
            sizing,
        });
        if !inner.alive.contains(&self.name) {
            bail!(StreamError::NotOpened {
                reason: "the session is gone".to_owned(),
            });
        }
        inner.streams.push(StreamState {
            of: self.name.clone(),
            waiting: VecDeque::new(),
            ended: None,
        });
        Ok(MockPtyStream {
            number: inner.streams.len() - 1,
            inner: Arc::clone(&self.inner),
            streamed: Arc::clone(&self.streamed),
        })
    }

    fn switch_to(&self) -> Result<(), AttachError> {
        self.record(MockPtyCall::SwitchTo {
            name: self.name.clone(),
        });
        Ok(())
    }

    fn switch_client(&self, client: &str) -> Result<(), AttachError> {
        self.record(MockPtyCall::SwitchClient {
            name: self.name.clone(),
            client: client.to_string(),
        });
        if !self.inner.lock().unwrap().clients.contains(client) {
            bail!(AttachError::Failed);
        }
        Ok(())
    }

    fn screen(&self) -> Result<String, ScreenError> {
        let inner = self.inner.lock().unwrap();
        Ok(inner.screens.get(&self.name).cloned().unwrap_or_default())
    }

    fn type_line(&self, line: &str) -> Result<(), TypeError> {
        {
            let mut inner = self.inner.lock().unwrap();
            if let Some(reason) = inner.not_typed.clone() {
                bail!(TypeError::NotTyped { reason });
            }
            if let Some(left) = inner.not_ready.checked_sub(1) {
                inner.not_ready = left;
                bail!(TypeError::NotReady);
            }
        }
        self.record(MockPtyCall::TypeLine {
            name: self.name.clone(),
            line: line.to_owned(),
        });
        Ok(())
    }

    fn send_clients_to(&self, to: &PtyName) -> Result<(), AttachError> {
        self.record(MockPtyCall::SendClientsTo {
            name: self.name.clone(),
            to: to.clone(),
        });
        Ok(())
    }

    fn keep_keys_out(&self, why: &str) -> Result<(), TypeError> {
        self.record(MockPtyCall::KeepKeysOut {
            name: self.name.clone(),
            why: why.to_owned(),
        });
        Ok(())
    }

    fn let_keys_in(&self) -> Result<(), TypeError> {
        self.record(MockPtyCall::LetKeysIn {
            name: self.name.clone(),
        });
        Ok(())
    }

    fn announce(&self, lines: &[String]) -> Result<(), AnnounceError> {
        self.record(MockPtyCall::Announce {
            name: self.name.clone(),
            lines: lines.to_vec(),
        });
        Ok(())
    }

    fn rename(&self, to: &PtyName) -> Result<(), RenameError> {
        self.record(MockPtyCall::Rename {
            name: self.name.clone(),
            to: to.clone(),
        });
        let mut inner = self.inner.lock().unwrap();
        if inner.alive.contains(to) || !inner.alive.remove(&self.name) {
            bail!(RenameError::Failed(to.clone()));
        }
        inner.alive.insert(to.clone());
        for name in inner.dirs.values_mut() {
            if *name == self.name {
                *name = to.clone();
            }
        }
        if inner.started.remove(&self.name) {
            inner.started.insert(to.clone());
        }
        if let Some(windows) = inner.windows.remove(&self.name) {
            inner.windows.insert(to.clone(), windows);
        }
        for stream in inner.streams.iter_mut().filter(|s| s.of == self.name) {
            stream.of = to.clone();
        }
        Ok(())
    }

    fn is_alive(&self) -> Result<bool, AliveError> {
        self.record(MockPtyCall::IsAlive {
            name: self.name.clone(),
        });
        Ok(self.inner.lock().unwrap().alive.contains(&self.name))
    }

    fn kill(&self) -> Result<(), KillError> {
        self.record(MockPtyCall::Kill {
            name: self.name.clone(),
        });
        let mut inner = self.inner.lock().unwrap();
        if inner.kill_errors.contains(&self.name) {
            bail!(KillError::Failed);
        }
        inner.alive.remove(&self.name);
        inner.end_streams(&self.name, &StreamEnd::SessionEnded);
        drop(inner);
        self.streamed.notify_all();
        Ok(())
    }

    fn name(&self) -> &PtyName {
        &self.name
    }

    fn run_window(&self, window: &str, cmd: &str, _cwd: &Path) -> Result<(), WindowError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::RunWindow {
            name: self.name.clone(),
            window: window.to_string(),
            cmd: cmd.to_string(),
        });
        inner
            .windows
            .entry(self.name.clone())
            .or_default()
            .push(PtyWindow {
                name: window.to_string(),
                state: WindowState::Running,
            });
        Ok(())
    }

    fn windows(&self) -> Result<Vec<PtyWindow>, WindowError> {
        Ok(self
            .inner
            .lock()
            .unwrap()
            .windows
            .get(&self.name)
            .cloned()
            .unwrap_or_default())
    }

    fn kill_window(&self, window: &str) -> Result<(), WindowError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::KillWindow {
            name: self.name.clone(),
            window: window.to_string(),
        });
        let windows = inner.windows.entry(self.name.clone()).or_default();
        let before = windows.len();
        windows.retain(|w| w.name != window);
        if windows.len() == before {
            bail!(WindowError::NotFound(window.to_string()));
        }
        Ok(())
    }

    fn rename_window(&self, window: &str, to: &str) -> Result<(), WindowError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::RenameWindow {
            name: self.name.clone(),
            window: window.to_string(),
            to: to.to_string(),
        });
        let found = inner
            .windows
            .entry(self.name.clone())
            .or_default()
            .iter_mut()
            .find(|w| w.name == window);
        match found {
            Some(w) => {
                w.name = to.to_string();
                Ok(())
            }
            None => bail!(WindowError::NotFound(window.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_records_call_and_marks_alive() {
        let mock = MockPtyBackend::new();
        let pty = mock
            .spawn("echo hello", &PtyName::new("test"), Path::new("/tmp"))
            .unwrap();
        assert!(pty.is_alive().unwrap());
        assert_eq!(mock.spawns(), vec![PtyName::new("test")]);
    }

    #[test]
    fn kill_marks_dead() {
        let mock = MockPtyBackend::new();
        let pty = mock
            .spawn("echo hello", &PtyName::new("test"), Path::new("/tmp"))
            .unwrap();
        pty.kill().unwrap();
        assert!(!pty.is_alive().unwrap());
        assert!(mock.connect(&PtyName::new("test")).is_err());
    }

    #[test]
    fn a_renamed_session_is_alive_under_its_new_name_in_the_same_directory() {
        let backend = MockPtyBackend::new().with_alive_at("/work/fix", "fix");
        let pty = backend.connect(&PtyName::new("fix")).unwrap();

        pty.rename(&PtyName::new("komrade/fix/claude")).unwrap();

        assert_eq!(
            backend.alive().unwrap(),
            [AlivePty {
                name: PtyName::new("komrade/fix/claude"),
                directory: PathBuf::from("/work/fix"),
                is_marked: true,
                started_by: StartedBy::NotKnown,
                attached: false,
                last_active: 0,
                windows: Vec::new(),
            }]
        );
    }

    #[test]
    fn a_session_is_shown_in_a_client_that_is_there_and_in_no_other() {
        let backend = MockPtyBackend::new()
            .with_alive("notes")
            .with_client("/dev/ttys004");
        let pty = backend.connect(&PtyName::new("notes")).unwrap();

        assert!(pty.switch_client("/dev/ttys004").is_ok());
        assert!(pty.switch_client("/dev/ttys009").is_err());
    }

    #[test]
    fn a_stream_hands_out_what_is_printed_and_ends_with_its_session() {
        let backend = MockPtyBackend::new().with_alive("fix");
        let name = PtyName::new("fix");
        let pty = backend.connect(&name).unwrap();
        let size = PtySize {
            columns: 80,
            rows: 24,
        };
        let stream = pty.stream(size, Sizing::Fits).unwrap();

        backend.print(&name, b"$ ls");
        pty.kill().unwrap();

        assert_eq!(stream.next(), Streamed::Bytes(b"$ ls".to_vec()));
        assert_eq!(stream.next(), Streamed::Ended(StreamEnd::SessionEnded));
        assert_eq!(stream.write(b"ls"), Err(WriteStreamError::Ended));
    }

    #[test]
    fn dropping_a_stream_leaves_its_session_alive() {
        let backend = MockPtyBackend::new().with_alive("fix");
        let name = PtyName::new("fix");
        let pty = backend.connect(&name).unwrap();
        let size = PtySize {
            columns: 80,
            rows: 24,
        };

        let stream = pty.stream(size, Sizing::GivesWay).unwrap();
        assert_eq!(backend.open_streams(&name), 1);
        drop(stream);

        assert_eq!(backend.open_streams(&name), 0);
        assert!(pty.is_alive().unwrap());
    }

    #[test]
    fn connect_fails_for_unknown_name() {
        let mock = MockPtyBackend::new();
        assert!(mock.connect(&PtyName::new("unknown")).is_err());
    }

    #[test]
    fn windows_run_exit_rename_and_die() {
        let mock = MockPtyBackend::new();
        let name = PtyName::new("test");
        let pty = mock.spawn("sh", &name, Path::new("/tmp")).unwrap();

        pty.run_window("testing", "cargo test", Path::new("/tmp"))
            .unwrap();
        mock.set_window_state(&name, "testing", WindowState::Exited(1));
        pty.rename_window("testing", "testing-1").unwrap();
        assert_eq!(
            pty.windows().unwrap(),
            vec![PtyWindow {
                name: "testing-1".into(),
                state: WindowState::Exited(1),
            }]
        );

        pty.kill_window("testing-1").unwrap();
        assert!(pty.windows().unwrap().is_empty());
    }

    #[test]
    fn handle_calls_are_recorded_on_the_backend() {
        let mock = MockPtyBackend::new();
        let pty = mock
            .spawn("echo hello", &PtyName::new("test"), Path::new("/tmp"))
            .unwrap();
        pty.switch_to().unwrap();
        pty.attach().unwrap();
        assert_eq!(mock.switches(), vec![PtyName::new("test")]);
        assert_eq!(mock.attaches(), vec![PtyName::new("test")]);
    }
}
