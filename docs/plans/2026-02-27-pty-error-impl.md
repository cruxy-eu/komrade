# PTY Error Redesign Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Replace the flat `PtyError` enum with per-method error types, a `Socket` newtype, and `exn`-based error chaining.

**Architecture:** Each trait method gets its own error type. `DtachNotFound` moves to the constructor. A `Socket` newtype replaces raw `PathBuf`. All methods return `exn::Result`.

**Tech Stack:** Rust, thiserror, exn 0.2

**Design doc:** `docs/plans/2026-02-27-pty-error-redesign.md`

**Branch:** `feat/pty-backend-trait` (PR #38)

---

### Task 1: Add exn dependency to komrade-pty

**Files:**
- Modify: `komrade-pty/Cargo.toml`

**Step 1: Add exn to dependencies**

In `komrade-pty/Cargo.toml`, add `exn` to `[dependencies]`:

```toml
[dependencies]
exn.workspace = true
thiserror.workspace = true
tracing.workspace = true
which.workspace = true
```

**Step 2: Verify it builds**

Run: `cargo check -p komrade-pty`
Expected: success

**Step 3: Commit**

```
feat(pty): add exn dependency
```

---

### Task 2: Add Socket newtype

**Files:**
- Create: `komrade-pty/src/socket.rs`
- Modify: `komrade-pty/src/lib.rs`

**Step 1: Write tests for Socket**

Add to bottom of `komrade-pty/src/socket.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_and_path() {
        let socket = Socket::new("/tmp/test.sock");
        assert_eq!(socket.path(), Path::new("/tmp/test.sock"));
    }

    #[test]
    fn display_shows_path() {
        let socket = Socket::new("/tmp/test.sock");
        assert_eq!(socket.to_string(), "/tmp/test.sock");
    }

    #[test]
    fn as_ref_path() {
        let socket = Socket::new("/tmp/test.sock");
        let path: &Path = socket.as_ref();
        assert_eq!(path, Path::new("/tmp/test.sock"));
    }

    #[test]
    fn equality() {
        let a = Socket::new("/tmp/a.sock");
        let b = Socket::new("/tmp/a.sock");
        let c = Socket::new("/tmp/c.sock");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
```

**Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-pty socket`
Expected: compilation error — `Socket` doesn't exist yet.

**Step 3: Implement Socket**

Write `komrade-pty/src/socket.rs` (above the tests):

```rust
use std::fmt;
use std::path::{Path, PathBuf};

/// Path to a PTY session socket.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Socket(PathBuf);

impl Socket {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn exists(&self) -> bool {
        self.0.exists()
    }
}

impl AsRef<Path> for Socket {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl fmt::Display for Socket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}
```

Add to `komrade-pty/src/lib.rs`:

```rust
mod socket;
pub use socket::Socket;
```

**Step 4: Run tests to verify they pass**

Run: `cargo test -p komrade-pty socket`
Expected: all 4 tests pass.

**Step 5: Commit**

```
feat(pty): add Socket newtype
```

---

### Task 3: Replace PtyError with per-method error types

**Files:**
- Modify: `komrade-pty/src/lib.rs`

**Step 1: Replace the PtyError enum**

Remove the entire `PtyError` enum and replace with:

```rust
use exn::{Result, ResultExt, bail};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum SpawnError {
    #[error("failed to spawn process '{0}'")]
    Failed(String),
}

#[derive(Error, Debug)]
pub enum ConnectError {
    #[error("session not found")]
    NotFound,

    #[error("session unavailable")]
    Unavailable,
}

#[derive(Error, Debug)]
pub enum AttachError {
    #[error("session not found")]
    NotFound,

    #[error("failed to attach")]
    Failed,
}

#[derive(Error, Debug)]
pub enum KillError {
    #[error("failed to kill process")]
    Failed,
}

#[derive(Error, Debug)]
pub enum AliveError {
    #[error("failed to check process status")]
    Failed,
}
```

**Step 2: Update trait signatures**

Replace both traits with:

```rust
/// Factory for creating and reconnecting to PTY sessions.
pub trait PtyBackend: Debug + Send + Sync {
    type Pty: Pty;

    /// Spawn a command in a detached PTY, returning a handle.
    fn spawn(&self, cmd: &str, socket: &Socket, cwd: &Path) -> Result<Self::Pty, SpawnError>;

    /// Reconnect to an existing PTY session by socket path.
    fn connect(&self, socket: &Socket) -> Result<Self::Pty, ConnectError>;
}

/// Handle to a running PTY session.
pub trait Pty: Debug {
    /// Attach the current terminal to this session (blocks).
    fn attach(&self) -> Result<(), AttachError>;

    /// Return the shell command that attaches to this session.
    fn attach_cmd(&self) -> String;

    /// Check if the process is still alive.
    fn is_alive(&self) -> Result<bool, AliveError>;

    /// Kill the process and clean up the socket.
    fn kill(&self) -> Result<(), KillError>;

    /// The socket path for this session.
    fn socket(&self) -> &Socket;
}
```

Remove the old `use std::path::PathBuf;` import (no longer needed in lib.rs).
Keep `use std::path::Path;` (still used by `PtyBackend::spawn`).

**Step 3: Verify it does NOT compile yet**

Run: `cargo check -p komrade-pty`
Expected: errors in `dtach.rs` and `mock.rs` — they still reference `PtyError` and `&Path`.

**Step 4: Commit**

```
feat(pty): replace PtyError with per-method error types and Socket
```

---

### Task 4: Update DtachBackend and DtachPty

**Files:**
- Modify: `komrade-pty/src/dtach.rs`

**Step 1: Update imports and DtachNotFound**

Replace the imports at the top:

```rust
use crate::{AliveError, AttachError, ConnectError, KillError, Pty, PtyBackend, Socket, SpawnError};
use exn::{Result, ResultExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

#[derive(Error, Debug)]
#[error("dtach not found — install via `brew install dtach` or `apt install dtach`")]
pub struct DtachNotFound;
```

**Step 2: Update DtachBackend::new()**

```rust
impl DtachBackend {
    /// Create a new backend, locating the dtach binary on PATH.
    pub fn new() -> Result<Self, DtachNotFound> {
        let dtach_path = which::which("dtach").or_raise(|| DtachNotFound)?;
        Ok(Self { dtach_path })
    }
}
```

**Step 3: Update DtachBackend PtyBackend impl**

Change `socket: &Path` to `socket: &Socket` in both methods.
Use `or_raise()` instead of `map_err()`.

```rust
impl PtyBackend for DtachBackend {
    type Pty = DtachPty;

    fn spawn(&self, cmd: &str, socket: &Socket, cwd: &Path) -> Result<DtachPty, SpawnError> {
        if let Some(parent) = socket.path().parent() {
            std::fs::create_dir_all(parent)
                .or_raise(|| SpawnError::Failed(cmd.to_string()))?;
        }

        let status = Command::new(&self.dtach_path)
            .args(["-n", &socket.to_string()])
            .args(["/bin/sh", "-c", cmd])
            .current_dir(cwd)
            .status()
            .or_raise(|| SpawnError::Failed(cmd.to_string()))?;

        if !status.success() {
            exn::bail!(SpawnError::Failed(cmd.to_string()));
        }

        Ok(DtachPty {
            socket: socket.clone(),
            dtach_path: self.dtach_path.clone(),
        })
    }

    fn connect(&self, socket: &Socket) -> Result<DtachPty, ConnectError> {
        if !socket.exists() {
            exn::bail!(ConnectError::NotFound);
        }
        Ok(DtachPty {
            socket: socket.clone(),
            dtach_path: self.dtach_path.clone(),
        })
    }
}
```

**Step 4: Update DtachPty struct and Pty impl**

Change `socket: PathBuf` to `socket: Socket`:

```rust
#[derive(Debug)]
pub struct DtachPty {
    socket: Socket,
    dtach_path: PathBuf,
}

impl Pty for DtachPty {
    fn attach(&self) -> Result<(), AttachError> {
        if !self.socket.exists() {
            exn::bail!(AttachError::NotFound);
        }
        let status = Command::new(&self.dtach_path)
            .args(["-a", &self.socket.to_string()])
            .status()
            .or_raise(|| AttachError::Failed)?;
        if !status.success() {
            exn::bail!(AttachError::Failed);
        }
        Ok(())
    }

    fn attach_cmd(&self) -> String {
        format!("{} -a {}", self.dtach_path.display(), self.socket)
    }

    fn is_alive(&self) -> Result<bool, AliveError> {
        if !self.socket.exists() {
            return Ok(false);
        }
        match UnixStream::connect(self.socket.as_ref()) {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }

    fn kill(&self) -> Result<(), KillError> {
        if !self.socket.exists() {
            return Ok(());
        }
        std::fs::remove_file(self.socket.as_ref())
            .or_raise(|| KillError::Failed)?;
        Ok(())
    }

    fn socket(&self) -> &Socket {
        &self.socket
    }
}
```

**Step 5: Update dtach tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Socket;

    #[test]
    fn new_succeeds_when_dtach_available() {
        if std::process::Command::new("dtach")
            .arg("--help")
            .output()
            .is_err()
        {
            return;
        }
        assert!(DtachBackend::new().is_ok());
    }

    #[test]
    fn connect_fails_for_nonexistent_socket() {
        if DtachBackend::new().is_err() {
            return;
        }
        let backend = DtachBackend::new().unwrap();
        let socket = Socket::new("/tmp/nonexistent-komrade-test.sock");
        let result = backend.connect(&socket);
        assert!(result.is_err());
    }
}
```

**Step 6: Run tests**

Run: `cargo test -p komrade-pty dtach`
Expected: dtach tests pass (or skip if dtach not installed).

**Step 7: Commit**

```
feat(pty): update DtachBackend to per-method errors and Socket
```

---

### Task 5: Update MockPtyBackend and MockPty

**Files:**
- Modify: `komrade-pty/src/mock.rs`

**Step 1: Update imports and MockPtyCall**

```rust
use crate::{AliveError, AttachError, ConnectError, KillError, Pty, PtyBackend, Socket, SpawnError};
use exn::{Result, bail};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockPtyCall {
    Spawn { cmd: String, socket: Socket, cwd: PathBuf },
    Connect { socket: Socket },
    Attach { socket: Socket },
    IsAlive { socket: Socket },
    Kill { socket: Socket },
}
```

**Step 2: Update Inner to use Socket**

```rust
#[derive(Debug, Default)]
struct Inner {
    calls: Vec<MockPtyCall>,
    alive_sockets: HashSet<Socket>,
    spawn_errors: HashSet<Socket>,
}
```

**Step 3: Update MockPtyBackend builder methods**

```rust
impl MockPtyBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mark a socket as alive (is_alive will return true).
    pub fn with_alive_socket(self, socket: impl Into<PathBuf>) -> Self {
        self.inner.lock().unwrap().alive_sockets.insert(Socket::new(socket));
        self
    }

    /// Configure spawn to fail for a given socket path.
    pub fn with_spawn_error(self, socket: impl Into<PathBuf>) -> Self {
        self.inner.lock().unwrap().spawn_errors.insert(Socket::new(socket));
        self
    }

    /// Get all recorded calls.
    pub fn calls(&self) -> Vec<MockPtyCall> {
        self.inner.lock().unwrap().calls.clone()
    }
}
```

**Step 4: Update PtyBackend impl for MockPtyBackend**

```rust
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
```

**Step 5: Update MockPty**

```rust
#[derive(Debug)]
struct MockPtyInner {
    calls: Vec<MockPtyCall>,
    alive: bool,
}

#[derive(Debug)]
pub struct MockPty {
    socket: Socket,
    inner: Mutex<MockPtyInner>,
}

impl MockPty {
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

    fn attach_cmd(&self) -> String {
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
```

**Step 6: Update mock tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Socket;

    #[test]
    fn spawn_records_call_and_marks_alive() {
        let mock = MockPtyBackend::new();
        let socket = Socket::new("/tmp/test.sock");
        let pty = mock.spawn("echo hello", &socket, Path::new("/tmp")).unwrap();
        assert!(pty.is_alive().unwrap());
    }

    #[test]
    fn kill_marks_dead() {
        let mock = MockPtyBackend::new();
        let socket = Socket::new("/tmp/test.sock");
        let pty = mock.spawn("echo hello", &socket, Path::new("/tmp")).unwrap();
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
        mock.spawn("echo hello", &socket, Path::new("/tmp")).unwrap();
        let pty = mock.connect(&socket).unwrap();
        assert!(pty.is_alive().unwrap());
    }
}
```

**Step 7: Run all tests**

Run: `cargo test -p komrade-pty`
Expected: all tests pass.

**Step 8: Commit**

```
feat(pty): update MockPtyBackend to per-method errors and Socket
```

---

### Task 6: Final checks

**Step 1: Run clippy**

Run: `cargo clippy -p komrade-pty`
Expected: no warnings.

**Step 2: Run fmt**

Run: `cargo fmt -p komrade-pty`
Expected: no changes (or apply formatting).

**Step 3: Run full workspace build**

Run: `cargo build`
Expected: success (no other crates depend on komrade-pty yet).

**Step 4: Commit if any formatting changes**

```
style(pty): apply formatting
```
