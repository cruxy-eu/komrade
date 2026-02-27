# PTY/Detach Support Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Add a PTY backend (dtach) so every session runs in a detachable process, with tmux as an optional viewer layer.

**Architecture:** New `komrade-pty` crate with `PtyBackend` (factory) + `Pty` (session handle) traits. `DtachBackend`/`DtachPty` implement them. `WindowPtyExt` extension trait in komrade-core bridges `Window` + `Pty`. `Context` gains `type Pty: PtyBackend`. Client orchestrates spawn/attach/kill at the application layer.

**Tech Stack:** Rust, dtach (external binary), unix sockets, `which` crate for binary discovery.

---

### Task 1: Create `komrade-pty` crate with traits

**Files:**
- Create: `komrade-pty/Cargo.toml`
- Create: `komrade-pty/src/lib.rs`
- Modify: `Cargo.toml` (workspace root)

**Step 1: Create `komrade-pty/Cargo.toml`**

```toml
[package]
name = "komrade-pty"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "PTY backend abstraction for komrade"

[features]
test-support = []

[dependencies]
thiserror.workspace = true
tracing.workspace = true
which = "7"
```

**Step 2: Create `komrade-pty/src/lib.rs`**

```rust
mod dtach;

#[cfg(any(test, feature = "test-support"))]
mod mock;
#[cfg(any(test, feature = "test-support"))]
pub use mock::{MockPty, MockPtyBackend, MockPtyCall};

pub use dtach::{DtachBackend, DtachPty};

use std::fmt::Debug;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum PtyError {
    #[error("dtach not found — install via `brew install dtach` or `apt install dtach`")]
    DtachNotFound,
    #[error("Failed to spawn process '{cmd}': {source}")]
    SpawnFailed {
        cmd: String,
        #[source]
        source: std::io::Error,
    },
    #[error("Failed to attach to socket {}: {source}", socket.display())]
    AttachFailed {
        socket: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Socket not found: {}", socket.display())]
    SocketNotFound { socket: PathBuf },
    #[error("Process is dead: {}", socket.display())]
    ProcessDead { socket: PathBuf },
    #[error("Failed to kill process: {source}")]
    KillFailed {
        #[source]
        source: std::io::Error,
    },
}

/// Factory for creating and reconnecting to PTY sessions.
pub trait PtyBackend: Debug + Send + Sync {
    type Pty: Pty;

    /// Spawn a command in a detached PTY, returning a handle.
    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<Self::Pty, PtyError>;

    /// Reconnect to an existing PTY session by socket path.
    fn connect(&self, socket: &Path) -> Result<Self::Pty, PtyError>;
}

/// Handle to a running PTY session.
pub trait Pty: Debug {
    /// Attach the current terminal to this session (blocks).
    fn attach(&self) -> Result<(), PtyError>;

    /// Return the shell command that attaches to this session.
    fn attach_cmd(&self) -> String;

    /// Check if the process is still alive.
    fn is_alive(&self) -> Result<bool, PtyError>;

    /// Kill the process and clean up the socket.
    fn kill(&self) -> Result<(), PtyError>;

    /// The socket path for this session.
    fn socket(&self) -> &Path;
}
```

**Step 3: Add to workspace**

In root `Cargo.toml`, add `"komrade-pty"` to `members` array and add to `[workspace.dependencies]`:
```toml
komrade-pty = { path = "komrade-pty" }
which = "7"
```

**Step 4: Verify it compiles (will fail — dtach/mock modules missing)**

Run: `cargo check -p komrade-pty 2>&1 | head -5`
Expected: error about missing `dtach` module — this is expected, we create it next.

**Step 5: Commit**

```bash
git add komrade-pty/Cargo.toml komrade-pty/src/lib.rs Cargo.toml
git commit -m "feat(pty): add komrade-pty crate with PtyBackend and Pty traits"
```

---

### Task 2: Implement `DtachBackend` and `DtachPty`

**Files:**
- Create: `komrade-pty/src/dtach.rs`

**Step 1: Write test for `DtachBackend::new()`**

