use crate::{Pty, PtyBackend, PtyError};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Recorded call to the mock PTY backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockPtyCall {
    Spawn { cmd: String, socket: PathBuf, cwd: PathBuf },
    Connect { socket: PathBuf },
    Attach { socket: PathBuf },
    IsAlive { socket: PathBuf },
    Kill { socket: PathBuf },
}

#[derive(Debug, Default)]
struct Inner {
    calls: Vec<MockPtyCall>,
    alive_sockets: HashSet<PathBuf>,
    spawn_errors: HashSet<PathBuf>,
}

/// Mock PTY backend for testing.
#[derive(Debug, Default)]
pub struct MockPtyBackend {
    inner: Mutex<Inner>,
}

impl MockPtyBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mark a socket as alive (is_alive will return true).
    pub fn with_alive_socket(self, socket: impl Into<PathBuf>) -> Self {
        self.inner.lock().unwrap().alive_sockets.insert(socket.into());
        self
    }

    /// Configure spawn to fail for a given socket path.
    pub fn with_spawn_error(self, socket: impl Into<PathBuf>) -> Self {
        self.inner.lock().unwrap().spawn_errors.insert(socket.into());
        self
    }

    /// Get all recorded calls.
    pub fn calls(&self) -> Vec<MockPtyCall> {
        self.inner.lock().unwrap().calls.clone()
    }
}

impl PtyBackend for MockPtyBackend {
    type Pty = MockPty;

    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<MockPty, PtyError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::Spawn {
            cmd: cmd.to_string(),
            socket: socket.to_path_buf(),
            cwd: cwd.to_path_buf(),
        });
        if inner.spawn_errors.contains(socket) {
            return Err(PtyError::SpawnFailed {
                cmd: cmd.to_string(),
                source: std::io::Error::other("mock error"),
            });
        }
        inner.alive_sockets.insert(socket.to_path_buf());
        Ok(MockPty {
            socket: socket.to_path_buf(),
            inner: Mutex::new(MockPtyInner {
                calls: Vec::new(),
                alive: true,
            }),
        })
    }

    fn connect(&self, socket: &Path) -> Result<MockPty, PtyError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::Connect {
            socket: socket.to_path_buf(),
        });
        if !inner.alive_sockets.contains(socket) {
            return Err(PtyError::SocketNotFound {
                socket: socket.to_path_buf(),
            });
        }
        Ok(MockPty {
            socket: socket.to_path_buf(),
            inner: Mutex::new(MockPtyInner {
                calls: Vec::new(),
                alive: true,
            }),
        })
    }
}

#[derive(Debug)]
struct MockPtyInner {
    calls: Vec<MockPtyCall>,
    alive: bool,
}

/// Mock PTY session handle.
#[derive(Debug)]
pub struct MockPty {
    socket: PathBuf,
    inner: Mutex<MockPtyInner>,
}

impl MockPty {
    /// Get all recorded calls on this handle.
    pub fn calls(&self) -> Vec<MockPtyCall> {
        self.inner.lock().unwrap().calls.clone()
    }
}

impl Pty for MockPty {
    fn attach(&self) -> Result<(), PtyError> {
        self.inner.lock().unwrap().calls.push(MockPtyCall::Attach {
            socket: self.socket.clone(),
        });
        Ok(())
    }

    fn attach_cmd(&self) -> String {
        format!("mock-attach {}", self.socket.display())
    }

    fn is_alive(&self) -> Result<bool, PtyError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::IsAlive {
            socket: self.socket.clone(),
        });
        Ok(inner.alive)
    }

    fn kill(&self) -> Result<(), PtyError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::Kill {
            socket: self.socket.clone(),
        });
        inner.alive = false;
        Ok(())
    }

    fn socket(&self) -> &Path {
        &self.socket
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_records_call_and_marks_alive() {
        let mock = MockPtyBackend::new();
        let socket = PathBuf::from("/tmp/test.sock");
        let pty = mock.spawn("echo hello", &socket, Path::new("/tmp")).unwrap();
        assert!(pty.is_alive().unwrap());
    }

    #[test]
    fn kill_marks_dead() {
        let mock = MockPtyBackend::new();
        let socket = PathBuf::from("/tmp/test.sock");
        let pty = mock.spawn("echo hello", &socket, Path::new("/tmp")).unwrap();
        assert!(pty.is_alive().unwrap());
        pty.kill().unwrap();
        assert!(!pty.is_alive().unwrap());
    }

    #[test]
    fn connect_fails_for_unknown_socket() {
        let mock = MockPtyBackend::new();
        let result = mock.connect(Path::new("/tmp/unknown.sock"));
        assert!(result.is_err());
    }

    #[test]
    fn connect_succeeds_after_spawn() {
        let mock = MockPtyBackend::new();
        let socket = PathBuf::from("/tmp/test.sock");
        mock.spawn("echo hello", &socket, Path::new("/tmp")).unwrap();
        let pty = mock.connect(&socket).unwrap();
        assert!(pty.is_alive().unwrap());
    }
}
