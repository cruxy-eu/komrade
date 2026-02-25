# PTY/Detach Support Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Add a PtyBackend that manages processes via dtach sockets, making every session detachable and tmux an optional viewer layer.

**Architecture:** New `komrade-pty` crate with `PtyBackend` trait + `DtachBackend` implementation. `Context` gains `type Pty: PtyBackend`. Session model gains `socket: PathBuf`. Start spawns via dtach, open attaches via dtach (optionally through tmux), rm kills the dtach process.

**Tech Stack:** Rust, dtach (external binary), unix sockets, `which` crate for binary discovery.

---

### Task 1: Create `komrade-pty` crate with `PtyBackend` trait and `PtyError`

**Files:**
- Create: `komrade-pty/Cargo.toml`
- Create: `komrade-pty/src/lib.rs`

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
```

**Step 2: Create `komrade-pty/src/lib.rs` with trait and error**

```rust
mod dtach;

#[cfg(any(test, feature = "test-support"))]
mod mock;
#[cfg(any(test, feature = "test-support"))]
pub use mock::MockPtyBackend;

pub use dtach::DtachBackend;

use std::fmt::Debug;
use std::path::Path;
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
        socket: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Socket not found: {}", socket.display())]
    SocketNotFound { socket: std::path::PathBuf },
    #[error("Process is dead (socket exists but not connectable): {}", socket.display())]
    ProcessDead { socket: std::path::PathBuf },
    #[error("Failed to kill process: {source}")]
    KillFailed {
        #[source]
        source: std::io::Error,
    },
}

/// Backend for managing detached processes via PTY sockets.
pub trait PtyBackend: Debug + Send + Sync {
    /// Spawn a command in a detached PTY bound to a unix socket.
    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<(), PtyError>;

    /// Attach the current terminal to a running PTY session.
    fn attach(&self, socket: &Path) -> Result<(), PtyError>;

    /// Check if a PTY session is still alive (socket connectable).
    fn is_alive(&self, socket: &Path) -> Result<bool, PtyError>;

    /// Kill the process running in the PTY session and clean up the socket.
    fn kill(&self, socket: &Path) -> Result<(), PtyError>;
}
```

**Step 3: Add `komrade-pty` to workspace in root `Cargo.toml`**

In `Cargo.toml` (workspace root), add `"komrade-pty"` to the `members` array and add `komrade-pty = { path = "komrade-pty" }` to `[workspace.dependencies]`.

**Step 4: Verify it compiles**

Run: `cargo build -p komrade-pty`
Expected: compile error because `dtach` and `mock` modules don't exist yet — that's fine, we'll create them in next tasks.

**Step 5: Commit**

```bash
git add komrade-pty/ Cargo.toml
git commit -m "feat(pty): add komrade-pty crate with PtyBackend trait and PtyError"
```

---

### Task 2: Implement `DtachBackend`

**Files:**
- Create: `komrade-pty/src/dtach.rs`

**Step 1: Write tests for `DtachBackend::new()`**

Add to bottom of `komrade-pty/src/dtach.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_succeeds_when_dtach_available() {
        // This test only passes if dtach is installed
        // Skip if not available
        if std::process::Command::new("dtach").arg("--help").output().is_err() {
            return;
        }
        let backend = DtachBackend::new();
        assert!(backend.is_ok());
    }
}
```

**Step 2: Implement `DtachBackend`**

```rust
use crate::{PtyBackend, PtyError};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;

/// PTY backend using dtach for session management.
#[derive(Debug)]
pub struct DtachBackend {
    dtach_path: PathBuf,
}

impl DtachBackend {
    /// Create a new DtachBackend, locating the dtach binary on PATH.
    pub fn new() -> Result<Self, PtyError> {
        let dtach_path = which::which("dtach").map_err(|_| PtyError::DtachNotFound)?;
        Ok(Self { dtach_path })
    }
}

impl PtyBackend for DtachBackend {
    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<(), PtyError> {
        // Ensure parent directory exists
        if let Some(parent) = socket.parent() {
            std::fs::create_dir_all(parent).map_err(|source| PtyError::SpawnFailed {
                cmd: cmd.to_string(),
                source,
            })?;
        }

        // dtach -n <socket> <shell> -c <cmd>
        // -n = create new session, don't attach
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

        Ok(())
    }