At bottom of `komrade-pty/src/dtach.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_succeeds_when_dtach_available() {
        if std::process::Command::new("dtach")
            .arg("--help")
            .output()
            .is_err()
        {
            return; // skip if dtach not installed
        }
        assert!(DtachBackend::new().is_ok());
    }

    #[test]
    fn connect_fails_for_nonexistent_socket() {
        if DtachBackend::new().is_err() {
            return;
        }
        let backend = DtachBackend::new().unwrap();
        let result = backend.connect(Path::new("/tmp/nonexistent-komrade-test.sock"));
        assert!(result.is_err());
    }
}
```

**Step 2: Implement `DtachBackend` and `DtachPty`**

```rust
use crate::{Pty, PtyBackend, PtyError};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;

/// PTY backend using dtach for detached session management.
#[derive(Debug)]
pub struct DtachBackend {
    dtach_path: PathBuf,
}

impl DtachBackend {
    /// Create a new backend, locating the dtach binary on PATH.
    pub fn new() -> Result<Self, PtyError> {
        let dtach_path = which::which("dtach").map_err(|_| PtyError::DtachNotFound)?;
        Ok(Self { dtach_path })
    }
}

impl PtyBackend for DtachBackend {
    type Pty = DtachPty;

    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<DtachPty, PtyError> {
        if let Some(parent) = socket.parent() {
            std::fs::create_dir_all(parent).map_err(|source| PtyError::SpawnFailed {
                cmd: cmd.to_string(),
                source,
            })?;
        }

        let status = Command::new(&self.dtach_path)
            .args(["-n", &socket.display().to_string()])
            .args(["/bin/sh", "-c", cmd])
            .current_dir(cwd)
            .status()
            .map_err(|source| PtyError::SpawnFailed {
                cmd: cmd.to_string(),
                source,
            })?;

        if !status.success() {
            return Err(PtyError::SpawnFailed {
                cmd: cmd.to_string(),
                source: std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("dtach exited with status {status}"),
                ),
            });
        }

        Ok(DtachPty {
            socket: socket.to_path_buf(),
            dtach_path: self.dtach_path.clone(),
        })
    }

    fn connect(&self, socket: &Path) -> Result<DtachPty, PtyError> {
        if !socket.exists() {
            return Err(PtyError::SocketNotFound {
                socket: socket.to_path_buf(),
            });
        }
        Ok(DtachPty {
            socket: socket.to_path_buf(),
            dtach_path: self.dtach_path.clone(),
        })
    }
}

/// Handle to a dtach-managed PTY session.
#[derive(Debug)]
pub struct DtachPty {
    socket: PathBuf,
    dtach_path: PathBuf,
}

impl Pty for DtachPty {
    fn attach(&self) -> Result<(), PtyError> {
        if !self.socket.exists() {
            return Err(PtyError::SocketNotFound {
                socket: self.socket.clone(),
            });
        }
        let status = Command::new(&self.dtach_path)
            .args(["-a", &self.socket.display().to_string()])
            .status()
            .map_err(|source| PtyError::AttachFailed {
                socket: self.socket.clone(),
                source,
            })?;
        if !status.success() {
            return Err(PtyError::AttachFailed {
                socket: self.socket.clone(),
                source: std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("dtach exited with status {status}"),
                ),
            });
        }
        Ok(())
    }

    fn attach_cmd(&self) -> String {
        format!("{} -a {}", self.dtach_path.display(), self.socket.display())
    }

    fn is_alive(&self) -> Result<bool, PtyError> {
        if !self.socket.exists() {
            return Ok(false);
        }
        match UnixStream::connect(&self.socket) {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }

    fn kill(&self) -> Result<(), PtyError> {
        if !self.socket.exists() {
            return Ok(());
        }
        std::fs::remove_file(&self.socket).map_err(|source| PtyError::KillFailed { source })?;
        Ok(())
    }

    fn socket(&self) -> &Path {
        &self.socket
    }
}
```

**Step 3: Verify it compiles**

Run: `cargo check -p komrade-pty`
Expected: still fails because mock module is missing, but `dtach` module should compile. If `test-support` feature isn't active, it should pass.

Run: `cargo check -p komrade-pty --no-default-features`
Expected: compiles (mock module gated behind feature)

**Step 4: Run tests**

Run: `cargo test -p komrade-pty`
Expected: PASS (tests skip if dtach not installed)

**Step 5: Commit**

```bash
git add komrade-pty/src/dtach.rs
git commit -m "feat(pty): implement DtachBackend and DtachPty"
```

