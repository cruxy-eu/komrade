# PTY Error Redesign

GitHub PR: https://github.com/cruxy-eu/komrade/pull/38

## Problem

The initial `komrade-pty` crate uses a single flat `PtyError` enum shared by both `PtyBackend` and `Pty` traits.
This has three issues:

1. **Leaked implementation details** — `DtachNotFound` is dtach-specific but lives on the trait-level error.
2. **Imprecise errors** — every method can "return" variants that logically can't happen for it.
3. **Socket paths baked in** — error variants reference `socket: PathBuf`, preventing non-socket implementations.

## Design

### Per-method error types

Each trait method gets its own error type.
Errors are implementation-agnostic — no socket paths, no dtach references.

```rust
use exn::Result;

#[derive(Debug, Error)]
pub enum SpawnError {
    #[error("failed to spawn process '{0}'")]
    Failed(String),
}

#[derive(Debug, Error)]
pub enum ConnectError {
    #[error("session not found")]
    NotFound,

    #[error("session unavailable")]
    Unavailable,
}

#[derive(Debug, Error)]
pub enum AttachError {
    #[error("session not found")]
    NotFound,

    #[error("failed to attach")]
    Failed,
}

#[derive(Debug, Error)]
pub enum KillError {
    #[error("failed to kill process")]
    Failed,
}

#[derive(Debug, Error)]
pub enum AliveError {
    #[error("failed to check process status")]
    Failed,
}
```

All trait methods return `exn::Result<T, E>` — the `Exn` wrapper handles error chaining automatically.
Implementations use `or_raise()` to chain `io::Error` into the typed errors.

### Socket newtype

A `Socket` newtype replaces raw `PathBuf` for socket paths.
Provides type safety and makes the API self-documenting.

```rust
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

### Updated traits

```rust
pub trait PtyBackend: Debug + Send + Sync {
    type Pty: Pty;

    fn spawn(&self, cmd: &str, socket: &Socket, cwd: &Path) -> Result<Self::Pty, SpawnError>;
    fn connect(&self, socket: &Socket) -> Result<Self::Pty, ConnectError>;
}

pub trait Pty: Debug {
    fn attach(&self) -> Result<(), AttachError>;
    fn attach_cmd(&self) -> String;
    fn is_alive(&self) -> Result<bool, AliveError>;
    fn kill(&self) -> Result<(), KillError>;
    fn socket(&self) -> &Socket;
}
```

### DtachNotFound on constructor only

`DtachNotFound` moves to `DtachBackend::new()` as its own struct error.
It never appears on the trait layer.

```rust
#[derive(Debug, Error)]
#[error("dtach not found — install via `brew install dtach` or `apt install dtach`")]
pub struct DtachNotFound;

impl DtachBackend {
    pub fn new() -> Result<Self, DtachNotFound> {
        let dtach_path = which::which("dtach")
            .or_raise(|| DtachNotFound)?;
        Ok(Self { dtach_path })
    }
}
```

The `Context` integration handles this at build time — `pty()` returns `None` when dtach is unavailable.

### Implementation pattern (dtach example)

```rust
impl Pty for DtachPty {
    fn kill(&self) -> Result<(), KillError> {
        if !self.socket.exists() {
            return Ok(());
        }
        std::fs::remove_file(self.socket.as_ref())
            .or_raise(|| KillError::Failed)?;
        Ok(())
    }
}
```

### Mock pattern

Mocks use `bail!()` for errors, `Ok(())` for successes.

```rust
impl PtyBackend for MockPtyBackend {
    type Pty = MockPty;

    fn spawn(&self, cmd: &str, socket: &Socket, cwd: &Path) -> Result<MockPty, SpawnError> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(MockPtyCall::Spawn { ... });
        if inner.spawn_errors.contains(socket.path()) {
            bail!(SpawnError::Failed(cmd.to_string()));
        }
        inner.alive_sockets.insert(socket.clone());
        Ok(MockPty { ... })
    }
}
```

## Summary of changes

| Before | After |
|--------|-------|
| Single `PtyError` enum | Per-method: `SpawnError`, `ConnectError`, `AttachError`, `KillError`, `AliveError` |
| `Result<T, PtyError>` | `exn::Result<T, E>` with `or_raise()` chaining |
| `DtachNotFound` on trait error | `DtachNotFound` struct on `DtachBackend::new()` only |
| Raw `PathBuf` for sockets | `Socket` newtype with `AsRef<Path>` |
| `#[source] source: io::Error` fields | `Exn` wraps the error chain automatically |
