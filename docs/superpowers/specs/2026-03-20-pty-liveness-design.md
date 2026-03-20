# PTY Liveness Detection & Auto-Respawn

## Problem

After a system reboot, dtach sockets are cleared from `$XDG_RUNTIME_DIR` / `/tmp`.
Sessions still appear healthy because their worktree directories exist, but the PTY is dead and `open` fails.
There is no way to detect or recover from this state.

## Design

Two changes:

1. **`list`** — new `pty` status check showing `up` / `down`
2. **`open`** — silently respawn a dead PTY instead of failing

Plus a supporting change: persist the PTY socket path on the session.

## Persisted PTY Socket

### Current behavior

`Session::pty_socket()` derives the socket path deterministically from the session ID and environment.
The socket path is not stored on the session.

### New behavior

Add an optional `pty_socket` field to `Session` (persisted in the TOML).

- `start_session`: after `PtyBackend::spawn()`, store `pty.socket()` on the session and re-save.
- `open_session`: after respawning, store the new `pty.socket()` on the session and re-save.
- The derived `Session::pty_socket()` method becomes the fallback for sessions that predate this change (no `pty_socket` field in their TOML).

### Schema change

```rust
pub struct Session {
    // ... existing fields ...

    /// Socket path for the PTY session.
    /// `None` for sessions created before this field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pty_socket: Option<Socket>,
}
```

Add `serde` as a dependency to `komrade-pty`.
`Socket` gets `#[derive(Serialize, Deserialize)]` with `#[serde(transparent)]` since it's a newtype over `PathBuf`.

### Socket resolution

A helper method to resolve the effective socket:

```rust
impl Session {
    /// Resolve the PTY socket: persisted value or derived fallback.
    pub fn resolve_pty_socket(&self) -> Socket {
        self.pty_socket.clone().unwrap_or_else(|| self.derive_pty_socket())
    }
}
```

The existing `pty_socket()` method is renamed to `derive_pty_socket()` (private) and `resolve_pty_socket()` becomes the public API.
All call sites switch to `resolve_pty_socket()`.

## PTY Liveness Check in `list`

### New check

A `pty` check column alongside the existing `diff` check.
Values: `up` or `down`.

### Logic

For each non-stale session:

1. Resolve the socket via `session.resolve_pty_socket()`.
2. If `socket.exists()` is false → `down`.
3. If socket exists, call `PtyBackend::connect()` then `Pty::is_alive()` → `up` if alive, `down` if dead (zombie socket).

If `connect()` succeeds, that already implies the session is reachable.
The `is_alive()` call after connect guards against edge cases where the socket file exists but the process behind it is dead.

When no PTY backend is available (`ctx.pty()` returns `None`), skip the check entirely — produce no `pty` check result for that session.

### Zombie socket cleanup

When the check detects a zombie socket (file exists but `connect()` fails or `is_alive()` returns false), remove the stale socket file.
This prevents dtach from failing to bind on respawn due to an existing socket file at the same path.

### Integration

The check runs in `run_checks()` in `komrade-core/src/client/list.rs`.
Currently `run_checks` takes only `path` and `source_branch` and runs inside `tokio::spawn` (requires `'static`).

To make the PTY backend available across the spawn boundary:

- The PTY liveness check does not need the full `PtyBackend`.
  It only needs `socket.exists()` and a way to probe liveness.
- Extract the check into a standalone function that takes the `Socket` and runs the file-exists + connect + is_alive logic.
- Pass the socket path into the spawned task (it's `Clone + Send + 'static`).
- For the `connect` + `is_alive` probe, pass a closure or boxed function from the caller that captures the backend.
  Alternatively, add `Clone` to `PtyBackend` and clone it into the task.

The simplest approach: run the PTY check **outside** the spawned task, synchronously, since it's a fast local operation (file stat + socket probe).
The `diff` check is the slow one (git operations).
Restructure `list_sessions` to:
1. Spawn async `diff` checks as today.
2. Run PTY liveness checks synchronously in the main task after collecting results.

The check produces a `CheckResult`:

```rust
CheckResult {
    check_id: "pty".to_string(),
    status: CheckStatus::Ok, // or Error for down
    value: StatusValue::Text("up".to_string()), // or "down"
}
```

### Display

The CLI `list` command already dynamically renders check columns.
The `pty` column appears automatically.

## Auto-Respawn in `open`

### Current behavior

`open_session` calls `find_pty` which does `PtyBackend::connect()`.
If connect fails (dead socket), the operation errors with `AttachPtyFailed`.

### New behavior

`find_pty` is not modified.

When `find_pty` fails in `open_session`:

1. Remove the stale socket file if it exists (prevents dtach bind failure).
2. Call `PtyBackend::spawn()` with the session's working directory.
3. Get the new `Pty` handle and its socket via `pty.socket()`.
4. Update `session.pty_socket` with the new socket path.
5. Re-save the session via `SessionStore::save()`.
6. Proceed with the new PTY handle (attach to window or terminal).

The respawn logic lives in a new helper `respawn_pty` that takes the full `Context` (needs both `PtyBackend` for spawn and `SessionStore` for save).
It takes a `&mut Session` so it can update the socket field before saving.

### Error handling

New error variants on `OpenSessionError`:

```rust
#[error("Failed to respawn PTY")]
PtyRespawnFailed,

#[error("Failed to save session after PTY respawn")]
PtyRespawnSaveFailed,
```

If spawn fails, return `PtyRespawnFailed`.
If spawn succeeds but save fails, return `PtyRespawnSaveFailed`.

## `start_session` Changes

Currently, the session is saved first (line 97), then `try_spawn_pty` is called (line 101).
After spawning the PTY, persist the socket with a second save:

1. `PtyBackend::spawn()` returns a `Pty` handle.
2. Read `pty.socket()` to get the actual socket path.
3. Set `session.pty_socket = Some(pty.socket().clone())`.
4. Re-save the session.

This means two saves: once to create the session record, once to add the socket.
This is intentional — the first save ensures the session exists even if spawn fails.
A failed spawn with a saved session is recoverable (user can retry or remove).
A successful spawn with no session record would be an orphaned PTY.

## Testing

### Unit tests

- `Session` serialization round-trip with `pty_socket` field present and absent.
- `resolve_pty_socket()` returns persisted value when present, derived fallback when absent.
- `Socket` serde round-trip (serialize then deserialize).

### Integration tests

- `list` shows `pty: up` for a session with a live PTY.
- `list` shows `pty: down` for a session whose socket file is deleted.
- `open` on a session with a dead socket respawns the PTY and updates the persisted socket.
- `start` persists the socket path on the session after spawning.

### Mock support

`MockPtyBackend` already supports `spawn()`, `connect()`, `is_alive()`, and `kill()`.
Tests simulate dead sockets by having `connect()` return `ConnectError::NotFound`.
For respawn tests, `connect()` fails on first call, then `spawn()` succeeds — the mock's `alive_sockets` tracking handles this naturally.

## Migration

No migration needed.
Sessions without a `pty_socket` field deserialize with `None` (serde default).
`resolve_pty_socket()` falls back to the derived path, preserving backward compatibility.

## Known Tech Debt

`derive_pty_socket()` reads `$XDG_RUNTIME_DIR` from the environment directly.
This violates the convention that core never reads environment (CLI provides runtime context).
This predates this spec and is accepted tech debt — not addressed here.