    fn attach(&self, socket: &Path) -> Result<(), PtyError> {
        if !socket.exists() {
            return Err(PtyError::SocketNotFound {
                socket: socket.to_path_buf(),
            });
        }

        // dtach -a <socket>
        let status = Command::new(&self.dtach_path)
            .args(["-a", &socket.display().to_string()])
            .status()
            .map_err(|source| PtyError::AttachFailed {
                socket: socket.to_path_buf(),
                source,
            })?;

        if !status.success() {
            return Err(PtyError::AttachFailed {
                socket: socket.to_path_buf(),
                source: std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("dtach exited with status {status}"),
                ),
            });
        }

        Ok(())
    }

    fn is_alive(&self, socket: &Path) -> Result<bool, PtyError> {
        if !socket.exists() {
            return Ok(false);
        }
        // Try to connect to the socket to check if the process is alive
        match UnixStream::connect(socket) {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }

    fn kill(&self, socket: &Path) -> Result<(), PtyError> {
        if !socket.exists() {
            return Ok(());
        }
        // Remove the socket file — dtach process will exit when socket is gone
        std::fs::remove_file(socket).map_err(|source| PtyError::KillFailed { source })?;
        Ok(())
    }
}
```

**Step 3: Add `which` dependency to `komrade-pty/Cargo.toml`**

Add under `[dependencies]`:
```toml
which = "7"
```

And add to workspace root `Cargo.toml` under `[workspace.dependencies]`:
```toml
which = "7"
```

**Step 4: Verify it compiles**

Run: `cargo build -p komrade-pty`
Expected: compiles (mock module still missing, but it's behind feature flag that isn't active for `cargo build`)

**Step 5: Run tests**

Run: `cargo test -p komrade-pty`
Expected: PASS (test skips if dtach not installed)

**Step 6: Commit**

```bash
git add komrade-pty/ Cargo.toml
git commit -m "feat(pty): implement DtachBackend shelling out to dtach"
```

---

### Task 3: Implement `MockPtyBackend`

**Files:**
- Create: `komrade-pty/src/mock.rs`

**Step 1: Implement `MockPtyBackend`**

Follow the same pattern as `komrade-git/src/mock.rs` — use `RefCell` to record calls:

```rust
use crate::{PtyBackend, PtyError};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Recorded call to MockPtyBackend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MockPtyCall {
    Spawn {
        cmd: String,
        socket: PathBuf,
        cwd: PathBuf,
    },
    Attach {
        socket: PathBuf,
    },
    IsAlive {
        socket: PathBuf,
    },
    Kill {
        socket: PathBuf,
    },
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

    /// Mark a socket as alive (is_alive will return true).
    pub fn with_alive_socket(self, socket: impl Into<PathBuf>) -> Self {
        self.alive_sockets.borrow_mut().insert(socket.into());
        self
    }

    /// Configure spawn to fail for a given socket path.
    pub fn with_spawn_error(self, socket: impl Into<PathBuf>) -> Self {
        self.spawn_errors.borrow_mut().insert(socket.into());
        self
    }

    /// Get all recorded calls.
    pub fn calls(&self) -> Vec<MockPtyCall> {
        self.calls.borrow().clone()
    }
}

impl PtyBackend for MockPtyBackend {
    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<(), PtyError> {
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
        self.alive_sockets
            .borrow_mut()
            .insert(socket.to_path_buf());
        Ok(())
    }

    fn attach(&self, socket: &Path) -> Result<(), PtyError> {
        self.calls.borrow_mut().push(MockPtyCall::Attach {
            socket: socket.to_path_buf(),
        });
        if !self.alive_sockets.borrow().contains(socket) {
            return Err(PtyError::SocketNotFound {
                socket: socket.to_path_buf(),
            });
        }
        Ok(())
    }

    fn is_alive(&self, socket: &Path) -> Result<bool, PtyError> {
        self.calls.borrow_mut().push(MockPtyCall::IsAlive {
            socket: socket.to_path_buf(),
        });
        Ok(self.alive_sockets.borrow().contains(socket))
    }

