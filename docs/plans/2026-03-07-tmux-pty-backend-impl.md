# Tmux PTY Backend Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Add `TmuxPtyBackend<C: Context>` in komrade-tmux as an alternative PTY backend to dtach, selectable via config.

**Architecture:** New `pty/` module in komrade-tmux with `TmuxPtyBackend<C>` (implements `PtyBackend`) and `TmuxPty` (implements `Pty`). The `Pty::attach_cmd` signature changes to accept a `target` parameter. New tmux session commands are added to the `Client`. Config gets a `[pty]` section. Separate `DefaultContext` types for each backend.

**Tech Stack:** Rust, komrade-pty traits, komrade-tmux command infrastructure, serde config

---

### Task 1: Add `attach_cmd` target parameter to `Pty` trait

Change `attach_cmd()` to `attach_cmd(&self, target: &str) -> String` across all implementations.

**Files:**
- Modify: `komrade-pty/src/lib.rs:68` — trait definition
- Modify: `komrade-pty/src/mock.rs:186` — MockPty impl
- Modify: `komrade-dtach/src/lib.rs:87` — DtachPty impl
- Modify: `komrade-core/src/window/pty.rs:14-16` — WindowPtyExt call site
- Modify: `komrade-core/src/window/pty.rs:42` — test assertion

**Step 1: Update trait definition**

In `komrade-pty/src/lib.rs:68`, change:
```rust
fn attach_cmd(&self) -> String;
```
to:
```rust
fn attach_cmd(&self, target: &str) -> String;
```

**Step 2: Update DtachPty — ignore target**

In `komrade-dtach/src/lib.rs:87`, change:
```rust
fn attach_cmd(&self) -> String {
    format!("{} -a {}", self.dtach_path.display(), self.socket)
}
```
to:
```rust
fn attach_cmd(&self, _target: &str) -> String {
    format!("{} -a {}", self.dtach_path.display(), self.socket)
}
```

**Step 3: Update MockPty**

In `komrade-pty/src/mock.rs:186`, change:
```rust
fn attach_cmd(&self) -> String {
    format!("mock-attach {}", self.socket)
}
```
to:
```rust
fn attach_cmd(&self, _target: &str) -> String {
    format!("mock-attach {}", self.socket)
}
```

**Step 4: Update WindowPtyExt to pass window ID as target**

In `komrade-core/src/window/pty.rs:13-17`, change:
```rust
impl<W: Window> WindowPtyExt for W {
    fn attach_pty<P: Pty>(&self, pty: &P) -> Result<(), WindowAttachPtyError> {
        let cmd = pty.attach_cmd();
        self.send_keys(&cmd).or_raise(|| WindowAttachPtyError)
    }
}
```
to:
```rust
impl<W: Window> WindowPtyExt for W {
    fn attach_pty<P: Pty>(&self, pty: &P) -> Result<(), WindowAttachPtyError> {
        let cmd = pty.attach_cmd(&self.id().to_string());
        self.send_keys(&cmd).or_raise(|| WindowAttachPtyError)
    }
}
```

**Step 5: Update test assertion**

In `komrade-core/src/window/pty.rs:42`, the mock uses `mock-attach {socket}` regardless of target. The test just checks the command was sent. No change needed to assertion string since MockPty ignores target.

**Step 6: Build and test**

Run: `cargo test -p komrade-pty && cargo test -p komrade-dtach && cargo test -p komrade-core`
Expected: All pass.

**Step 7: Commit**

```
feat(pty): add target parameter to attach_cmd
```

---

### Task 2: Add tmux session commands to Client

Add `new-session`, `has-session`, `kill-session`, and `attach-session` command builders, all supporting `-S <socket>`.

**Files:**
- Create: `komrade-tmux/src/client/cmd/new_session.rs`
- Create: `komrade-tmux/src/client/cmd/has_session.rs`
- Create: `komrade-tmux/src/client/cmd/kill_session.rs`
- Create: `komrade-tmux/src/client/cmd/attach_session.rs`
- Modify: `komrade-tmux/src/client/cmd/mod.rs` — add modules and re-exports
- Modify: `komrade-tmux/src/client/mod.rs` — add to Operations trait and Client impl

**Step 1: Write test for NewSession args**

