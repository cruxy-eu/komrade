# PTY Liveness Detection & Auto-Respawn — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Detect dead PTY sessions (e.g. after reboot) and auto-respawn them on `open`, plus show PTY status in `list`.

**Architecture:** Add `pty_socket` field to `Session` (persisted in TOML). `start` and `open` store actual socket after spawn. `list` checks socket liveness (file exists + `is_alive()`). `open` falls back to respawn when connect fails.

**Tech Stack:** Rust, serde, komrade-pty, komrade-core

**Spec:** `docs/superpowers/specs/2026-03-20-pty-liveness-design.md`

---

## File Map

| File | Action | Purpose |
|------|--------|---------|
| `komrade-pty/Cargo.toml` | Modify | Add `serde` dependency |
| `komrade-pty/src/socket.rs` | Modify | Add `Serialize`/`Deserialize` with `#[serde(transparent)]` to `Socket` |
| `komrade-core/src/session/mod.rs` | Modify | Add `pty_socket: Option<Socket>` field, `resolve_pty_socket()` method, rename `pty_socket()` → `derive_pty_socket()` |
| `komrade-core/src/client/start.rs` | Modify | Persist socket after spawn via re-save |
| `komrade-core/src/client/open.rs` | Modify | Add respawn fallback when `find_pty` fails |
| `komrade-core/src/client/list.rs` | Modify | Add PTY liveness check in `list_sessions` |
| `komrade-core/src/client/prune.rs` | Modify | Update to use `resolve_pty_socket()` |
| `komrade-core/src/client/remove.rs` | Modify | Update to use `resolve_pty_socket()` |
| `komrade-core/tests/start_session_pty.rs` | Modify | Verify socket persisted after start |
| `komrade-core/tests/open_session.rs` | Modify | Add respawn test |
| `komrade-cli/src/cmd/start.rs` | Modify | Update `pty_socket()` → `resolve_pty_socket()` |
| `komrade-core/tests/remove_session_pty.rs` | Modify | Update `pty_socket()` → `resolve_pty_socket()` |
| `komrade-core/tests/prune_sessions_pty.rs` | Modify | Update `pty_socket()` → `resolve_pty_socket()` |
| `komrade-core/tests/common/mod.rs` | Modify (if needed) | Builder adjustments |

---

### Task 1: Add serde to Socket

**Files:**
- Modify: `komrade-pty/Cargo.toml`
- Modify: `komrade-pty/src/socket.rs`

- [ ] **Step 1: Write a failing test for Socket serde round-trip**

In `komrade-pty/src/socket.rs`, add to the existing `#[cfg(test)] mod tests` block:

```rust
#[test]
fn serde_round_trip() {
    let socket = Socket::new("/tmp/komrade/abc123.sock");
    let json = serde_json::to_string(&socket).unwrap();
    assert_eq!(json, r#""/tmp/komrade/abc123.sock""#);
    let deserialized: Socket = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized, socket);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-pty serde_round_trip`
Expected: compilation error — `Serialize`/`Deserialize` not derived

- [ ] **Step 3: Add serde dependency to komrade-pty**

In `komrade-pty/Cargo.toml`, add under `[dependencies]`:

```toml
serde.workspace = true
```

And under `[dev-dependencies]` (create section if needed):

```toml
[dev-dependencies]
serde_json = "1"
```

- [ ] **Step 4: Add serde derives to Socket**

In `komrade-pty/src/socket.rs`, change:

```rust
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Socket(PathBuf);
```

to:

```rust
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Socket(PathBuf);
```

- [ ] **Step 5: Run test to verify it passes**

Run: `cargo test -p komrade-pty serde_round_trip`
Expected: PASS

- [ ] **Step 6: Run all komrade-pty tests**

Run: `cargo test -p komrade-pty`
Expected: all pass

- [ ] **Step 7: Commit**

```bash
git add komrade-pty/Cargo.toml komrade-pty/src/socket.rs
git commit -m "feat(pty): add serde support to Socket type"
```

---

### Task 2: Add `pty_socket` field to Session

**Files:**
- Modify: `komrade-core/src/session/mod.rs`

- [ ] **Step 1: Write failing test for Session with pty_socket serialization**

In `komrade-core/src/session/mod.rs`, add to the existing `#[cfg(test)] mod tests` block:

```rust
#[test]
fn session_with_pty_socket_round_trip() {
    let session = Session::builder()
        .path("/project/fix-bug")
        .branch("fix/api-bug")
        .prompt("fix the api bug")
        .pty_socket(Socket::new("/run/user/1000/komrade/abc.sock"))
        .build();

    let toml_str = toml::to_string_pretty(&session).unwrap();
    let deserialized: Session = toml::from_str(&toml_str).unwrap();
    assert_eq!(
        deserialized.pty_socket,
        Some(Socket::new("/run/user/1000/komrade/abc.sock"))
    );
}

#[test]
fn session_without_pty_socket_deserializes() {
    let session = Session::builder()
        .path("/project/fix-bug")
        .branch("fix/api-bug")
        .build();

    let toml_str = toml::to_string_pretty(&session).unwrap();
    // Verify no pty_socket key in output
    assert!(!toml_str.contains("pty_socket"));
    let deserialized: Session = toml::from_str(&toml_str).unwrap();
    assert_eq!(deserialized.pty_socket, None);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-core session_with_pty_socket`
Expected: compilation error — no `pty_socket` field

- [ ] **Step 3: Add `pty_socket` field to `Session`**

In `komrade-core/src/session/mod.rs`, add to the `Session` struct after `source_branch`:

```rust
/// Socket path for the PTY session.
/// `None` for sessions created before this field existed.
#[serde(default, skip_serializing_if = "Option::is_none")]
pub pty_socket: Option<Socket>,
```

- [ ] **Step 4: Add `pty_socket` to `SessionBuilder`**

Add the field to `SessionBuilder`:

```rust
pty_socket: Option<Socket>,
```

Initialize to `None` in `new()`. Add the builder method:

```rust
pub fn pty_socket(mut self, socket: impl Into<Socket>) -> Self {
    self.pty_socket = Some(socket.into());
    self
}
```

Wire it into `build()`:

```rust
pty_socket: self.pty_socket,
```

- [ ] **Step 5: Add `resolve_pty_socket()` and rename existing method**

Rename the existing `pty_socket()` method to `derive_pty_socket()` and make it private (`fn` not `pub fn`).

Add the new public method:

```rust
/// Resolve the PTY socket: persisted value or derived fallback.
pub fn resolve_pty_socket(&self) -> Socket {
    self.pty_socket
        .clone()
        .unwrap_or_else(|| self.derive_pty_socket())
}
```

- [ ] **Step 6: Write test for resolve_pty_socket**

Add to tests:

```rust
#[test]
fn resolve_pty_socket_uses_persisted_value() {
    let session = Session::builder()
        .id("abc123")
        .path("/project/fix-bug")
        .branch("fix/api-bug")
        .pty_socket(Socket::new("/custom/path.sock"))
        .build();

    assert_eq!(
        session.resolve_pty_socket(),
        Socket::new("/custom/path.sock"),
    );
}

#[test]
fn resolve_pty_socket_falls_back_to_derived() {
    // SAFETY: test runs single-threaded; no other thread reads this env var.
    unsafe { std::env::set_var("XDG_RUNTIME_DIR", "/run/user/1000") };

    let session = Session::builder()
        .id("abc123")
        .path("/project/fix-bug")
        .branch("fix/api-bug")
        .build();

    assert_eq!(
        session.resolve_pty_socket(),
        Socket::new("/run/user/1000/komrade/abc123.sock"),
    );

    // SAFETY: test runs single-threaded; no other thread reads this env var.
    unsafe { std::env::remove_var("XDG_RUNTIME_DIR") };
}
```

- [ ] **Step 7: Run tests**

Run: `cargo test -p komrade-core session`
Expected: all pass

- [ ] **Step 8: Commit**

```bash
git add komrade-core/src/session/mod.rs
git commit -m "feat(session): add pty_socket field with resolve fallback"
```

---

### Task 3: Update all call sites from `pty_socket()` to `resolve_pty_socket()`

**Files:**
- Modify: `komrade-core/src/client/start.rs`
- Modify: `komrade-core/src/client/open.rs`
- Modify: `komrade-core/src/client/prune.rs`
- Modify: `komrade-core/src/client/remove.rs`
- Modify: `komrade-cli/src/cmd/start.rs`
- Modify: `komrade-core/tests/start_session_pty.rs`
- Modify: `komrade-core/tests/open_session.rs`
- Modify: `komrade-core/tests/remove_session_pty.rs`
- Modify: `komrade-core/tests/prune_sessions_pty.rs`

Search for all usages of `.pty_socket()` across the codebase and replace with `.resolve_pty_socket()`.

- [ ] **Step 1: Find all call sites**

Run: `grep -rn "\.pty_socket()" --include="*.rs"`

This should find usages in all files listed above.