    fn kill(&self, socket: &Path) -> Result<(), PtyError> {
        self.calls.borrow_mut().push(MockPtyCall::Kill {
            socket: socket.to_path_buf(),
        });
        self.alive_sockets.borrow_mut().remove(socket);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_records_call_and_marks_alive() {
        let mock = MockPtyBackend::new();
        let socket = PathBuf::from("/tmp/test.sock");
        mock.spawn("echo hello", &socket, Path::new("/tmp"))
            .unwrap();

        assert!(mock.is_alive(&socket).unwrap());
        assert_eq!(mock.calls().len(), 2); // spawn + is_alive
    }

    #[test]
    fn kill_removes_alive_socket() {
        let mock = MockPtyBackend::new().with_alive_socket("/tmp/test.sock");
        let socket = PathBuf::from("/tmp/test.sock");

        assert!(mock.is_alive(&socket).unwrap());
        mock.kill(&socket).unwrap();
        assert!(!mock.is_alive(&socket).unwrap());
    }
}
```

**Step 2: Verify it compiles and tests pass**

Run: `cargo test -p komrade-pty`
Expected: all tests PASS

**Step 3: Commit**

```bash
git add komrade-pty/src/mock.rs
git commit -m "feat(pty): add MockPtyBackend for testing"
```

---

### Task 4: Add socket path helper and `socket` field to `Session`

**Files:**
- Modify: `komrade-core/src/session/mod.rs`

**Step 1: Write failing test for socket path derivation**

Add to `komrade-core/src/session/mod.rs` in the `#[cfg(test)] mod tests` block:

```rust
#[test]
fn test_session_socket_path() {
    let session = Session::builder()
        .path("/project/fix-bug")
        .branch("fix/api-bug")
        .build();

    let socket = session.socket_path();
    // Should contain session ID and end with .sock
    assert!(socket.to_string_lossy().contains(session.id.as_str()));
    assert!(socket.to_string_lossy().ends_with(".sock"));
    // Should be under a komrade directory
    assert!(socket.to_string_lossy().contains("komrade"));
}
```

**Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-core session::tests::test_session_socket_path`
Expected: FAIL — `socket_path()` method doesn't exist

**Step 3: Implement socket path derivation**

Add to `Session` impl in `komrade-core/src/session/mod.rs`:

```rust
/// Derive the dtach socket path for this session.
///
/// Uses `$XDG_RUNTIME_DIR/komrade/` if available, otherwise `/tmp/komrade-<uid>/`.
pub fn socket_path(&self) -> PathBuf {
    let base = if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
        PathBuf::from(runtime_dir).join("komrade")
    } else {
        PathBuf::from(format!("/tmp/komrade-{}", unsafe { libc::getuid() }))
    };
    base.join(format!("{}.sock", self.id))
}
```

Wait — we shouldn't depend on `libc` for just `getuid()`. Use `nix` or just use a simpler fallback. Actually, let's use `std::env::var("USER")` as fallback:

```rust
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

### Task 5: Add `PtyBackend` to `Context` trait

**Files:**
- Modify: `komrade-core/src/client/mod.rs`
- Modify: `komrade-core/Cargo.toml`
- Modify: `komrade-core/src/prelude.rs`
- Modify: `komrade-core/tests/common/mod.rs` (TestContext)

**Step 1: Add `komrade-pty` dependency to `komrade-core/Cargo.toml`**

Under `[dependencies]`, add:
```toml
komrade-pty.workspace = true
```

Under `[dev-dependencies]`, add:
```toml
komrade-pty = { workspace = true, features = ["test-support"] }
```

**Step 2: Add `Pty` associated type to `Context` trait**

In `komrade-core/src/client/mod.rs`:

Add import at top:
```rust
use komrade_pty::PtyBackend;
```

Add to the `Context` trait:
```rust
type Pty: PtyBackend;
fn pty(&self) -> Option<&Self::Pty>;
```

**Step 3: Update `DefaultContext`**

Add `pty` field and implement the new method. Since dtach may not be installed, `pty` is `Option<DtachBackend>`:

```rust
use komrade_pty::DtachBackend;
```

Add to `DefaultContext` struct:
```rust
pty: Option<DtachBackend>,
```

In `DefaultContext::new()`, add:
```rust
let pty = DtachBackend::new().ok();
```

In `impl Context for DefaultContext`, add:
```rust
type Pty = DtachBackend;

fn pty(&self) -> Option<&DtachBackend> {
    self.pty.as_ref()
}
```

**Step 4: Update `TestContext` in `komrade-core/tests/common/mod.rs`**

Add import:
```rust
use komrade_pty::MockPtyBackend;
```

Add to `TestContext` struct:
```rust
pub pty: Option<MockPtyBackend>,
```

In `impl Context for TestContext`, add:
```rust
type Pty = MockPtyBackend;

fn pty(&self) -> Option<&MockPtyBackend> {
    self.pty.as_ref()
}
```