---

### Task 3: Implement `MockPtyBackend` and `MockPty`

**Files:**
- Create: `komrade-pty/src/mock.rs`

**Step 1: Implement mocks**

Follow the same `RefCell` + call recording pattern as `komrade-git/src/mock.rs`:

```rust
use crate::{Pty, PtyBackend, PtyError};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Recorded call to the mock PTY backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockPtyCall {
    Spawn { cmd: String, socket: PathBuf, cwd: PathBuf },
    Connect { socket: PathBuf },
    Attach { socket: PathBuf },
    IsAlive { socket: PathBuf },
    Kill { socket: PathBuf },
}

/// Mock PTY backend for testing.
#[derive(Debug, Default)]
pub struct MockPtyBackend {
    calls: RefCell<Vec<MockPtyCall>>,
    alive_sockets: RefCell<HashSet<PathBuf>>,
    spawn_errors: RefCell<HashSet<PathBuf>>,
}

impl MockPtyBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_alive_socket(self, socket: impl Into<PathBuf>) -> Self {
        self.alive_sockets.borrow_mut().insert(socket.into());
        self
    }

    pub fn with_spawn_error(self, socket: impl Into<PathBuf>) -> Self {
        self.spawn_errors.borrow_mut().insert(socket.into());
        self
    }

    pub fn calls(&self) -> Vec<MockPtyCall> {
        self.calls.borrow().clone()
    }
}

impl PtyBackend for MockPtyBackend {
    type Pty = MockPty;

    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<MockPty, PtyError> {
        self.calls.borrow_mut().push(MockPtyCall::Spawn {
            cmd: cmd.to_string(),
            socket: socket.to_path_buf(),
            cwd: cwd.to_path_buf(),
        });
        if self.spawn_errors.borrow().contains(socket) {
            return Err(PtyError::SpawnFailed {
                cmd: cmd.to_string(),
                source: std::io::Error::new(std::io::ErrorKind::Other, "mock error"),
            });
        }
        self.alive_sockets.borrow_mut().insert(socket.to_path_buf());
        Ok(MockPty {
            socket: socket.to_path_buf(),
            calls: self.calls.clone(),
            alive_sockets: self.alive_sockets.clone(),
        })
    }

    fn connect(&self, socket: &Path) -> Result<MockPty, PtyError> {
        self.calls.borrow_mut().push(MockPtyCall::Connect {
            socket: socket.to_path_buf(),
        });
        if !self.alive_sockets.borrow().contains(socket) {
            return Err(PtyError::SocketNotFound {
                socket: socket.to_path_buf(),
            });
        }
        Ok(MockPty {
            socket: socket.to_path_buf(),
            calls: self.calls.clone(),
            alive_sockets: self.alive_sockets.clone(),
        })
    }
}

/// Mock PTY session handle.
#[derive(Debug)]
pub struct MockPty {
    socket: PathBuf,
    calls: RefCell<Vec<MockPtyCall>>,
    alive_sockets: RefCell<HashSet<PathBuf>>,
}

impl Pty for MockPty {
    fn attach(&self) -> Result<(), PtyError> {
        self.calls.borrow_mut().push(MockPtyCall::Attach {
            socket: self.socket.clone(),
        });
        Ok(())
    }

    fn attach_cmd(&self) -> String {
        format!("mock-attach {}", self.socket.display())
    }

    fn is_alive(&self) -> Result<bool, PtyError> {
        self.calls.borrow_mut().push(MockPtyCall::IsAlive {
            socket: self.socket.clone(),
        });
        Ok(self.alive_sockets.borrow().contains(&self.socket))
    }

    fn kill(&self) -> Result<(), PtyError> {
        self.calls.borrow_mut().push(MockPtyCall::Kill {
            socket: self.socket.clone(),
        });
        self.alive_sockets.borrow_mut().remove(&self.socket);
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
    fn kill_removes_alive_socket() {
        let mock = MockPtyBackend::new().with_alive_socket("/tmp/test.sock");
        let socket = PathBuf::from("/tmp/test.sock");
        let pty = mock.connect(&socket).unwrap();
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
}
```

**Step 2: Verify it compiles and tests pass**

Run: `cargo test -p komrade-pty`
Expected: all tests PASS

**Step 3: Commit**