- [ ] **Step 2: Replace each occurrence**

In each file, change `.pty_socket()` → `.resolve_pty_socket()`.

Full list of files to update:
- `komrade-core/src/client/start.rs` — `&session.pty_socket()` → `&session.resolve_pty_socket()`
- `komrade-core/src/client/open.rs` — `&session.pty_socket()` → `&session.resolve_pty_socket()`
- `komrade-core/src/client/prune.rs` — `session.pty_socket()` → `session.resolve_pty_socket()`
- `komrade-core/src/client/remove.rs` — `session.pty_socket()` → `session.resolve_pty_socket()`
- `komrade-cli/src/cmd/start.rs` — `output.session.pty_socket()` → `output.session.resolve_pty_socket()`
- `komrade-core/tests/start_session_pty.rs` — `result.session.pty_socket()` → `result.session.resolve_pty_socket()`
- `komrade-core/tests/open_session.rs` — `session.pty_socket()` → `session.resolve_pty_socket()`
- `komrade-core/tests/remove_session_pty.rs` — `.pty_socket()` → `.resolve_pty_socket()`
- `komrade-core/tests/prune_sessions_pty.rs` — `.pty_socket()` → `.resolve_pty_socket()`

Also update the existing `test_session_pty_socket` test in `komrade-core/src/session/mod.rs`: delete it since `resolve_pty_socket_falls_back_to_derived` (Task 2) covers the same logic.

- [ ] **Step 3: Run all tests**

Run: `cargo test`
Expected: all pass

- [ ] **Step 4: Run clippy**

Run: `cargo clippy`
Expected: no new warnings

- [ ] **Step 5: Commit**

```bash
git add komrade-core/src/client/start.rs komrade-core/src/client/open.rs \
       komrade-core/src/client/prune.rs komrade-core/src/client/remove.rs \
       komrade-cli/src/cmd/start.rs \
       komrade-core/tests/start_session_pty.rs komrade-core/tests/open_session.rs \
       komrade-core/tests/remove_session_pty.rs komrade-core/tests/prune_sessions_pty.rs \
       komrade-core/src/session/mod.rs
git commit -m "refactor: rename pty_socket() to resolve_pty_socket() at all call sites"
```

---

### Task 4: Persist socket in `start_session`

**Files:**
- Modify: `komrade-core/src/client/start.rs`
- Modify: `komrade-core/tests/start_session_pty.rs`

- [ ] **Step 1: Write failing integration test**

In `komrade-core/tests/start_session_pty.rs`, add:

```rust
#[test]
fn start_persists_pty_socket_on_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("persist socket test", StartSessionOpts::default())
        .expect("Failed to start session");

    // Re-read session from store to verify persistence
    let stored = client
        .context()
        .sessions()
        .get(result.session.id.as_str())
        .unwrap()
        .expect("Session not found in store");

    assert!(
        stored.pty_socket.is_some(),
        "pty_socket should be persisted after start"
    );
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-core start_persists_pty_socket`
Expected: FAIL — `pty_socket` is `None` because start doesn't set it yet

- [ ] **Step 3: Implement — persist socket after spawn**

In `komrade-core/src/client/start.rs`, two changes:

1. Make `session` mutable at line 95: change `let session = builder.build();` to `let mut session = builder.build();`

2. After the `try_spawn_pty` call (line 102) and before `try_open_window` (line 106), insert:

```rust
// Persist the actual PTY socket path on the session
session.pty_socket = Some(pty_handle.socket().clone());
ctx.sessions()
    .save(&session)
    .or_raise(|| StartSessionError::SessionFailed)?;
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p komrade-core start_persists_pty_socket`
Expected: PASS

- [ ] **Step 5: Run all start tests**

Run: `cargo test -p komrade-core start`
Expected: all pass

- [ ] **Step 6: Commit**

```bash
git add komrade-core/src/client/start.rs komrade-core/tests/start_session_pty.rs
git commit -m "feat(start): persist PTY socket path on session after spawn"
```

---

### Task 5: Auto-respawn in `open`

**Files:**
- Modify: `komrade-core/src/client/open.rs`
- Modify: `komrade-core/tests/open_session.rs`

- [ ] **Step 1: Write failing integration test for respawn**

First, this test needs `MockPtyBackend::mark_dead()` (added in Step 3 below).
The mock's `kill()` only sets `alive` on the `MockPty` instance, but `alive_sockets` in `MockPtyBackend` still contains the socket — `connect()` still succeeds.
We need `mark_dead` to remove from `alive_sockets`, simulating a reboot.