In `TestClientBuilder::build()`, add `pty: Some(MockPtyBackend::new())` to the `TestContext` initialization.

**Step 5: Update prelude**

In `komrade-core/src/prelude.rs`, add:
```rust
pub use komrade_pty::PtyBackend;
```

**Step 6: Verify it compiles and all tests pass**

Run: `cargo test -p komrade-core`
Expected: all existing tests PASS (no behavioral changes yet)

**Step 7: Commit**

```bash
git add komrade-core/ komrade-pty/
git commit -m "feat(core): add PtyBackend associated type to Context trait"
```

---

### Task 6: Update `start_session` to spawn via dtach

**Files:**
- Modify: `komrade-core/src/client/start.rs`
- Modify: `komrade-core/src/window.rs` (change how tmux windows attach)

**Step 1: Write failing test for dtach spawn on start**

Create new integration test file `komrade-core/tests/start_session_pty.rs`:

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

    // Verify PTY spawn was called
    let pty = client.context().pty().expect("pty should be available");
    let calls = pty.calls();
    let spawn_calls: Vec<_> = calls
        .iter()
        .filter(|c| matches!(c, MockPtyCall::Spawn { .. }))
        .collect();
    assert_eq!(spawn_calls.len(), 1, "Should have spawned exactly one PTY session");

    // Socket path should match session
    if let MockPtyCall::Spawn { socket, cwd, .. } = &spawn_calls[0] {
        assert_eq!(*socket, result.session.socket_path());
        assert_eq!(*cwd, result.session.path);
    }
}
```

Note: This test requires exposing `context()` on `Client`. Add a `pub fn context(&self) -> &C` method to `Client<C>` in `komrade-core/src/client/mod.rs`:

```rust
/// Access the underlying context (primarily for testing).
pub fn context(&self) -> &C {
    &self.context
}
```

**Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-core start_session_pty`
Expected: FAIL — no PTY spawn happens yet

**Step 3: Update `start_session` to spawn via PTY**

In `komrade-core/src/client/start.rs`, after saving the session (line ~96) and before opening the window:

```rust
// Spawn process via PTY backend
if let Some(pty) = ctx.pty() {
    let cmd = build_spawn_command(ctx);
    pty.spawn(&cmd, &session.socket_path(), &session.path)
        .or_raise(|| StartSessionError::SpawnFailed)?;
}
```

Add `SpawnFailed` variant to `StartSessionError`:
```rust
#[error("Failed to spawn process")]
SpawnFailed,
```

Add helper to build the spawn command from `on_create` config:
```rust
fn build_spawn_command<C: Context>(ctx: &C) -> String {
    let on_create = &ctx.config().tmux.on_create;
    if on_create.is_empty() {
        // Default to user's shell
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
    } else {
        on_create.join(" && ")
    }
}
```

**Step 4: Update `SessionWindows::create_for_session` for dtach attach**

In `komrade-core/src/window.rs`, modify `create_for_session` so that when a PTY socket exists, the tmux window runs `dtach -a <socket>` instead of executing `on_create` commands directly.

Actually — `SessionWindows` doesn't have access to the PTY backend. The better approach is to change how the tmux window is created in `start.rs`. Instead of `sw.find_or_create_for_session(session)`, we pass the dtach attach command.

Add a new method to `SessionWindows`:

```rust
/// Create a tmux window that attaches to a dtach socket.
pub fn create_for_session_with_attach(
    &self,
    session: &Session,
    attach_cmd: &str,
) -> Result<W::Window, TmuxError> {
    let name = self.get_name_source(session);
    let window = self.windows.create_new(&name, &session.path)?;

    if let Err(e) = window.set_option(TMUX_SESSION_ID_KEY, session.id.as_str()) {
        tracing::debug!(
            session_id = %session.id,
            error = %e,
            "Failed to set tmux window option"
        );
    }

    // Send the attach command instead of on_create commands
    if let Err(e) = window.send_keys(attach_cmd) {
        tracing::debug!(
            session_id = %session.id,
            command = %attach_cmd,
            error = %e,
            "Failed to send attach command"
        );
    }

    Ok(window)
}
```

Then update `try_open_window` in `start.rs` to use this when PTY is available:

```rust
fn try_open_window<C: Context>(ctx: &C, session: &Session) -> bool {
    let Some(sw) = ctx.windows() else {
        return false;
    };

    // If PTY is available, create window with dtach attach command
    let result = if ctx.pty().is_some() {
        let attach_cmd = format!("dtach -a {}", session.socket_path().display());
        sw.create_for_session_with_attach(session, &attach_cmd)
            .map(|w| (w, true))
    } else {
        sw.find_or_create_for_session(session)
    };

    match result {
        Ok((window, created)) => {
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

**Step 5: Run tests**

Run: `cargo test -p komrade-core`
Expected: all tests PASS

**Step 6: Commit**

```bash
git add komrade-core/
git commit -m "feat(start): spawn process via PTY backend on session start"
```

---

### Task 7: Update `open_session` to attach via dtach

**Files:**
- Modify: `komrade-core/src/client/open.rs`

**Step 1: Write failing test**

Add to `komrade-core/tests/open_session.rs` (or create `komrade-core/tests/open_session_pty.rs`):

```rust
#[test]
fn open_creates_tmux_window_with_dtach_attach() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    // Start a session first
    let start_result = client
        .start_session("test pty open", StartSessionOpts::default())
        .unwrap();

    // Open it
    let open_result = client
        .open_session(start_result.session.short_id(), OpenSessionOpts::default())
        .unwrap();

    assert_eq!(open_result.action, OpenSessionAction::Switched);
}
```

**Step 2: Update `open_session` logic**

In `komrade-core/src/client/open.rs`, the current code requires `ctx.windows()` to be available and errors with `WindowsUnavailable` if not. With PTY support:

- If tmux is available: create/find tmux window with dtach attach
- If tmux is NOT available but PTY is: attach directly (but this blocks — the CLI should handle this differently)

For now, update the tmux path to use dtach attach:

```rust
pub(in crate::client) fn open_session<C: Context>(
    ctx: &C,
    query: &str,
    _opts: OpenSessionOpts,
) -> Result<OpenSessionOutput, OpenSessionError> {
    // Find session (unchanged)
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

    // Try tmux first
    if let Some(windows) = ctx.windows() {
        let (window, created) = if ctx.pty().is_some() {
            // PTY mode: create tmux window with dtach attach
            let attach_cmd = format!("dtach -a {}", session.socket_path().display());
            match windows.find_by_session(session.id.as_str())? {
                Some(w) => (w, false),
                None => {
                    let w = windows
                        .create_for_session_with_attach(&session, &attach_cmd)
                        .or_raise(|| OpenSessionError::CreateWindowFailed)?;
                    (w, true)
                }
            }
        } else {
            windows
                .find_or_create_for_session(&session)
                .or_raise(|| OpenSessionError::CreateWindowFailed)?
        };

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

    // No tmux — return info for CLI to handle direct attach
    if ctx.pty().is_some() {
        return Ok(OpenSessionOutput {
            session,
            action: OpenSessionAction::Attached,
        });
    }

    bail!(OpenSessionError::WindowsUnavailable)
}
```

Add `Attached` variant to `OpenSessionAction`:
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenSessionAction {
    Switched,
    Created,
    Attached, // Direct PTY attach (no tmux)
}
```

**Step 3: Run tests**

Run: `cargo test -p komrade-core`
Expected: PASS

**Step 4: Commit**

```bash
git add komrade-core/
git commit -m "feat(open): attach to dtach socket when opening sessions"
```

---

### Task 8: Update `remove_session` to kill dtach process

**Files:**
- Modify: `komrade-core/src/client/remove.rs`

**Step 1: Write failing test**

Add to `komrade-core/tests/remove_session.rs` or create `komrade-core/tests/remove_session_pty.rs`:

```rust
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

    // Verify PTY kill was called
    let pty = client.context().pty().expect("pty should be available");
    let calls = pty.calls();
    let kill_calls: Vec<_> = calls
        .iter()
        .filter(|c| matches!(c, MockPtyCall::Kill { .. }))
        .collect();
    assert_eq!(kill_calls.len(), 1);
}
```

**Step 2: Update `remove_session`**

In `komrade-core/src/client/remove.rs`, add PTY cleanup before worktree removal (after confirmation, before git checks):

```rust
// Kill PTY process if backend available
if let Some(pty) = ctx.pty() {
    let socket = session.socket_path();
    if let Err(e) = pty.kill(&socket) {
        tracing::debug!(
            session_id = %session.id,
            error = %e,
            "Failed to kill PTY process"
        );
    }
}
```

**Step 3: Run tests**

Run: `cargo test -p komrade-core`
Expected: PASS

**Step 4: Commit**

```bash
git add komrade-core/
git commit -m "feat(rm): kill dtach process when removing sessions"
```

---

### Task 9: Update CLI commands for PTY output

**Files:**
- Modify: `komrade-cli/src/cmd/start.rs`
- Modify: `komrade-cli/src/cmd/open.rs`
- Modify: `komrade-cli/Cargo.toml`

**Step 1: Update CLI start output**

In `komrade-cli/src/cmd/start.rs`, update the output to show socket info:

```rust
println!("Created session at: {}", output.session.path.display());
println!("Session ID: {}", output.session.short_id());
println!("Socket: {}", output.session.socket_path().display());

if output.opened {
    println!("Tmux window opened");
}
```

**Step 2: Update CLI open to handle `Attached` action**

In `komrade-cli/src/cmd/open.rs`, add handling for the `Attached` action:

```rust
OpenSessionAction::Attached => {
    // Direct attach — CLI needs to exec dtach
    println!(
        "Attaching to session {} ({})",
        session.short_id(),
        session.dir_name().unwrap_or("-")
    );
    // TODO: exec dtach -a <socket> to replace current process
}
```

For the direct attach case (no tmux), the CLI should ideally `exec` into `dtach -a`. This can be done with:

```rust
use std::os::unix::process::CommandExt;

// This replaces the current process
let err = std::process::Command::new("dtach")
    .args(["-a", &session.socket_path().display().to_string()])
    .exec();
// exec() only returns on error
bail!(CmdError::failed(format!("Failed to attach: {err}")));
```

**Step 3: Add `komrade-pty` dependency to `komrade-cli/Cargo.toml`** (if needed for socket_path — actually `socket_path()` is on `Session` in komrade-core, so no new dep needed in CLI).

**Step 4: Verify it compiles**

Run: `cargo build -p komrade-cli`
Expected: compiles

**Step 5: Commit**

```bash
git add komrade-cli/
git commit -m "feat(cli): update start and open output for PTY support"
```

---

### Task 10: Update `prune_sessions` to clean up dead sockets

**Files:**
- Modify: `komrade-core/src/client/prune.rs`

**Step 1: Add PTY cleanup to prune loop**

In the prune loop where stale sessions are removed, add socket cleanup:

```rust
for session in &stale {
    // Kill PTY process if still running
    if let Some(pty) = context.pty() {
        let socket = session.socket_path();
        if let Err(e) = pty.kill(&socket) {
            tracing::debug!(
                session_id = %session.id,
                error = %e,
                "Failed to kill PTY process during prune"
            );
        }
    }

    sessions
        .remove(&session.id)
        .or_raise(|| PruneSessionsError::PruneFailed)?;

    // Kill window if it exists (existing code)
    if let Some(sw) = context.windows()
        && let Ok(Some(window)) = sw.find_by_session(session.id.as_str())
        && let Err(e) = window.kill()
    {
        tracing::debug!(session_id = %session.id, error = %e, "Failed to kill window");
    }
}
```

**Step 2: Run all tests**

Run: `cargo test`
Expected: all tests PASS

**Step 3: Commit**

```bash
git add komrade-core/
git commit -m "feat(prune): clean up dtach sockets when pruning stale sessions"
```

---

### Task 11: Run full test suite and clippy

**Step 1: Run all tests**

Run: `cargo test`
Expected: all tests PASS

**Step 2: Run clippy**

Run: `cargo clippy`
Expected: no new warnings from our changes

**Step 3: Run fmt**

Run: `cargo fmt`

**Step 4: Fix any issues found**

**Step 5: Commit if any fixes needed**

```bash
git add -A
git commit -m "fix: address clippy warnings and formatting"
```

---

### Task 12: Update CLAUDE.md and documentation

**Files:**
- Modify: `CLAUDE.md`

**Step 1: Add `komrade-pty` to architecture section**

In `CLAUDE.md`, update the architecture section to mention the new crate:

Under "Four-crate workspace" (which is now five+), add:
```
- **komrade-pty** — PTY backend abstraction: `PtyBackend` trait, `DtachBackend` (dtach), `MockPtyBackend` (testing).
```

**Step 2: Commit**

```bash
git add CLAUDE.md
git commit -m "docs: add komrade-pty to architecture docs"
```