In `komrade-tmux/src/client/cmd/new_session.rs`:
```rust
use super::*;

/// new-session [-AdDEPX] [-c start-directory] [-e environment] [-f flags]
///   [-F format] [-n window-name] [-s session-name] [-t group-name]
///   [-x width] [-y height] [shell-command]
pub struct NewSession<'b, B: Backend> {
    backend: &'b B,
    socket: Option<String>,
    detached: bool,
    session_name: Option<String>,
    start_directory: Option<String>,
    shell_command: Option<String>,
    environment: Vec<(String, String)>,
}

impl<'b, B: Backend> NewSession<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            socket: None,
            detached: false,
            session_name: None,
            start_directory: None,
            shell_command: None,
            environment: Vec::new(),
        }
    }

    pub fn socket(mut self, path: &str) -> Self {
        self.socket = Some(path.to_string());
        self
    }

    pub fn detached(mut self) -> Self {
        self.detached = true;
        self
    }

    pub fn session_name(mut self, name: &str) -> Self {
        self.session_name = Some(name.to_string());
        self
    }

    pub fn start_directory(mut self, dir: &str) -> Self {
        self.start_directory = Some(dir.to_string());
        self
    }

    pub fn shell_command(mut self, cmd: &str) -> Self {
        self.shell_command = Some(cmd.to_string());
        self
    }

    pub fn environment(mut self, key: &str, value: &str) -> Self {
        self.environment.push((key.to_string(), value.to_string()));
        self
    }
}

impl<B: Backend> HasBackend for NewSession<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for NewSession<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(socket);
        }
        builder.arg("new-session");
        if self.detached {
            builder.arg("-d");
        }
        if let Some(name) = &self.session_name {
            builder.arg("-s").arg(name);
        }
        if let Some(dir) = &self.start_directory {
            builder.arg("-c").arg(dir);
        }
        for (key, value) in &self.environment {
            builder.arg("-e").arg(&format!("{key}={value}"));
        }
        if let Some(cmd) = &self.shell_command {
            builder.arg(cmd);
        }
    }
}

impl<B: Backend> Cmd for NewSession<'_, B> {
    type Output = ();

    fn handle(mut process: CmdProcess) -> Result<(), TmuxError> {
        if let Some(mut child) = process.child {
            let status = child.wait()?;
            if !status.success() {
                let mut err = String::new();
                process.stderr.read_to_string(&mut err)?;
                return Err(TmuxError::CommandError(err));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_new_session_detached_with_socket() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = NewSession::new(&backend)
            .socket("/tmp/komrade/test.sock")
            .detached()
            .session_name("komrade")
            .start_directory("/home/user/project")
            .shell_command("/bin/bash")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec![
                "-S", "/tmp/komrade/test.sock",
                "new-session",
                "-d",
                "-s", "komrade",
                "-c", "/home/user/project",
                "/bin/bash"
            ]
        );
    }

    #[test]
    fn test_new_session_with_environment() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = NewSession::new(&backend)
            .socket("/tmp/test.sock")
            .detached()
            .environment("HISTFILE", "/dev/null")
            .shell_command("/bin/sh")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec![
                "-S", "/tmp/test.sock",
                "new-session",
                "-d",
                "-e", "HISTFILE=/dev/null",
                "/bin/sh"
            ]
        );
    }
}
```

**Step 2: Write HasSession command**

In `komrade-tmux/src/client/cmd/has_session.rs`:
```rust
use super::*;

/// has-session [-t target-session]
/// (alias: has)
pub struct HasSession<'b, B: Backend> {
    backend: &'b B,
    socket: Option<String>,
    target: Option<String>,
}

impl<'b, B: Backend> HasSession<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            socket: None,
            target: None,
        }
    }

    pub fn socket(mut self, path: &str) -> Self {
        self.socket = Some(path.to_string());
        self
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }
}

impl<B: Backend> HasBackend for HasSession<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for HasSession<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(socket);
        }
        builder.arg("has-session");
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
    }
}

impl<B: Backend> Cmd for HasSession<'_, B> {
    type Output = bool;

    fn handle(mut process: CmdProcess) -> Result<bool, TmuxError> {
        if let Some(mut child) = process.child {
            let status = child.wait()?;
            Ok(status.success())
        } else {
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_has_session_with_socket() {
        let backend = MockBackend::new().with_stdout("");
        let _: bool = HasSession::new(&backend)
            .socket("/tmp/komrade/test.sock")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["-S", "/tmp/komrade/test.sock", "has-session"]
        );
    }
}
```

