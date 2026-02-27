# PTY/Detach Support Design (v2)

GitHub issue: https://github.com/cruxy-eu/komrade/issues/31
Supersedes: `2026-02-25-pty-detach-design.md`

## Summary

Add a PTY backend that manages processes via dtach sockets.
Every session spawns its process through dtach, making tmux an optional viewer layer.
Sessions persist independently of tmux — close a tmux window without killing the process, start headless and attach later.

## Architecture

### Always-PTY model

Every session has a dtach socket managing its process lifetime.
Tmux windows attach to the socket as viewers — killing a tmux window does not kill the process.

```
komrade start "fix auth bug"
  → create worktree
  → pty.spawn(on_create_cmd, socket, worktree)  # process runs in background
  → window = sw.create_for_session(session)      # plain tmux window, no on_create
  → window.attach_pty(&pty_handle)               # sends attach command to window

komrade open "fix auth"
  → find session
  → pty = backend.connect(session.socket_path())
  → if tmux: window = sw.find_or_create(session); window.attach_pty(&pty)
  → if no tmux: pty.attach() (takes over terminal)

komrade rm "fix auth"
  → pty = backend.connect(session.socket_path())
  → pty.kill()
  → kill tmux window (if any)
  → remove worktree + registry entry
```

### New crate: `komrade-pty`

Contains the `PtyBackend` trait (factory), `Pty` trait (session handle), and `DtachBackend`/`DtachPty` implementations.

#### PtyBackend — factory for creating/reconnecting sessions

```rust
pub trait PtyBackend: Debug + Send + Sync {
    type Pty: Pty;

    /// Spawn a command in a detached PTY, returning a handle.
    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<Self::Pty, PtyError>;

    /// Reconnect to an existing PTY session by socket path.
    fn connect(&self, socket: &Path) -> Result<Self::Pty, PtyError>;
}
```

#### Pty — handle to a running session

```rust
pub trait Pty: Debug {
    /// Attach the current terminal to this session (blocks, replaces stdin/stdout).
    fn attach(&self) -> Result<(), PtyError>;

    /// Return the shell command that attaches to this session.
    /// Used by the WindowPtyExt trait to send the command to a tmux window.
    fn attach_cmd(&self) -> String;

    /// Check if the process is still alive.
    fn is_alive(&self) -> Result<bool, PtyError>;

    /// Kill the process and clean up the socket.
    fn kill(&self) -> Result<(), PtyError>;

    /// The socket path for this session.
    fn socket(&self) -> &Path;
}
```

#### DtachBackend / DtachPty

`DtachBackend` locates the `dtach` binary on PATH.
`DtachPty` is a lightweight value object holding `{ socket: PathBuf, dtach_path: PathBuf }`.

- `spawn()` runs `dtach -n <socket> /bin/sh -c <cmd>` and returns `DtachPty`
- `connect()` checks socket exists and returns `DtachPty`
- `attach()` runs `dtach -a <socket>` (blocks, takes over terminal)
- `attach_cmd()` returns `"dtach -a <socket>"` as a string
- `is_alive()` tries `UnixStream::connect(socket)`
- `kill()` removes the socket file

`MockPtyBackend` / `MockPty` behind `test-support` feature, records calls for assertions.

### WindowPtyExt — extension trait bridging Window and Pty

Lives in komrade-core (which depends on both komrade-pty and komrade-tmux).
Bridges the two without creating a dependency between them.

```rust
// komrade-core/src/window_pty.rs
pub trait WindowPtyExt {
    fn attach_pty<P: Pty>(&self, pty: &P) -> Result<(), PtyError>;
}

impl<W: Window> WindowPtyExt for W {
    fn attach_pty<P: Pty>(&self, pty: &P) -> Result<(), PtyError> {
        let cmd = pty.attach_cmd();
        self.send_keys(&cmd).map_err(/* wrap TmuxError into PtyError or a new error */)
    }
}
```

Client usage: `window.attach_pty(&pty_handle)?;`

### on_create moves to Session

Today `on_create` lives in `TmuxConfig` and is executed by `SessionWindows::create_for_session`.
With PTY support, `on_create` is the command that dtach spawns — it's a session concern, not a window concern.

The session's spawn command is derived from `on_create` config at the Client level.
`SessionWindows::create_for_session` no longer executes `on_create` when PTY is active.

### Context integration

```rust
pub trait Context {
    type Git: GitBackend;
    type Sessions: SessionStore;
    type Windows: Windows;
    type Pty: PtyBackend;  // NEW

    fn pty(&self) -> Option<&Self::Pty>;  // None if dtach not installed
    // ... existing methods
}
```

### Session model

`Session` gains `socket_path()` — a derived method, not a stored field.
Socket path: `$XDG_RUNTIME_DIR/komrade/<session-id>.sock`, fallback `/tmp/komrade-<user>/<session-id>.sock`.

### Session states

- **Running:** socket exists, process alive (`pty.is_alive()` returns true).
- **Dead:** socket exists but process exited — stale socket, needs cleanup.
- **Orphaned:** socket gone but session in registry — session is stale.

### CLI changes

`komrade start`:
- Always spawns via PTY backend.
- `--no-tmux` means "don't create a tmux viewer window" (process still runs in background).

`komrade open`:
- If inside tmux: creates tmux window, calls `window.attach_pty(&pty)`.
- If not inside tmux: calls `pty.attach()` directly (takes over terminal).

### Error handling

```rust
pub enum PtyError {
    DtachNotFound,
    SpawnFailed { cmd: String, source: std::io::Error },
    AttachFailed { socket: PathBuf, source: std::io::Error },
    SocketNotFound { socket: PathBuf },
    ProcessDead { socket: PathBuf },
    KillFailed { source: std::io::Error },
}
```

dtach is a hard requirement.
`komrade start` fails early with a clear install message if dtach is not found.

### Tmux window lifecycle

Multiple tmux windows can attach to the same dtach socket simultaneously.
Closing a tmux window does not affect the background process.
Opening a session again creates a new tmux window attached to the same socket.
`SessionWindows` is unchanged — no PTY knowledge leaks into it.
