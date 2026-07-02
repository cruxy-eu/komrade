# SessionId in komrade-kernel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move the `SessionId` primitive into a new leaf crate `komrade-kernel` (pure, no `nanoid`), use it in the API spec (`id: SessionId` not `String`), and keep id generation in `komrade-core` behind a generic `Id` trait.

**Architecture:** `komrade-kernel` holds a pure `#[serde(transparent)]` `SessionId` newtype depended on by both `komrade-core` and `komrade-api-spec`. Generation (`nanoid`) stays in `komrade-core` via `trait Id { fn generate() -> Self }` implemented for `SessionId`. The wire format is unchanged (transparent → bare string).

**Tech Stack:** Rust 2024, serde, nanoid (core only), Dioxus/WASM (console).

## Global Constraints

- Rust 2024 edition; new crate uses `version.workspace`/`edition.workspace`/`authors.workspace`/`license.workspace`/`rust-version.workspace`.
- `komrade-kernel` depends on `serde` **only** — no `nanoid`, no other deps.
- `nanoid` stays confined to `komrade-core`; it must never appear in `komrade-kernel`, `komrade-api-spec`, `komrade-api-client`, or `komrade-console`.
- `SessionId` is `#[serde(transparent)]` over a **private** `String` — construct via `From`, read via `as_str`/`Display`/`AsRef`. No `new()`, no `Default`.
- Wire format is unchanged: `SessionId` serializes as a bare JSON string.
- Generation lives only in `komrade-core` via `trait Id { fn generate() -> Self }`.
- No comments that merely narrate the code.

---

### Task 1: Create the komrade-kernel crate

**Files:**
- Create: `komrade-kernel/Cargo.toml`
- Create: `komrade-kernel/src/lib.rs`
- Modify: `Cargo.toml` (workspace root)

**Interfaces:**
- Produces: `komrade_kernel::SessionId` — `#[serde(transparent)]` newtype over a private `String`; `impl From<String>`, `impl From<&str>`, `impl AsRef<str>`, `impl Display`, `fn as_str(&self) -> &str`. Derives `Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize`. No `new()`/`Default`.

- [ ] **Step 1: Create the crate directory**

```bash
mkdir -p komrade-kernel/src
```

- [ ] **Step 2: Write `komrade-kernel/Cargo.toml`**

```toml
[package]
name = "komrade-kernel"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "Shared domain primitives for komrade"

[dependencies]
serde.workspace = true

[dev-dependencies]
serde_json = "1"
```

- [ ] **Step 3: Write the failing test in `komrade-kernel/src/lib.rs`**

Create `komrade-kernel/src/lib.rs` with the type and a serde-transparency test:

```rust
use serde::{Deserialize, Serialize};

/// Unique identifier for a session.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(String);

impl SessionId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<String> for SessionId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for SessionId {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

impl AsRef<str> for SessionId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_as_a_bare_string() {
        let id = SessionId::from("a1b2c3d4");
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, r#""a1b2c3d4""#);
        let back: SessionId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, id);
        assert_eq!(back.as_str(), "a1b2c3d4");
    }
}
```

- [ ] **Step 4: Add the crate to the workspace**

In the root `Cargo.toml`, add `"komrade-kernel"` to the `members` array (keep alphabetical: after `"komrade-git"`), and add to `[workspace.dependencies]`:

```toml
komrade-kernel = { path = "komrade-kernel" }
```

- [ ] **Step 5: Run the test**

Run: `cargo test -p komrade-kernel`
Expected: PASS — `serializes_as_a_bare_string`.

- [ ] **Step 6: Commit**

```bash
git add komrade-kernel/ Cargo.toml Cargo.lock
git commit -m "feat: add komrade-kernel crate with SessionId"
```

---

### Task 2: Adopt kernel SessionId in komrade-core; add the Id trait

**Files:**
- Modify: `komrade-core/Cargo.toml`
- Rewrite: `komrade-core/src/session/id.rs`
- Modify: `komrade-core/src/session/mod.rs`
- Modify: `komrade-core/src/prelude.rs`

**Interfaces:**
- Consumes: `komrade_kernel::SessionId`.
- Produces: `komrade_core::session::Id` (`trait Id { fn generate() -> Self; }`) with `impl Id for SessionId`. `komrade_core::prelude` re-exports both `SessionId` and `Id`. `SessionId::generate()` returns a fresh 21-char id.

- [ ] **Step 1: Add the kernel dependency**

In `komrade-core/Cargo.toml`, under `[dependencies]`, add (after `komrade-dtach.workspace = true`):

```toml
komrade-kernel.workspace = true
```

Leave `nanoid.workspace = true` in place.

- [ ] **Step 2: Rewrite `komrade-core/src/session/id.rs`**

