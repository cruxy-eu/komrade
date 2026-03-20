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

`Socket` needs `Serialize` / `Deserialize` derives in `komrade-pty`.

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

### Integration

The check runs inside `run_checks()` in `komrade-core/src/client/list.rs`.
The PTY backend needs to be available in the check runner.
Since checks run in spawned async tasks and `PtyBackend` is `Send + Sync`, pass an `Arc` or reference to the backend.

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

When `find_pty` fails:

1. Call `PtyBackend::spawn()` with the session's working directory.
2. Get the new `Pty` handle and its socket via `pty.socket()`.
3. Update `session.pty_socket` with the new socket path.
4. Re-save the session via `SessionStore::save()`.
5. Proceed with the new PTY handle (attach to window or terminal).

`find_pty` is not modified.
A new helper (e.g., `find_or_respawn_pty`) wraps the try-connect-then-spawn logic.

### Error handling

New error variant on `OpenSessionError`:

```rust
#[error("Failed to respawn PTY")]
RespawnFailed,
```

If both connect and spawn fail, return `RespawnFailed`.

## `start_session` Changes

After spawning the PTY, persist the socket:

1. `PtyBackend::spawn()` returns a `Pty` handle.
2. Read `pty.socket()` to get the actual socket path.
3. Set `session.pty_socket = Some(pty.socket().clone())`.
4. Re-save the session.

## Testing

### Unit tests

- `Session` serialization round-trip with `pty_socket` field present and absent.
- `resolve_pty_socket()` returns persisted value when present, derived fallback when absent.

### Integration tests

- `list` shows `pty: up` for a session with a live PTY.
- `list` shows `pty: down` for a session whose socket file is deleted.
- `open` on a session with a dead socket respawns the PTY and updates the persisted socket.
- `start` persists the socket path on the session after spawning.

### Mock support

`MockPtyBackend` already supports `spawn()`, `connect()`, `is_alive()`, and `kill()`.
Tests simulate dead sockets by having `connect()` return `ConnectError::NotFound`.

## Migration

No migration needed.
Sessions without a `pty_socket` field deserialize with `None` (serde default).
`resolve_pty_socket()` falls back to the derived path, preserving backward compatibility.
