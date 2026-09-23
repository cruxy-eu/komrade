use crate::{
    AliveError, AttachError, ConnectError, KillError, Pty, PtyBackend, PtyName, SpawnError,
};
use exn::{Result, bail};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Recorded call to the mock PTY backend or one of its handles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockPtyCall {
    Spawn {
        cmd: String,
        name: PtyName,
        cwd: PathBuf,
    },
    Connect {
        name: PtyName,
    },
    Attach {
        name: PtyName,
    },
    SwitchTo {
        name: PtyName,
    },
    IsAlive {
        name: PtyName,
    },
    Kill {
        name: PtyName,
    },
}

#[derive(Debug, Default)]
struct Inner {
    calls: Vec<MockPtyCall>,
    alive: HashSet<PtyName>,
    spawn_errors: HashSet<PtyName>,
}

/// Mock PTY backend for testing.
///
/// Handles share the backend's call log and liveness, so calls made through a
/// handle (attach, switch, kill) are visible on the backend.
#[derive(Debug, Default)]
pub struct MockPtyBackend {
    inner: Arc<Mutex<Inner>>,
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

    /// Configure spawn to fail for a given session name.
    pub fn with_spawn_error(self, name: impl Into<PtyName>) -> Self {
        self.inner.lock().unwrap().spawn_errors.insert(name.into());
        self
    }

    /// Get all recorded calls.
    pub fn calls(&self) -> Vec<MockPtyCall> {
        self.inner.lock().unwrap().calls.clone()
    }

    /// Get names from all `Spawn` calls.
    pub fn spawns(&self) -> Vec<PtyName> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                MockPtyCall::Spawn { name, .. } => Some(name),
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
        self.inner.lock().unwrap().alive.remove(name);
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

    fn handle(&self, name: &PtyName) -> MockPty {
        MockPty {
            name: name.clone(),
            inner: Arc::clone(&self.inner),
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
        drop(inner);
        Ok(self.handle(name))
    }

    fn connect(&self, name: &PtyName) -> Result<MockPty, ConnectError> {
        let mut inner = self.inner.lock().unwrap();
        inner
            .calls
            .push(MockPtyCall::Connect { name: name.clone() });
        if !inner.alive.contains(name) {
            bail!(ConnectError::NotFound);
        }
        drop(inner);
        Ok(self.handle(name))
    }
}

/// Mock PTY session handle.
#[derive(Debug)]
pub struct MockPty {
    name: PtyName,
    inner: Arc<Mutex<Inner>>,
}

impl MockPty {
    fn record(&self, call: MockPtyCall) {
        self.inner.lock().unwrap().calls.push(call);
    }
}

impl Pty for MockPty {
    fn attach(&self) -> Result<(), AttachError> {
        self.record(MockPtyCall::Attach {
            name: self.name.clone(),
        });
        Ok(())
    }

    fn switch_to(&self) -> Result<(), AttachError> {
        self.record(MockPtyCall::SwitchTo {
            name: self.name.clone(),
        });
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
        self.inner.lock().unwrap().alive.remove(&self.name);
        Ok(())
    }

    fn name(&self) -> &PtyName {
        &self.name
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
    fn connect_fails_for_unknown_name() {
        let mock = MockPtyBackend::new();
        assert!(mock.connect(&PtyName::new("unknown")).is_err());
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