Replace the entire file (the `SessionId` definition moves to kernel; this file now owns generation):

```rust
use komrade_kernel::SessionId;
use nanoid::nanoid;

const ID_ALPHABET: [char; 36] = [
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i',
    'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's', 't', 'u', 'v', 'w', 'x', 'y', 'z',
];

/// A generatable id. Defined here (not in kernel) because generation pulls in
/// `nanoid`; a local trait can be implemented for kernel's foreign id types.
pub trait Id {
    fn generate() -> Self;
}

impl Id for SessionId {
    fn generate() -> Self {
        SessionId::from(nanoid!(21, &ID_ALPHABET))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_produces_distinct_21_char_ids() {
        let a = SessionId::generate();
        let b = SessionId::generate();
        assert_eq!(a.as_str().len(), 21);
        assert_ne!(a, b);
    }
}
```

- [ ] **Step 3: Update `komrade-core/src/session/mod.rs` re-exports**

Change the `pub use id::SessionId;` line (near the top, currently line ~6) to re-export the kernel type and the new trait:

```rust
pub use id::Id;
pub use komrade_kernel::SessionId;
```

- [ ] **Step 4: Update the session builder to use `Id::generate`**

In `komrade-core/src/session/mod.rs`, find the builder's `build` where the id defaults (currently `id: self.id.unwrap_or_default(),`, line ~195) and change it to:

```rust
            id: self.id.unwrap_or_else(SessionId::generate),
```

`Id` is in scope via the `pub use id::Id;` added in Step 3, so `SessionId::generate` resolves.

- [ ] **Step 5: Add `Id` to the core prelude**

In `komrade-core/src/prelude.rs`, the `pub use crate::session::{ ... };` block (line ~12) lists `SessionId`. Add `Id` to that list:

```rust
pub use crate::session::{
    Id, ListOpts, Registry, RegistryError, Session, SessionBuilder, SessionId, SessionMatch,
    SessionNode, SessionStore, SessionTree,
};
```

- [ ] **Step 6: Run the tests**

Run: `cargo test -p komrade-core`
Expected: PASS, including `session::id::tests::generate_produces_distinct_21_char_ids`. No other test regresses.

- [ ] **Step 7: Commit**

```bash
git add komrade-core/ Cargo.lock
git commit -m "refactor(core): use kernel SessionId; generate via Id trait"
```

---

### Task 3: Use SessionId in komrade-api-spec

**Files:**
- Modify: `komrade-api-spec/Cargo.toml`
- Modify: `komrade-api-spec/src/session.rs`
- Modify: `komrade-api-spec/src/event.rs`
- Modify: `komrade-api-spec/src/lib.rs`

**Interfaces:**
- Consumes: `komrade_kernel::SessionId`.
- Produces: `SessionSummary { id: SessionId, branch: String, prompt: String, created_at: String, is_stale: bool }`; `Event::SessionRemoved { id: SessionId }`; `komrade_api_spec::SessionId` re-export.

- [ ] **Step 1: Add the kernel dependency**

In `komrade-api-spec/Cargo.toml`, under `[dependencies]`:

```toml
[dependencies]
serde.workspace = true
thiserror.workspace = true
komrade-kernel.workspace = true
```

- [ ] **Step 2: Update `komrade-api-spec/src/session.rs`**

Replace the file with `SessionId` as the id type (test updated; wire format is unchanged so the roundtrip still holds):

```rust
use komrade_kernel::SessionId;
use serde::{Deserialize, Serialize};

/// A session as shown in listings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: SessionId,
    pub branch: String,
    pub prompt: String,
    /// Creation time, RFC 3339.
    pub created_at: String,
    pub is_stale: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_summary_roundtrip() {
        let summary = SessionSummary {
            id: SessionId::from("a1b2c3d4"),
            branch: "feat/login".to_string(),
            prompt: "add login form".to_string(),
            created_at: "2026-06-25T14:32:00Z".to_string(),
            is_stale: false,
        };
        let json = serde_json::to_string(&summary).unwrap();
        let back: SessionSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(back, summary);
    }
}
```

- [ ] **Step 3: Update `komrade-api-spec/src/event.rs`**

Replace the file (the JSON assertion is unchanged because `SessionId` is transparent):

```rust
use komrade_kernel::SessionId;
use serde::{Deserialize, Serialize};

/// A real-time event describing a change to komrade state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A session was removed.
    SessionRemoved { id: SessionId },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_removed_roundtrip() {
        let event = Event::SessionRemoved {
            id: SessionId::from("a1b2c3d4"),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(json, r#"{"type":"session_removed","id":"a1b2c3d4"}"#);
        let back: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(back, event);
    }
}
```

- [ ] **Step 4: Re-export `SessionId` from `komrade-api-spec/src/lib.rs`**

Add the re-export (keep existing lines):

