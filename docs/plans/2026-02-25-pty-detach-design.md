# PTY/Detach Support Design

GitHub issue: https://github.com/cruxy-eu/komrade/issues/31

## Summary

Add a `PtyBackend` that manages processes via dtach sockets.
Every session spawns its process through dtach, making tmux an optional viewer layer.
Sessions persist independently of tmux — you can start headless and attach later, or close a tmux window without killing the process.

## Architecture

### Always-PTY model

Every session has a dtach socket managing its process lifetime.
Tmux windows attach to the socket as viewers — killing a tmux window does not kill the process.

```
komrade start "fix auth bug"
  → create worktree
  → dtach -n <socket> <on_create_cmd>     # process runs in background
  → tmux new-window "dtach -a <socket>"   # optional viewer

komrade open "fix auth"
  → find session
  → check socket alive
  → if tmux: new-window "dtach -a <socket>"
  → if no tmux: dtach -a <socket> (takes over terminal)

komrade rm "fix auth"
  → kill dtach process
  → remove socket file
  → kill tmux window (if any)
  → remove worktree + registry entry
```

### New crate: `komrade-pty`

Contains the `PtyBackend` trait and `DtachBackend` implementation.

```rust
pub trait PtyBackend: Send + Sync {
    fn spawn(&self, cmd: &str, socket: &Path, cwd: &Path) -> Result<(), PtyError>;
    fn attach(&self, socket: &Path) -> Result<(), PtyError>;
    fn is_alive(&self, socket: &Path) -> Result<bool, PtyError>;
    fn kill(&self, socket: &Path) -> Result<(), PtyError>;
}
```

`DtachBackend` implements this by shelling out to `dtach`.
`MockPtyBackend` (behind `test-support` feature) records calls for testing.

The trait is designed so a Rust-native implementation (using `portable-pty` + unix sockets) can replace dtach later.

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

### Session model changes

```rust
pub struct Session {
    // ... existing fields ...
    pub socket: PathBuf,  // dtach socket path
}
```

Socket path derived from session ID: `$XDG_RUNTIME_DIR/komrade/<session-id>.sock`.
Fallback: `/tmp/komrade-<uid>/<session-id>.sock`.

### Session states

- **Running:** socket exists, process alive.
- **Dead:** socket exists but process exited — stale socket, needs cleanup.
- **Orphaned:** socket gone but session in registry — session is stale.

`prune` and `list` surface dead/orphaned sessions.

### CLI changes

`komrade start`:
- Always spawns via dtach.
- `--no-tmux` means "don't create a tmux viewer window" (process still runs in background).

`komrade open`:
- If inside tmux: creates tmux window with `dtach -a <socket>`.
- If not inside tmux: attaches directly (takes over current terminal).
- No new command needed — `open` handles attach semantics.

### Error handling

```rust
pub enum PtyError {
    DtachNotFound,
    SpawnFailed { cmd: String, source: std::io::Error },
    AttachFailed { socket: PathBuf, source: std::io::Error },
    SocketNotFound { socket: PathBuf },
    ProcessDead { socket: PathBuf },
}
```

dtach is a hard requirement.
`komrade start` fails early with a clear install message if dtach is not found.

### Tmux window lifecycle

Multiple tmux windows can attach to the same dtach socket simultaneously.
Closing a tmux window does not affect the background process.
Opening a session again creates a new tmux window attached to the same socket.

### What tmux windows run

Today, tmux windows run `on_create` commands directly.
With PTY support, tmux windows run `dtach -a <socket>` instead.
The `on_create` commands become what dtach spawns as the background process.