```bash
git add komrade-pty/src/mock.rs
git commit -m "feat(pty): add MockPtyBackend and MockPty for testing"
```

---

### Task 4: Add `socket_path()` to `Session`

**Files:**
- Modify: `komrade-core/src/session/mod.rs`

**Step 1: Write failing test**

Add to the `#[cfg(test)] mod tests` block in `komrade-core/src/session/mod.rs`:

```rust
#[test]
fn test_session_socket_path() {
    let session = Session::builder()
        .path("/project/fix-bug")
        .branch("fix/api-bug")
        .build();

    let socket = session.socket_path();
    assert!(socket.to_string_lossy().contains(session.id.as_str()));
    assert!(socket.to_string_lossy().ends_with(".sock"));
    assert!(socket.to_string_lossy().contains("komrade"));
}
```

**Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-core session::tests::test_session_socket_path`
Expected: FAIL — method doesn't exist

**Step 3: Implement `socket_path()`**

Add to `impl Session` in `komrade-core/src/session/mod.rs` (after `is_stale()`):

```rust
/// Derive the dtach socket path for this session.
///
/// Uses `$XDG_RUNTIME_DIR/komrade/` if available, otherwise `/tmp/komrade-<user>/`.
pub fn socket_path(&self) -> PathBuf {
    let base = if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        PathBuf::from(runtime_dir).join("komrade")
    } else {
        let user = std::env::var("USER").unwrap_or_else(|_| "unknown".to_string());
        PathBuf::from(format!("/tmp/komrade-{user}"))
    };
    base.join(format!("{}.sock", self.id))
}
```

**Step 4: Run test to verify it passes**

Run: `cargo test -p komrade-core session::tests::test_session_socket_path`
Expected: PASS

**Step 5: Commit**

```bash
git add komrade-core/src/session/mod.rs
git commit -m "feat(session): add socket_path() for dtach socket derivation"
```

---

### Task 5: Add `PtyBackend` to `Context` trait and update `DefaultContext`/`TestContext`

**Files:**
- Modify: `komrade-core/Cargo.toml`
- Modify: `komrade-core/src/client/mod.rs`
- Modify: `komrade-core/src/prelude.rs`
- Modify: `komrade-core/tests/common/mod.rs`

**Step 1: Add dependencies**

In `komrade-core/Cargo.toml`, add under `[dependencies]`:
```toml
komrade-pty.workspace = true
```

Under `[dev-dependencies]`:
```toml
komrade-pty = { workspace = true, features = ["test-support"] }
```

**Step 2: Add `Pty` associated type to `Context` trait**

In `komrade-core/src/client/mod.rs`:

Add import:
```rust
use komrade_pty::{DtachBackend, PtyBackend};
```

Modify the `Context` trait (lines 43-53) to add:
```rust
pub trait Context {
    type Git: GitBackend;
    type Sessions: SessionStore;
    type Windows: Windows;
    type Pty: PtyBackend;

    fn config(&self) -> &Config;
    fn git(&self) -> Result<&Self::Git, GitUnavailable>;
    fn sessions(&self) -> &Self::Sessions;
    fn windows(&self) -> Option<&SessionWindows<Self::Windows>>;
    fn pty(&self) -> Option<&Self::Pty>;
    fn worktrees(&self) -> Result<WorktreeManager<'_, &Self::Git>, WorktreesUnavailable>;
}
```

**Step 3: Update `DefaultContext`**

Add `pty: Option<DtachBackend>` field to `DefaultContext` struct (line 69-74).

In `DefaultContext::new()` (line 77-91), add:
```rust
let pty = DtachBackend::new().ok();
```

In `impl Context for DefaultContext` (line 94-124), add:
```rust
type Pty = DtachBackend;

fn pty(&self) -> Option<&DtachBackend> {
    self.pty.as_ref()
}
```

**Step 4: Add `context()` accessor to `Client`**

In the `impl<C: Context> Client<C>` block (line 145), add:
```rust
/// Access the underlying context.
pub fn context(&self) -> &C {
    &self.context
}
```

**Step 5: Update `TestContext`**

In `komrade-core/tests/common/mod.rs`:

Add import:
```rust
use komrade_pty::MockPtyBackend;
```

Add `pty: Option<MockPtyBackend>` field to `TestContext` struct (line 83-88).

In `impl Context for TestContext` (line 90-120), add:
```rust
type Pty = MockPtyBackend;