**Step 3: Write KillSession command**

In `komrade-tmux/src/client/cmd/kill_session.rs`:
```rust
use super::*;

/// kill-session [-aC] [-t target-session]
pub struct KillSession<'b, B: Backend> {
    backend: &'b B,
    socket: Option<String>,
    target: Option<String>,
}

impl<'b, B: Backend> KillSession<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            socket: None,
            target: None,
        }
    }

    pub fn socket(mut self, path: &str) -> Self {
        self.socket = Some(path.to_string());
        self
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }
}

impl<B: Backend> HasBackend for KillSession<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for KillSession<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(socket);
        }
        builder.arg("kill-session");
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
    }
}

impl<B: Backend> Cmd for KillSession<'_, B> {
    type Output = ();

    fn handle(mut process: CmdProcess) -> Result<(), TmuxError> {
        if let Some(mut child) = process.child {
            let status = child.wait()?;
            if !status.success() {
                let mut err = String::new();
                process.stderr.read_to_string(&mut err)?;
                return Err(TmuxError::CommandError(err));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_kill_session_with_socket() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = KillSession::new(&backend)
            .socket("/tmp/komrade/test.sock")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["-S", "/tmp/komrade/test.sock", "kill-session"]
        );
    }
}
```

**Step 4: Write AttachSession command**

In `komrade-tmux/src/client/cmd/attach_session.rs`:
```rust
use super::*;

/// attach-session [-dErx] [-c working-directory] [-f flags] [-t target-session]
/// (alias: attach)
pub struct AttachSession<'b, B: Backend> {
    backend: &'b B,
    socket: Option<String>,
    target: Option<String>,
}

impl<'b, B: Backend> AttachSession<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            socket: None,
            target: None,
        }
    }

    pub fn socket(mut self, path: &str) -> Self {
        self.socket = Some(path.to_string());
        self
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }
}

impl<B: Backend> HasBackend for AttachSession<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for AttachSession<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(socket);
        }
        builder.arg("attach-session");
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
    }
}

impl<B: Backend> Cmd for AttachSession<'_, B> {
    type Output = ();

    fn handle(mut process: CmdProcess) -> Result<(), TmuxError> {
        if let Some(mut child) = process.child {
            let status = child.wait()?;
            if !status.success() {
                let mut err = String::new();
                process.stderr.read_to_string(&mut err)?;
                return Err(TmuxError::CommandError(err));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_attach_session_with_socket() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = AttachSession::new(&backend)
            .socket("/tmp/komrade/test.sock")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["-S", "/tmp/komrade/test.sock", "attach-session"]
        );
    }
}
```

**Step 5: Write MoveWindow command**

In `komrade-tmux/src/client/cmd/move_window.rs`:
```rust
use super::*;

/// move-window [-abrdk] [-s src-window] [-t dst-window]
pub struct MoveWindow<'b, B: Backend> {
    backend: &'b B,
    socket: Option<String>,
    source: Option<String>,
    target: Option<String>,
}

impl<'b, B: Backend> MoveWindow<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            socket: None,
            source: None,
            target: None,
        }
    }

    pub fn socket(mut self, path: &str) -> Self {
        self.socket = Some(path.to_string());
        self
    }

    pub fn source(mut self, src: &str) -> Self {
        self.source = Some(src.to_string());
        self
    }

    pub fn target(mut self, dst: &str) -> Self {
        self.target = Some(dst.to_string());
        self
    }
}

impl<B: Backend> HasBackend for MoveWindow<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for MoveWindow<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(socket);
        }
        builder.arg("move-window");
        if let Some(src) = &self.source {
            builder.arg("-s").arg(src);
        }
        if let Some(dst) = &self.target {
            builder.arg("-t").arg(dst);
        }
    }
}

impl<B: Backend> Cmd for MoveWindow<'_, B> {
    type Output = ();

    fn handle(mut process: CmdProcess) -> Result<(), TmuxError> {
        if let Some(mut child) = process.child {
            let status = child.wait()?;
            if !status.success() {
                let mut err = String::new();
                process.stderr.read_to_string(&mut err)?;
                return Err(TmuxError::CommandError(err));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_move_window_with_socket_and_target() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = MoveWindow::new(&backend)
            .socket("/tmp/komrade/test.sock")
            .target("main:3")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["-S", "/tmp/komrade/test.sock", "move-window", "-t", "main:3"]
        );
    }
}
```