In `komrade-core/tests/open_session.rs`, add:

```rust
#[test]
fn open_respawns_dead_pty() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    // Start a session (spawns PTY, marks socket alive in mock)
    let start_result = client
        .start_session("respawn test", StartSessionOpts::default())
        .expect("Failed to start session");

    let session = &start_result.session;

    // Simulate reboot: remove socket from alive tracking
    client
        .pty()
        .unwrap()
        .mark_dead(&session.resolve_pty_socket());

    // Open should respawn silently
    let open_result = client
        .open_session(session.id.as_str(), OpenSessionOpts::default())
        .expect("open should succeed by respawning");

    // Verify a new spawn happened (2 total: one from start, one from open)
    assert_eq!(client.pty().unwrap().spawns().len(), 2);

    // Verify the session was re-saved with pty_socket
    let stored = client
        .context()
        .sessions()
        .get(open_result.session.id.as_str())
        .unwrap()
        .expect("Session should exist");
    assert!(stored.pty_socket.is_some());
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-core open_respawns`
Expected: FAIL — `open` currently errors when `find_pty` fails

- [ ] **Step 3: Add `mark_dead` to MockPtyBackend**

In `komrade-pty/src/mock.rs`, add to `impl MockPtyBackend`:

```rust
/// Remove a socket from alive tracking (simulates reboot / socket gone).
pub fn mark_dead(&self, socket: &Socket) {
    self.inner.lock().unwrap().alive_sockets.remove(socket);
}
```

- [ ] **Step 4: Add error variants to OpenSessionError**

In `komrade-core/src/client/open.rs`, add:

```rust
#[error("Failed to respawn PTY")]
PtyRespawnFailed,
#[error("Failed to save session after PTY respawn")]
PtyRespawnSaveFailed,
```

- [ ] **Step 5: Implement respawn logic in `open_session`**

In `komrade-core/src/client/open.rs`, replace the current PTY handling. The function currently has two paths: tmux (find_or_create window) and no-tmux (attach directly). Both call `find_pty`.

Add a `respawn_pty` helper:

```rust
fn respawn_pty<C: Context>(
    ctx: &C,
    session: &mut Session,
) -> Result<<C::Pty as PtyBackend>::Pty, OpenSessionError> {
    let backend = ctx.pty().ok_or_raise(|| OpenSessionError::PtyUnavailable)?;

    // Clean up stale socket file if present
    let old_socket = session.resolve_pty_socket();
    if old_socket.exists() {
        let _ = std::fs::remove_file(old_socket.path());
    }

    let cmd = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let pty = backend
        .spawn(&cmd, &session.resolve_pty_socket(), &session.path)
        .or_raise(|| OpenSessionError::PtyRespawnFailed)?;

    // Persist the new socket
    session.pty_socket = Some(pty.socket().clone());
    ctx.sessions()
        .save(session)
        .or_raise(|| OpenSessionError::PtyRespawnSaveFailed)?;

    Ok(pty)
}
```

Then modify `open_session` to use `mut session`. At line 51, change `session` to be mutable:

```rust
let mut session = match ctx.sessions().find_one(query) {
    // ... existing match arms unchanged
};
```

In the tmux path, change the `Created` arm:

```rust
FindOrCreateResult::Created(window) => {
    let pty = find_pty(ctx, &session)
        .or_else(|_| respawn_pty(ctx, &mut session))?;
    // ... rest unchanged
}
```

In the no-tmux path:

```rust
let pty = find_pty(ctx, &session)
    .or_else(|_| respawn_pty(ctx, &mut session))?;
```

For the `Found` (existing window) arm, the window already exists with the old PTY attach command. We need to handle this too — the window might show a dead session. Respawn and re-attach:

```rust
FindOrCreateResult::Found(window) => {
    // Try connecting to see if PTY is alive; respawn if dead
    if find_pty(ctx, &session).is_err() {
        let pty = respawn_pty(ctx, &mut session)?;
        window
            .attach_pty(&pty)
            .or_raise(|| OpenSessionError::AttachPtyFailed)?;
    }
    window
        .select()
        .or_raise(|| OpenSessionError::SelectWindowFailed)?;
    OpenSessionAction::OpenedWindow
}
```

- [ ] **Step 6: Run test to verify it passes**

Run: `cargo test -p komrade-core open_respawns`
Expected: PASS

- [ ] **Step 7: Run all open tests**

Run: `cargo test -p komrade-core open`
Expected: all pass

- [ ] **Step 8: Run all tests**

Run: `cargo test`
Expected: all pass