fn pty(&self) -> Option<&MockPtyBackend> {
    self.pty.as_ref()
}
```

In `TestClientBuilder::build()` (line 214-235), add `pty: Some(MockPtyBackend::new())` to the `TestContext` initialization.

**Step 6: Update prelude**

In `komrade-core/src/prelude.rs`, add:
```rust
pub use komrade_pty::{Pty, PtyBackend, PtyError};
```

**Step 7: Verify all tests pass**

Run: `cargo test -p komrade-core`
Expected: all existing tests PASS (no behavioral changes)

**Step 8: Commit**

```bash
git add komrade-core/ Cargo.toml
git commit -m "feat(core): add PtyBackend associated type to Context trait"
```

---

### Task 6: Add `WindowPtyExt` extension trait

**Files:**
- Create: `komrade-core/src/window_pty.rs`
- Modify: `komrade-core/src/lib.rs` (add module)

**Step 1: Write failing test**

In `komrade-core/src/window_pty.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use komrade_pty::MockPtyBackend;
    use komrade_tmux::{MockCall, MockWindow, MockWindows, WindowId};
    use std::path::PathBuf;

    #[test]
    fn attach_pty_sends_attach_cmd_to_window() {
        let mock_backend = MockPtyBackend::new();
        let socket = PathBuf::from("/tmp/test.sock");
        let pty = mock_backend
            .spawn("echo hello", &socket, &PathBuf::from("/tmp"))
            .unwrap();

        let window = MockWindow::new(WindowId::new("@1").unwrap(), "test");
        window.attach_pty(&pty).unwrap();

        let calls = window.calls();
        let send_keys: Vec<_> = calls
            .iter()
            .filter_map(|c| match c {
                MockCall::SendKeys(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(send_keys.len(), 1);
        assert!(send_keys[0].contains("/tmp/test.sock"));
    }
}
```

**Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-core window_pty`
Expected: FAIL — module doesn't exist

**Step 3: Implement `WindowPtyExt`**

```rust
//! Extension trait bridging tmux Windows with PTY session handles.

use komrade_pty::{Pty, PtyError};
use komrade_tmux::{TmuxError, Window};

/// Extends [`Window`] with PTY attach capabilities.
pub trait WindowPtyExt {
    /// Send the PTY attach command to this window.
    fn attach_pty<P: Pty>(&self, pty: &P) -> Result<(), WindowPtyError>;
}

impl<W: Window> WindowPtyExt for W {
    fn attach_pty<P: Pty>(&self, pty: &P) -> Result<(), WindowPtyError> {
        let cmd = pty.attach_cmd();
        self.send_keys(&cmd)
            .map_err(WindowPtyError::SendKeysFailed)
    }
}

#[derive(thiserror::Error, Debug)]
pub enum WindowPtyError {
    #[error("Failed to send attach command to window: {0}")]
    SendKeysFailed(#[source] TmuxError),
}
```

**Step 4: Add module to lib.rs**

In `komrade-core/src/lib.rs`, add:
```rust
pub mod window_pty;
```

**Step 5: Run test to verify it passes**

Run: `cargo test -p komrade-core window_pty`
Expected: PASS

**Step 6: Commit**

```bash
git add komrade-core/src/window_pty.rs komrade-core/src/lib.rs
git commit -m "feat(core): add WindowPtyExt extension trait bridging Window and Pty"
```

---

### Task 7: Update `start_session` to spawn via PTY

**Files:**
- Modify: `komrade-core/src/client/start.rs`

**Step 1: Write failing integration test**

Create `komrade-core/tests/start_session_pty.rs`:

```rust
//! Tests for PTY integration in start_session.

mod common;

use common::TempRepo;
use komrade_core::StartSessionOpts;
use komrade_pty::MockPtyCall;

#[test]
fn start_spawns_via_pty_backend() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("add user auth", StartSessionOpts::default())
        .expect("Failed to start session");

    let pty = client.context().pty().expect("pty should be available");
    let calls = pty.calls();
    let spawn_calls: Vec<_> = calls
        .iter()
        .filter(|c| matches!(c, MockPtyCall::Spawn { .. }))
        .collect();
    assert_eq!(spawn_calls.len(), 1);

    if let MockPtyCall::Spawn { socket, cwd, .. } = &spawn_calls[0] {
        assert_eq!(*socket, result.session.socket_path());
        assert_eq!(*cwd, result.session.path);
    }
}

#[test]
fn start_opens_window_with_pty_attach() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("test window attach", StartSessionOpts::default())
        .expect("Failed to start session");

    assert!(result.opened);
}

#[test]
fn start_no_tmux_still_spawns_pty() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session(
            "headless session",
            StartSessionOpts::default().open(false),
        )
        .expect("Failed to start session");

    assert!(!result.opened);

    // PTY spawn should still have happened
    let pty = client.context().pty().expect("pty should be available");
    let spawn_calls: Vec<_> = pty
        .calls()
        .iter()
        .filter(|c| matches!(c, MockPtyCall::Spawn { .. }))
        .cloned()
        .collect();
    assert_eq!(spawn_calls.len(), 1);
}
```

**Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-core start_session_pty`
Expected: FAIL — no PTY spawn happens

**Step 3: Update `start_session`**

In `komrade-core/src/client/start.rs`:

Add import:
```rust
use crate::window_pty::WindowPtyExt;
```

Add `SpawnFailed` variant to `StartSessionError`:
```rust
#[error("Failed to spawn process")]
SpawnFailed,
```

After saving the session (after line 96), add PTY spawn:
```rust
// Spawn process via PTY backend
let pty_handle = if let Some(pty_backend) = ctx.pty() {
    let cmd = build_spawn_command(ctx);
    let handle = pty_backend
        .spawn(&cmd, &session.socket_path(), &session.path)
        .or_raise(|| StartSessionError::SpawnFailed)?;
    Some(handle)
} else {
    None
};
```

Update the window opening to use PTY attach when available. Replace the `try_open_window` call (line 99) with:
```rust
let opened = if opts.open {
    try_open_window(ctx, &session, pty_handle.as_ref())
} else {
    false
};
```

Replace the `try_open_window` function with:
```rust
fn try_open_window<C: Context>(
    ctx: &C,
    session: &Session,
    pty_handle: Option<&<C::Pty as PtyBackend>::Pty>,
) -> bool {
    let Some(sw) = ctx.windows() else {
        return false;
    };
    match sw.find_or_create_for_session(session) {
        Ok((window, created)) => {
            // If PTY is active, send attach command to window
            if let Some(pty) = pty_handle {
                if let Err(e) = window.attach_pty(pty) {
                    tracing::debug!(
                        session_id = %session.id,
                        error = %e,
                        "Failed to attach PTY to window"
                    );
                }
            }
            if !created {
                let _ = window.select();
            }
            true
        }
        Err(e) => {
            tracing::debug!(
                session_id = %session.id,
                error = %e,
                "Failed to open window for session"
            );
            false
        }
    }
}
```

Add the helper to build the spawn command:
```rust
fn build_spawn_command<C: Context>(ctx: &C) -> String {
    let on_create = &ctx.config().tmux.on_create;
    if on_create.is_empty() {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
    } else {
        on_create.join(" && ")
    }
}
```

Add import at top of file:
```rust
use komrade_pty::PtyBackend;
```

**Step 4: Run tests**

Run: `cargo test -p komrade-core`
Expected: all tests PASS

**Step 5: Commit**

```bash
git add komrade-core/
git commit -m "feat(start): spawn process via PTY backend on session start"
```

---

### Task 8: Update `open_session` to attach via PTY

**Files:**
- Modify: `komrade-core/src/client/open.rs`

**Step 1: Write failing test**

Create `komrade-core/tests/open_session_pty.rs`:

```rust
//! Tests for PTY integration in open_session.

mod common;

use common::TempRepo;
use komrade_core::client::{OpenSessionAction, OpenSessionOpts};
use komrade_core::StartSessionOpts;

#[test]
fn open_attaches_pty_to_window() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("test pty open", StartSessionOpts::default())
        .unwrap();

    let open_result = client
        .open_session(start_result.session.short_id(), OpenSessionOpts::default())
        .unwrap();

    // Window already exists from start, so we switch to it
    assert_eq!(open_result.action, OpenSessionAction::Switched);
}

#[test]
fn open_without_tmux_returns_attached() {
    let repo = TempRepo::new();
    let client = repo.client().no_windows().build();

    let start_result = client
        .start_session(
            "test headless",
            StartSessionOpts::default().open(false),
        )
        .unwrap();

    let open_result = client
        .open_session(start_result.session.short_id(), OpenSessionOpts::default())
        .unwrap();

    assert_eq!(open_result.action, OpenSessionAction::Attached);
}
```

Note: This requires adding `no_windows()` to `TestClientBuilder`. In `komrade-core/tests/common/mod.rs`, add to `TestClientBuilder`:

```rust
pub fn no_windows(mut self) -> Self {
    self.no_windows = true;
    self
}
```

And update the struct and build accordingly (set `windows: None` when `no_windows` is true).

**Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-core open_session_pty`
Expected: FAIL

**Step 3: Update `open_session`**

In `komrade-core/src/client/open.rs`:

Add imports:
```rust
use crate::window_pty::WindowPtyExt;
use komrade_pty::PtyBackend;
```

Add `Attached` variant to `OpenSessionAction`:
```rust
pub enum OpenSessionAction {
    Switched,
    Created,
    Attached,
}
```

Add `AttachFailed` variant to `OpenSessionError`:
```rust
#[error("Failed to attach to PTY session")]
AttachFailed,
```

Replace the `open_session` function body (lines 38-83) with:
```rust
pub(in crate::client) fn open_session<C: Context>(
    ctx: &C,
    query: &str,
    _opts: OpenSessionOpts,
) -> Result<OpenSessionOutput, OpenSessionError> {
    // Find session
    let session = match ctx.sessions().find_one(query) {
        Ok(s) => s,
        Err(e) => match e.as_error() {
            RegistryError::NotFound(q) => bail!(OpenSessionError::NotFound(q.clone())),
            RegistryError::Ambiguous(q, sessions) => {
                bail!(OpenSessionError::Ambiguous(q.clone(), sessions.clone()))
            }
            _ => bail!(OpenSessionError::NotFound(query.to_string())),
        },
    };

    // Check if stale
    if session.is_stale() {
        bail!(OpenSessionError::Stale(session));
    }

    // Connect to PTY if available
    let pty_handle = ctx
        .pty()
        .and_then(|backend| backend.connect(&session.socket_path()).ok());

    // Try tmux first
    if let Some(windows) = ctx.windows() {
        let (window, created) = windows
            .find_or_create_for_session(&session)
            .or_raise(|| OpenSessionError::CreateWindowFailed)?;

        // Attach PTY to window if available
        if let Some(ref pty) = pty_handle {
            if let Err(e) = window.attach_pty(pty) {
                tracing::debug!(
                    session_id = %session.id,
                    error = %e,
                    "Failed to attach PTY to window"
                );
            }
        }

        if !created {
            window
                .select()
                .or_raise(|| OpenSessionError::SelectWindowFailed)?;
        }

        let action = if created {
            OpenSessionAction::Created
        } else {
            OpenSessionAction::Switched
        };

        return Ok(OpenSessionOutput { session, action });
    }

    // No tmux — if PTY available, signal direct attach
    if pty_handle.is_some() {
        return Ok(OpenSessionOutput {
            session,
            action: OpenSessionAction::Attached,
        });
    }

    bail!(OpenSessionError::WindowsUnavailable)
}
```

**Step 4: Run tests**

Run: `cargo test -p komrade-core`
Expected: all tests PASS

**Step 5: Commit**

```bash
git add komrade-core/
git commit -m "feat(open): attach to PTY session via extension trait when opening"
```

---

### Task 9: Update `remove_session` to kill PTY process

**Files:**
- Modify: `komrade-core/src/client/remove.rs`

**Step 1: Write failing test**

Create `komrade-core/tests/remove_session_pty.rs`:

```rust
//! Tests for PTY integration in remove_session.

mod common;

use common::TempRepo;
use komrade_core::prelude::*;
use komrade_pty::MockPtyCall;

#[test]
fn rm_kills_pty_process() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let start_result = client
        .start_session("test pty rm", StartSessionOpts::default())
        .unwrap();

    client
        .remove_session(
            start_result.session.short_id(),
            RemoveSessionOpts::default().force(true),
        )
        .unwrap();

    let pty = client.context().pty().expect("pty should be available");
    let kill_calls: Vec<_> = pty
        .calls()
        .iter()
        .filter(|c| matches!(c, MockPtyCall::Kill { .. }))
        .cloned()
        .collect();
    assert_eq!(kill_calls.len(), 1);
}
```

**Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-core remove_session_pty`
Expected: FAIL — no kill call

**Step 3: Update `remove_session`**

In `komrade-core/src/client/remove.rs`, after the confirmation block (after line 119) and before the worktree status check (line 122), add:

```rust
// Kill PTY process if backend available
if let Some(pty_backend) = ctx.pty() {
    let socket = session.socket_path();
    if let Ok(pty) = pty_backend.connect(&socket) {
        if let Err(e) = pty.kill() {
            tracing::debug!(
                session_id = %session.id,
                error = %e,
                "Failed to kill PTY process"
            );
        }
    }
}
```

Add import at top:
```rust
use komrade_pty::PtyBackend;
```

**Step 4: Run tests**

Run: `cargo test -p komrade-core`
Expected: all tests PASS

**Step 5: Commit**

```bash
git add komrade-core/
git commit -m "feat(rm): kill PTY process when removing sessions"
```

---

### Task 10: Update `prune_sessions` to clean up PTY sockets

**Files:**
- Modify: `komrade-core/src/client/prune.rs`

**Step 1: Add PTY cleanup to prune loop**

In `komrade-core/src/client/prune.rs`, in the `for session in &stale` loop (line 73), add before the `sessions.remove()` call:

```rust
// Kill PTY process if still running
if let Some(pty_backend) = context.pty() {
    let socket = session.socket_path();
    if let Ok(pty) = pty_backend.connect(&socket) {
        if let Err(e) = pty.kill() {
            tracing::debug!(
                session_id = %session.id,
                error = %e,
                "Failed to kill PTY process during prune"
            );
        }
    }
}
```

Add import at top:
```rust
use komrade_pty::PtyBackend;
```

**Step 2: Run all tests**

Run: `cargo test`
Expected: all tests PASS

**Step 3: Commit**

```bash
git add komrade-core/src/client/prune.rs
git commit -m "feat(prune): clean up PTY sockets when pruning stale sessions"
```

---

### Task 11: Update CLI for PTY output and direct attach

**Files:**
- Modify: `komrade-cli/src/cmd/start.rs`
- Modify: `komrade-cli/src/cmd/open.rs`

**Step 1: Update start output**

In `komrade-cli/src/cmd/start.rs`, update the println block (lines 56-61) to show socket info:

```rust
println!("Created session at: {}", output.session.path.display());
println!("Session ID: {}", output.session.short_id());
println!("Socket: {}", output.session.socket_path().display());

if output.opened {
    println!("Tmux window opened");
}
```

**Step 2: Update open to handle `Attached` action**

In `komrade-cli/src/cmd/open.rs`, add the `Attached` arm to the match (after line 82):

```rust
OpenSessionAction::Attached => {
    // Direct attach — exec into dtach
    use std::os::unix::process::CommandExt;
    let socket = session.socket_path();
    let err = std::process::Command::new("dtach")
        .args(["-a", &socket.display().to_string()])
        .exec();
    // exec only returns on error
    bail!(CmdError::failed(format!("Failed to attach: {err}")));
}
```

**Step 3: Verify it compiles**

Run: `cargo build -p komrade-cli`
Expected: compiles

**Step 4: Commit**

```bash
git add komrade-cli/
git commit -m "feat(cli): update start/open output for PTY support"
```

---

### Task 12: Final verification and docs

**Step 1: Run full test suite**

Run: `cargo test`
Expected: all tests PASS

**Step 2: Run clippy**

Run: `cargo clippy`
Expected: no new warnings from our changes

**Step 3: Run fmt**

Run: `cargo fmt`

**Step 4: Update CLAUDE.md**

In `CLAUDE.md`, update the architecture section. Change "Four-crate workspace" and add:
```
- **komrade-pty** — PTY backend abstraction: `PtyBackend` trait (factory), `Pty` trait (session handle), `DtachBackend`/`DtachPty` (dtach), mocks for testing.
```

**Step 5: Commit**

```bash
git add .
git commit -m "docs: update architecture docs for komrade-pty"
```