**Step 6: Register new commands in mod.rs and Operations**

In `komrade-tmux/src/client/cmd/mod.rs`, add:
```rust
mod new_session;
pub use new_session::NewSession;
mod has_session;
pub use has_session::HasSession;
mod kill_session;
pub use kill_session::KillSession;
mod attach_session;
pub use attach_session::AttachSession;
mod move_window;
pub use move_window::MoveWindow;
```

In `komrade-tmux/src/client/mod.rs`, add to `Operations` trait:
```rust
fn new_session(&self) -> NewSession<'_, B>;
fn has_session(&self) -> HasSession<'_, B>;
fn kill_session(&self) -> KillSession<'_, B>;
fn attach_session(&self) -> AttachSession<'_, B>;
fn move_window(&self) -> MoveWindow<'_, B>;
```

And implement on `Client<B>`:
```rust
fn new_session(&self) -> NewSession<'_, B> {
    NewSession::new(&self.backend)
}
fn has_session(&self) -> HasSession<'_, B> {
    HasSession::new(&self.backend)
}
fn kill_session(&self) -> KillSession<'_, B> {
    KillSession::new(&self.backend)
}
fn attach_session(&self) -> AttachSession<'_, B> {
    AttachSession::new(&self.backend)
}
fn move_window(&self) -> MoveWindow<'_, B> {
    MoveWindow::new(&self.backend)
}
```

**Step 7: Build and test**

Run: `cargo test -p komrade-tmux`
Expected: All pass.

**Step 8: Commit**

```
feat(tmux): add session and move-window command builders
```

---

### Task 3: Implement TmuxPtyBackend and TmuxPty

**Files:**
- Create: `komrade-tmux/src/pty/mod.rs`
- Create: `komrade-tmux/src/pty/backend.rs`
- Create: `komrade-tmux/src/pty/session.rs`
- Modify: `komrade-tmux/src/lib.rs` — add `pub mod pty` and re-exports
- Modify: `komrade-tmux/Cargo.toml` — add `komrade-pty` dependency

**Step 1: Add komrade-pty dependency**

In `komrade-tmux/Cargo.toml`, add:
```toml
komrade-pty = { path = "../komrade-pty" }
```

**Step 2: Create pty module**

In `komrade-tmux/src/pty/mod.rs`:
```rust
mod backend;
mod session;

pub use backend::TmuxPtyBackend;
pub use session::TmuxPty;
```

**Step 3: Write tests and implement TmuxPtyBackend**