- [ ] **Step 9: Commit**

```bash
git add komrade-pty/src/mock.rs komrade-core/src/client/open.rs komrade-core/tests/open_session.rs
git commit -m "feat(open): auto-respawn dead PTY on open"
```

---

### Task 6: PTY liveness check in `list`

**Files:**
- Modify: `komrade-core/src/client/list.rs`

- [ ] **Step 1: Write failing test**

The `list` function is async and uses `TestContext`. Add a new integration test file `komrade-core/tests/list_sessions_pty.rs`:

```rust
//! Tests for PTY liveness check in list_sessions.

mod common;

use common::TempRepo;
use komrade_core::StartSessionOpts;
use komrade_core::client::ListSessionsOpts;

#[tokio::test]
async fn list_shows_pty_up_for_live_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    client
        .start_session("live pty", StartSessionOpts::default())
        .expect("Failed to start session");

    let entries = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list");

    assert_eq!(entries.len(), 1);
    let pty_check = entries[0]
        .checks
        .iter()
        .find(|c| c.check_id == "pty")
        .expect("pty check should exist");

    assert_eq!(
        pty_check.value,
        komrade_core::status::StatusValue::Text("up".to_string())
    );
}

#[tokio::test]
async fn list_shows_pty_down_for_dead_session() {
    let repo = TempRepo::new();
    let client = repo.client().build();

    let result = client
        .start_session("dead pty", StartSessionOpts::default())
        .expect("Failed to start session");

    // Kill the PTY
    client
        .pty()
        .unwrap()
        .mark_dead(&result.session.resolve_pty_socket());

    let entries = client
        .list_sessions(ListSessionsOpts::default())
        .await
        .expect("Failed to list");

    assert_eq!(entries.len(), 1);
    let pty_check = entries[0]
        .checks
        .iter()
        .find(|c| c.check_id == "pty")
        .expect("pty check should exist");

    assert_eq!(
        pty_check.value,
        komrade_core::status::StatusValue::Text("down".to_string())
    );
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-core list_shows_pty`
Expected: FAIL — no `pty` check in results

- [ ] **Step 3: Implement PTY check in `list_sessions`**

In `komrade-core/src/client/list.rs`, add the PTY liveness check **synchronously** after the async diff checks resolve. The check runs in the main task since it's a fast local operation.

After the `for (session, handle)` loop that builds `entries`, add:

```rust
// Run PTY liveness checks synchronously (fast local operation)
if let Some(pty_backend) = context.pty() {
    for entry in &mut entries {
        if entry.session.is_stale() {
            continue;
        }
        let socket = entry.session.resolve_pty_socket();
        let (status, value) = if !socket.exists() {
            (CheckStatus::Error, "down".to_string())
        } else {
            match pty_backend.connect(&socket) {
                Ok(pty) => match pty.is_alive() {
                    Ok(true) => (CheckStatus::Ok, "up".to_string()),
                    _ => {
                        // Zombie socket — clean up
                        let _ = std::fs::remove_file(socket.path());
                        (CheckStatus::Error, "down".to_string())
                    }
                },
                Err(_) => {
                    // Socket file exists but can't connect — zombie
                    let _ = std::fs::remove_file(socket.path());
                    (CheckStatus::Error, "down".to_string())
                }
            }
        };
        entry.checks.push(CheckResult {
            check_id: "pty".to_string(),
            status,
            value: StatusValue::Text(value),
        });
    }
}
```

Add necessary imports at the top of the file: `use komrade_pty::{Pty, PtyBackend};`

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p komrade-core list_shows_pty`
Expected: PASS

- [ ] **Step 5: Run all tests**

Run: `cargo test`
Expected: all pass

- [ ] **Step 6: Run clippy**

Run: `cargo clippy`
Expected: no new warnings

- [ ] **Step 7: Commit**

```bash
git add komrade-core/src/client/list.rs komrade-core/tests/list_sessions_pty.rs
git commit -m "feat(list): add PTY liveness check (up/down) column"
```

---

### Task 7: Final verification

- [ ] **Step 1: Run full test suite**

Run: `cargo test`
Expected: all pass

- [ ] **Step 2: Run clippy**

Run: `cargo clippy`
Expected: no warnings

- [ ] **Step 3: Run fmt**

Run: `cargo fmt`
Expected: no changes (or apply them)

- [ ] **Step 4: Build**

Run: `cargo build`
Expected: success

- [ ] **Step 5: Final commit if any formatting changes**

```bash
cargo fmt
git add -A
git commit -m "style: cargo fmt"
```