```rust
pub mod error;
pub mod event;
pub mod health;
pub mod session;

pub use error::ErrorResponse;
pub use event::Event;
pub use health::HealthResponse;
pub use komrade_kernel::SessionId;
pub use session::SessionSummary;
```

- [ ] **Step 5: Run the tests**

Run: `cargo test -p komrade-api-spec`
Expected: PASS — `session_summary_roundtrip`, `session_removed_roundtrip`.

- [ ] **Step 6: Commit**

```bash
git add komrade-api-spec/ Cargo.lock
git commit -m "feat(api-spec): use SessionId for session and event ids"
```

---

### Task 4: Wire SessionId through api-client, server adapters, and console

**Files:**
- Modify: `komrade-api-client/src/lib.rs`
- Modify: `komrade/src/server/core.rs`
- Modify: `komrade/src/server/dev.rs`
- Modify: `komrade-console/src/app/features/sessions/overview/mod.rs`

**Interfaces:**
- Consumes: `komrade_api_spec::{Event, SessionId, SessionSummary}`; core `Session.id: SessionId`.
- Produces: `komrade_api_client::SessionId` re-export; `SessionSummary`/`Event` values built with `SessionId`.

- [ ] **Step 1: Re-export `SessionId` from the api-client**

In `komrade-api-client/src/lib.rs`, extend the spec re-export (line ~13):

```rust
pub use komrade_api_spec::{Event, HealthResponse, SessionId, SessionSummary};
```

- [ ] **Step 2: Update `CoreServer` in `komrade/src/server/core.rs`**

In `summary()`, the core `session.id` is already a `SessionId`, so build the field directly. Change:

```rust
        id: session.id.as_str().to_string(),
```

to:

```rust
        id: session.id.clone(),
```

In `remove()`, the emitted event id must be a `SessionId`. Change:

```rust
            events.emit(Event::SessionRemoved { id: removed_id });
```

to:

```rust
            events.emit(Event::SessionRemoved {
                id: removed_id.into(),
            });
```

(`removed_id` is a `String`; `.into()` builds the `SessionId` field via `From<String>`.)

- [ ] **Step 3: Update `DevServer` in `komrade/src/server/dev.rs`**

Add `SessionId` to the api-spec import (currently `use komrade_api_spec::{Event, SessionSummary};`):

```rust
use komrade_api_spec::{Event, SessionId, SessionSummary};
```

In `remove()`, convert the incoming `String` id to a `SessionId` once, then compare and emit with it. Replace the body:

```rust
    fn remove(
        &self,
        id: String,
        _force: bool,
    ) -> impl Future<Output = Result<(), ServerError>> + Send {
        let id = SessionId::from(id);
        self.sessions.lock().unwrap().retain(|s| s.id != id);
        self.events.emit(Event::SessionRemoved { id });
        async move { Ok(()) }
    }
```

In `seed()`, each `SessionSummary` literal builds `id` from a `SessionId`. Change every `id: "<value>".to_string(),` to `id: SessionId::from("<value>"),` (there are three: `a1b2c3d4`, `e5f6a7b8`, `0099aabb`). Example:

```rust
        SessionSummary {
            id: SessionId::from("a1b2c3d4"),
            branch: "feat/login".to_string(),
            prompt: "add login form".to_string(),
            created_at: "2026-06-25T14:32:00Z".to_string(),
            is_stale: false,
        },
```

- [ ] **Step 4: Update the console card in `komrade-console/src/app/features/sessions/overview/mod.rs`**

In `SessionCard`, `session.id` is now a `SessionId`, but the `open`/`delete` client calls take `&str` and `Copyable` takes a `String`. Change the local binding (line ~61):

```rust
    let id = session.id.clone();
```

to:

```rust
    let id = session.id.to_string();
```

No other console change is needed: the SSE `retain(|session| session.id != id)` compares `SessionId == SessionId` (the event binds a `SessionId`), and `key: "{session.id}"` uses `Display`.

- [ ] **Step 5: Build and test the workspace**

Run: `cargo build && cargo test`
Expected: builds clean; all tests pass (39+ suites, 0 failures).

- [ ] **Step 6: Build the console for WASM**

Run: `dx build --package komrade-console --web`
Expected: `Client build completed successfully`. Confirms no `nanoid` leaked into the WASM build.

- [ ] **Step 7: Lint**

Run: `cargo clippy -p komrade-kernel -p komrade-core -p komrade-api-spec -p komrade-api-client -p komrade --all-targets`
Expected: no new warnings (pre-existing komrade-core test-helper warnings, if any, are unrelated).

- [ ] **Step 8: Commit**

```bash
git add komrade-api-client/ komrade/ komrade-console/ Cargo.lock
git commit -m "feat: thread SessionId through api-client, server, and console"
```