In `komrade-tmux/src/pty/backend.rs`:
```rust
use std::path::Path;
use std::sync::Arc;

use komrade_pty::{ConnectError, PtyBackend, Socket, SpawnError};

use crate::client::{Backend, Client, Execute, Operations};
use crate::prelude::*;
use crate::window::context::Context;

use super::TmuxPty;

use exn::{Result, bail};

pub struct TmuxPtyBackend<C: Context> {
    ctx: Arc<C>,
    scrollback: Option<usize>,
}

impl<C: Context> TmuxPtyBackend<C> {
    pub fn new(ctx: Arc<C>) -> Self {
        Self {
            ctx,
            scrollback: None,
        }
    }

    pub fn with_scrollback(mut self, lines: usize) -> Self {
        self.scrollback = Some(lines);
        self
    }

    fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }
}

impl<C: Context> std::fmt::Debug for TmuxPtyBackend<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TmuxPtyBackend")
            .field("scrollback", &self.scrollback)
            .finish()
    }
}

impl<C: Context + 'static> PtyBackend for TmuxPtyBackend<C> {
    type Pty = TmuxPty<C>;

    fn spawn(&self, cmd: &str, socket: &Socket, cwd: &Path) -> Result<TmuxPty<C>, SpawnError> {
        if let Some(parent) = socket.path().parent() {
            std::fs::create_dir_all(parent)
                .map_err(|_| SpawnError::Failed(cmd.to_string()))?;
        }

        let mut new_session = self.client().new_session();
        new_session = new_session
            .socket(&socket.to_string())
            .detached()
            .start_directory(cwd.to_str().unwrap_or("."))
            .shell_command(cmd);

        if let Some(lines) = self.scrollback {
            new_session = new_session
                .environment("HISTSIZE", &lines.to_string());
        }

        new_session
            .execute()
            .map_err(|_| SpawnError::Failed(cmd.to_string()))?;

        // Set scrollback via set-option if configured
        if let Some(lines) = self.scrollback {
            let _ = self.client()
                .set_option("history-limit")
                .value(&lines.to_string())
                .execute();
        }

        Ok(TmuxPty::new(socket.clone(), Arc::clone(&self.ctx)))
    }

    fn connect(&self, socket: &Socket) -> Result<TmuxPty<C>, ConnectError> {
        if !socket.exists() {
            bail!(ConnectError::NotFound);
        }

        let alive = self.client()
            .has_session()
            .socket(&socket.to_string())
            .execute()
            .unwrap_or(false);

        if !alive {
            bail!(ConnectError::Unavailable);
        }

        Ok(TmuxPty::new(socket.clone(), Arc::clone(&self.ctx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;
    use crate::window::context::MockContext;
    use tempfile::TempDir;

    fn mock_backend(backend: MockBackend) -> TmuxPtyBackend<MockContext> {
        let ctx = Arc::new(MockContext::new(backend));
        TmuxPtyBackend::new(ctx)
    }

    #[test]
    fn spawn_calls_new_session_detached_with_socket() {
        let backend = MockBackend::new().with_stdout("");
        let pty_backend = mock_backend(backend);
        let tmp = TempDir::new().unwrap();
        let socket = Socket::new(tmp.path().join("test.sock"));

        let pty = pty_backend
            .spawn("/bin/bash", &socket, tmp.path())
            .unwrap();

        assert_eq!(pty.socket(), &socket);
        let args = pty_backend.ctx.backend().last_args();
        assert!(args.contains(&"-S".to_string()));
        assert!(args.contains(&"new-session".to_string()));
        assert!(args.contains(&"-d".to_string()));
    }

    #[test]
    fn connect_fails_for_nonexistent_socket() {
        let backend = MockBackend::new().with_stdout("");
        let pty_backend = mock_backend(backend);
        let socket = Socket::new("/tmp/nonexistent-komrade-test.sock");

        let result = pty_backend.connect(&socket);
        assert!(result.is_err());
    }

    #[test]
    fn spawn_with_scrollback_sets_history_limit() {
        let backend = MockBackend::new().with_stdout("");
        let pty_backend = mock_backend(backend).with_scrollback(5000);
        let tmp = TempDir::new().unwrap();
        let socket = Socket::new(tmp.path().join("test.sock"));

        pty_backend.spawn("/bin/bash", &socket, tmp.path()).unwrap();

        let all_args = pty_backend.ctx.backend().all_args();
        // Second call should be set-option
        assert!(all_args.len() >= 2);
        assert!(all_args[1].contains(&"set-option".to_string()));
        assert!(all_args[1].contains(&"history-limit".to_string()));
        assert!(all_args[1].contains(&"5000".to_string()));
    }
}
```

**Step 4: Write TmuxPty**

