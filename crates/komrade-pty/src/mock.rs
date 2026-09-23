use crate::{
    AliveError, AttachError, ConnectError, KillError, Pty, PtyBackend, Socket, SpawnError,
};
use exn::{Result, bail};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Recorded call to the mock PTY backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockPtyCall {
    Spawn {
        cmd: String,
        socket: Socket,
        cwd: PathBuf,
    },
    Connect {
        socket: Socket,
    },
    Attach {
        socket: Socket,
    },
    IsAlive {
        socket: Socket,
    },
    Kill {
        socket: Socket,
    },
}

#[derive(Debug, Default)]
struct Inner {
    calls: Vec<MockPtyCall>,
    alive_sockets: HashSet<Socket>,
    spawn_errors: HashSet<Socket>,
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
    pub fn with_alive_socket(self, socket: impl Into<Socket>) -> Self {
        self.inner
            .lock()
            .unwrap()
            .alive_sockets
            .insert(socket.into());
        self
    }

    /// Configure spawn to fail for a given socket path.
    pub fn with_spawn_error(self, socket: impl Into<Socket>) -> Self {
        self.inner
            .lock()
            .unwrap()
            .spawn_errors
            .insert(socket.into());
        self
    }

    /// Get all recorded calls.
    pub fn calls(&self) -> Vec<MockPtyCall> {
        self.inner.lock().unwrap().calls.clone()
    }

    /// Get sockets from all `Spawn` calls.
    pub fn spawns(&self) -> Vec<Socket> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                MockPtyCall::Spawn { socket, .. } => Some(socket),
                _ => None,
            })
            .collect()
    }

    /// Get sockets from all `Connect` calls.
    pub fn connects(&self) -> Vec<Socket> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                MockPtyCall::Connect { socket } => Some(socket),
                _ => None,
            })
            .collect()
    }

    /// Assert that a `Spawn` call was recorded for the given socket.
    #[track_caller]
    pub fn assert_spawned(&self, socket: &Socket) {
        assert!(
            self.spawns().contains(socket),
            "expected Spawn for {socket}, got: {:?}",
            self.calls()
        );
    }

    /// Remove a socket from alive tracking (simulates reboot / socket gone).
    pub fn mark_dead(&self, socket: &Socket) {
        self.inner.lock().unwrap().alive_sockets.remove(socket);
    }

    /// Assert that a `Connect` call was recorded for the given socket.
    #[track_caller]
    pub fn assert_connected(&self, socket: &Socket) {
        assert!(
            self.connects().contains(socket),
            "expected Connect for {socket}, got: {:?}",
            self.calls()
        );
    }
}

impl PtyBackend for MockPtyBackend {
    type Pty = MockPty;

    fn spawn(&self, cmd: &str, socket: &Socket, cwd: &Path) -> Result<MockPty, SpawnError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::Spawn {
            cmd: cmd.to_string(),
            socket: socket.clone(),
            cwd: cwd.to_path_buf(),
        });
        if inner.spawn_errors.contains(socket) {
            bail!(SpawnError::Failed(cmd.to_string()));
        }
        inner.alive_sockets.insert(socket.clone());
        Ok(MockPty {
            socket: socket.clone(),
            inner: Mutex::new(MockPtyInner {
                calls: Vec::new(),
                alive: true,
            }),
        })
    }

    fn connect(&self, socket: &Socket) -> Result<MockPty, ConnectError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::Connect {
            socket: socket.clone(),
        });
        if !inner.alive_sockets.contains(socket) {
            bail!(ConnectError::NotFound);
        }
        Ok(MockPty {
            socket: socket.clone(),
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
    socket: Socket,
    inner: Mutex<MockPtyInner>,
}

impl MockPty {
    /// Get all recorded calls on this handle.
    pub fn calls(&self) -> Vec<MockPtyCall> {
        self.inner.lock().unwrap().calls.clone()
    }
}

impl Pty for MockPty {
    fn attach(&self) -> Result<(), AttachError> {
        self.inner.lock().unwrap().calls.push(MockPtyCall::Attach {
            socket: self.socket.clone(),
        });
        Ok(())
    }

    fn attach_cmd(&self, _target: &str) -> String {
        format!("mock-attach {}", self.socket)
    }

    fn is_alive(&self) -> Result<bool, AliveError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::IsAlive {
            socket: self.socket.clone(),
        });
        Ok(inner.alive)
    }

    fn kill(&self) -> Result<(), KillError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::Kill {
            socket: self.socket.clone(),
        });
        inner.alive = false;
        Ok(())
    }

    fn socket(&self) -> &Socket {
        &self.socket
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Socket;

    #[test]
    fn spawn_records_call_and_marks_alive() {
        let mock = MockPtyBackend::new();
        let socket = Socket::new("/tmp/test.sock");
        let pty = mock
            .spawn("echo hello", &socket, Path::new("/tmp"))
            .unwrap();
        assert!(pty.is_alive().unwrap());
    }

    #[test]
    fn kill_marks_dead() {
        let mock = MockPtyBackend::new();
        let socket = Socket::new("/tmp/test.sock");
        let pty = mock
            .spawn("echo hello", &socket, Path::new("/tmp"))
            .unwrap();
        assert!(pty.is_alive().unwrap());
        pty.kill().unwrap();
        assert!(!pty.is_alive().unwrap());
    }

    #[test]
    fn connect_fails_for_unknown_socket() {
        let mock = MockPtyBackend::new();
        let socket = Socket::new("/tmp/unknown.sock");
        let result = mock.connect(&socket);
        assert!(result.is_err());
    }

    #[test]
    fn connect_succeeds_after_spawn() {
        let mock = MockPtyBackend::new();
        let socket = Socket::new("/tmp/test.sock");
        mock.spawn("echo hello", &socket, Path::new("/tmp"))
            .unwrap();
        let pty = mock.connect(&socket).unwrap();
        assert!(pty.is_alive().unwrap());
    }
}