In `komrade-tmux/src/pty/session.rs`:
```rust
use std::sync::Arc;

use komrade_pty::{AliveError, AttachError, KillError, Pty, Socket};

use crate::client::{Backend, Client, Execute, Operations};
use crate::prelude::*;
use crate::window::context::Context;

use exn::{Result, bail};

pub struct TmuxPty<C: Context> {
    socket: Socket,
    ctx: Arc<C>,
}

impl<C: Context> TmuxPty<C> {
    pub(crate) fn new(socket: Socket, ctx: Arc<C>) -> Self {
        Self { socket, ctx }
    }

    fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }
}

impl<C: Context> std::fmt::Debug for TmuxPty<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TmuxPty")
            .field("socket", &self.socket)
            .finish()
    }
}

impl<C: Context + 'static> Pty for TmuxPty<C> {
    fn attach(&self) -> Result<(), AttachError> {
        if !self.socket.exists() {
            bail!(AttachError::NotFound);
        }
        self.client()
            .attach_session()
            .socket(&self.socket.to_string())
            .execute()
            .map_err(|_| AttachError::Failed)?;
        Ok(())
    }

    fn attach_cmd(&self, target: &str) -> String {
        format!(
            "tmux -S {} move-window -t {}",
            self.socket, target
        )
    }

    fn is_alive(&self) -> Result<bool, AliveError> {
        if !self.socket.exists() {
            return Ok(false);
        }
        self.client()
            .has_session()
            .socket(&self.socket.to_string())
            .execute()
            .map_err(|_| AliveError::Failed)
    }

    fn kill(&self) -> Result<(), KillError> {
        if !self.socket.exists() {
            return Ok(());
        }
        self.client()
            .kill_session()
            .socket(&self.socket.to_string())
            .execute()
            .map_err(|_| KillError::Failed)?;
        // Clean up socket file
        let _ = std::fs::remove_file(self.socket.path());
        Ok(())
    }

    fn socket(&self) -> &Socket {
        &self.socket
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;
    use crate::window::context::MockContext;

    fn mock_pty(backend: MockBackend, socket: Socket) -> TmuxPty<MockContext> {
        let ctx = Arc::new(MockContext::new(backend));
        TmuxPty::new(socket, ctx)
    }

    #[test]
    fn attach_cmd_returns_move_window_command() {
        let backend = MockBackend::new().with_stdout("");
        let socket = Socket::new("/tmp/komrade/test.sock");
        let pty = mock_pty(backend, socket);

        let cmd = pty.attach_cmd("@1");
        assert_eq!(cmd, "tmux -S /tmp/komrade/test.sock move-window -t @1");
    }

    #[test]
    fn kill_calls_kill_session() {
        let backend = MockBackend::new().with_stdout("");
        let tmp = tempfile::TempDir::new().unwrap();
        let socket_path = tmp.path().join("test.sock");
        std::fs::write(&socket_path, "").unwrap();
        let socket = Socket::new(&socket_path);
        let pty = mock_pty(backend, socket);

        pty.kill().unwrap();

        let args = pty.ctx.backend().last_args();
        assert!(args.contains(&"kill-session".to_string()));
    }

    #[test]
    fn is_alive_returns_false_for_nonexistent_socket() {
        let backend = MockBackend::new().with_stdout("");
        let socket = Socket::new("/tmp/nonexistent.sock");
        let pty = mock_pty(backend, socket);

        assert!(!pty.is_alive().unwrap());
    }
}
```

**Step 5: Add pty module to lib.rs**

In `komrade-tmux/src/lib.rs`, add:
```rust
pub mod pty;
pub use pty::{TmuxPtyBackend, TmuxPty};
```

**Step 6: Build and test**

Run: `cargo test -p komrade-tmux`
Expected: All pass.

**Step 7: Commit**

```
feat(tmux): implement TmuxPtyBackend and TmuxPty
```

---

### Task 4: Add PTY config section

**Files:**
- Modify: `komrade-core/src/config.rs` — add `PtyConfig` struct with backend and scrollback fields
- Modify: config merge logic

**Step 1: Add PtyConfig**

In `komrade-core/src/config.rs`, add:
```rust
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PtyConfig {
    #[serde(default)]
    pub backend: PtyBackendKind,
    #[serde(default)]
    pub scrollback: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PtyBackendKind {
    #[default]
    Dtach,
    Tmux,
}
```

Add to `Config`:
```rust
#[serde(default)]
pub pty: PtyConfig,
```

**Step 2: Build and test**

Run: `cargo test -p komrade-core`
Expected: All pass.

**Step 3: Commit**

```
feat(config): add [pty] config section with backend and scrollback
```

---

### Task 5: Wire up TmuxPtyBackend in DefaultContext

**Files:**
- Modify: `komrade-core/src/client/mod.rs` — add `TmuxDefaultContext`, update `DefaultContext` construction to read config
- Modify: `komrade-core/Cargo.toml` — may need komrade-tmux pty re-export

**Step 1: Add TmuxDefaultContext**

In `komrade-core/src/client/mod.rs`, add a second context type:
```rust
use komrade_tmux::{TmuxPtyBackend, TmuxContext as TmuxPtyContext};
use crate::config::PtyBackendKind;

pub struct TmuxPtyDefaultContext {
    config: Config,
    git: Option<GitoxideBackend>,
    sessions: Registry,
    windows: Option<SessionWindows<TmuxWindows<TmuxContext>>>,
    pty: Option<TmuxPtyBackend<TmuxContext>>,
}

impl TmuxPtyDefaultContext {
    pub fn new(config: Config) -> Result<Self, ClientError> {
        let git = GitoxideBackend::open(None, config.git.options.clone()).ok();
        let sessions = Registry::new().or_raise(|| ClientError::SessionStoreFailed)?;

        let tmux_ctx = Arc::new(TmuxContext::new());

        let windows = TmuxWindows::open()
            .ok()
            .map(|w| SessionWindows::new(w, config.tmux.clone()));

        let mut pty_backend = TmuxPtyBackend::new(Arc::clone(&tmux_ctx));
        if let Some(scrollback) = config.pty.scrollback {
            pty_backend = pty_backend.with_scrollback(scrollback);
        }
        let pty = Some(pty_backend);

        Ok(TmuxPtyDefaultContext {
            config,
            git,
            sessions,
            windows,
            pty,
        })
    }
}

impl Context for TmuxPtyDefaultContext {
    type Git = GitoxideBackend;
    type Sessions = Registry;
    type Windows = TmuxWindows<TmuxContext>;
    type Pty = TmuxPtyBackend<TmuxContext>;

    fn config(&self) -> &Config { &self.config }
    fn git(&self) -> Result<&GitoxideBackend, GitUnavailable> {
        self.git.as_ref().ok_or(GitUnavailable.into())
    }
    fn sessions(&self) -> &Registry { &self.sessions }
    fn windows(&self) -> Option<&SessionWindows<TmuxWindows<TmuxContext>>> {
        self.windows.as_ref()
    }
    fn pty(&self) -> Option<&TmuxPtyBackend<TmuxContext>> {
        self.pty.as_ref()
    }
    fn worktrees(&self) -> Result<WorktreeManager<'_, &GitoxideBackend>, WorktreesUnavailable> {
        let git = self.git().or_raise(|| WorktreesUnavailable)?;
        Ok(WorktreeManager::new(
            git,
            &self.config.worktree,
            &self.config.branch,
            self.config.config_dir.as_deref(),
        ))
    }
}
```

**Step 2: Update Client to support both contexts**

Add `from_config` for `TmuxPtyDefaultContext`:
```rust
impl Client<TmuxPtyDefaultContext> {
    pub fn from_config_tmux_pty(config: Config) -> Result<Self, ClientError> {
        let context = TmuxPtyDefaultContext::new(config)?;
        Ok(Client { context })
    }
}
```

**Step 3: Build and test**

Run: `cargo test -p komrade-core`
Expected: All pass.

**Step 4: Commit**

```
feat(core): add TmuxPtyDefaultContext for tmux PTY backend
```

---

### Task 6: Update CLI to select backend from config

**Files:**
- Modify: `komrade-cli/src/main.rs` or wherever `Client::from_config` is called
- Look at how each subcommand constructs and uses the client

**Step 1: Explore CLI command structure**

Read the CLI command files to find where `Client::from_config` is called.

**Step 2: Add backend dispatch**

At the CLI level, read the config and dispatch to the right context:
```rust
match config.pty.backend {
    PtyBackendKind::Dtach => {
        let client = Client::from_config(config)?;
        // run command with client
    }
    PtyBackendKind::Tmux => {
        let client = Client::from_config_tmux_pty(config)?;
        // run command with client
    }
}
```

Note: This may require making the CLI command handlers generic over `C: Context`, or using a dispatch enum. The exact approach depends on the CLI structure — explore the cmd modules first.

**Step 3: Build and test**

Run: `cargo build && cargo test`
Expected: All pass.

**Step 4: Commit**

```
feat(cli): dispatch to tmux or dtach PTY backend based on config
```

---

### Task 7: Integration test with TestContext

**Files:**
- Modify: `komrade-core/tests/common/mod.rs` — optionally allow TmuxPtyBackend in tests
- Create: `komrade-core/tests/start_session_tmux_pty.rs` — test start_session with tmux PTY backend

This task may need a `TmuxTestContext` that uses `MockBackend` for tmux commands. Explore how to wire `TmuxPtyBackend<MockContext>` into `TestContext`.

**Step 1: Write integration test**

Test that `start_session` with a tmux PTY backend calls the right tmux commands (new-session with socket).

**Step 2: Run tests**

Run: `cargo test -p komrade-core`
Expected: All pass.

**Step 3: Commit**

```
test(core): add integration tests for tmux PTY backend
```

---

### Task 8: Final verification

**Step 1: Run full test suite**

Run: `cargo test`
Expected: All pass.

**Step 2: Run clippy**

Run: `cargo clippy`
Expected: No warnings.

**Step 3: Run fmt**

Run: `cargo fmt --check`
Expected: No formatting issues.
