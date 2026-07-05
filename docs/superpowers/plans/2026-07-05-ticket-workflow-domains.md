# Ticket & Workflow Domains Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Extract the ticket and workflow domains out of the console mock into standalone backend crates, back tickets with a Turso store behind a `TicketRepository` trait, expose both over the daemon, and connect the console stores to real data.

**Architecture:** Two pure domain crates (`komrade-ticket`, `komrade-workflow`) depend only on `komrade-kernel`. `komrade-store-sqlite` implements the `TicketRepository` port over Turso/libSQL. The `komrade` composition root is the only crate linking the domain + store crates; it adapts them to the api-server's `ServerOps` ports, converting domain types to `komrade-api-spec` wire types. The console fetches those wire types through `komrade-api-client` and feeds them into its existing stores. The kanban board UI is not touched.

**Tech Stack:** Rust 1.96 / 2024 edition, `serde`, `thiserror`, `exn`, `turso` (embedded SQLite), `axum`, `reqwest`, Dioxus 0.7.

## Global Constraints

- Rust 1.96.1, 2024 edition; workspace crates use `version.workspace`, `edition.workspace`, etc.
- Error handling: `thiserror` enums + `exn` chaining via `or_raise()`. Never `#[from]` across modules.
- `komrade-api-spec` depends only on `serde` and `komrade-kernel` — never on the domain crates.
- `komrade-api-server` stays generic over `ServerOps`; it never depends on `komrade-core` or the domain crates.
- Domain + store crates are linked only in the `komrade` composition root.
- Unit tests in `#[cfg(test)] mod tests` at the bottom of source files.
- One sentence per line in docs and markdown.
- This slice is read-only: the console lists tickets and gets the workflow. Ticket mutations stay mocked (in-memory) in the console as they are today.

---

### Task 1: `komrade-kernel` — add `PhaseId`

**Files:**
- Modify: `komrade-kernel/src/lib.rs`

**Interfaces:**
- Produces: `komrade_kernel::PhaseId` — a transparent-string newtype with `PhaseId::new(impl Into<String>)`, `as_str(&self) -> &str`, `Display`, `From<String>`, `From<&str>`, `AsRef<str>`, deriving `Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize`.

- [ ] **Step 1: Write the failing test**

Add to the `tests` module at the bottom of `komrade-kernel/src/lib.rs`:

```rust
    #[test]
    fn phase_id_serializes_as_a_bare_string() {
        let id = PhaseId::new("coding");
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, r#""coding""#);
        let back: PhaseId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, id);
        assert_eq!(back.as_str(), "coding");
    }
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-kernel phase_id`
Expected: FAIL — `cannot find type PhaseId in this scope`.

- [ ] **Step 3: Add `PhaseId`**

Append to `komrade-kernel/src/lib.rs`, before the `#[cfg(test)]` module:

```rust
/// Stable identifier for a workflow phase (e.g. `"coding"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PhaseId(String);

impl PhaseId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for PhaseId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<String> for PhaseId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for PhaseId {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

impl AsRef<str> for PhaseId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p komrade-kernel`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add komrade-kernel/src/lib.rs
git commit -m "feat(kernel): add PhaseId primitive"
```

---

### Task 2: `komrade-workflow` crate

**Files:**
- Create: `komrade-workflow/Cargo.toml`
- Create: `komrade-workflow/src/lib.rs`
- Modify: `Cargo.toml` (workspace members)

**Interfaces:**
- Consumes: `komrade_kernel::PhaseId`.
- Produces:
  - `PhaseAction { None, StartAgent { agent_ids: Vec<String> }, RunCmd { command: String } }` (derives `Clone, Debug, PartialEq, Serialize, Deserialize`).
  - `Phase { id: PhaseId, name: String, action: PhaseAction, auto_play: bool }`.
  - `Workflow { phases: Vec<Phase> }` with `Workflow::default_workflow() -> Workflow` and `phase(&self, id: &PhaseId) -> Option<&Phase>`.

- [ ] **Step 1: Add the crate to the workspace members**

In the root `Cargo.toml`, add `"komrade-workflow",` to the `members` array (keep alphabetical order — after `komrade-tmux-layout`).

- [ ] **Step 2: Create `komrade-workflow/Cargo.toml`**

```toml
[package]
name = "komrade-workflow"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "The workflow domain for komrade: ordered phases a ticket moves through"

[dependencies]
komrade-kernel.workspace = true
serde.workspace = true

[dev-dependencies]
serde_json = "1"
```

- [ ] **Step 3: Write the failing tests**

Create `komrade-workflow/src/lib.rs` with the tests first (the types come in Step 5):

```rust
//! The workflow domain: the ordered phases a ticket moves through.
//!
//! A [`Workflow`] owns its [`Phase`]s.
//! A phase carries the behavior of being in it — the [`PhaseAction`] that runs
//! when a ticket plays, and whether entering it auto-plays.

use komrade_kernel::PhaseId;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_workflow_has_phases_and_lookup_works() {
        let wf = Workflow::default_workflow();
        assert_eq!(wf.phases.len(), 5);
        assert_eq!(wf.phase(&PhaseId::new("coding")).unwrap().name, "Coding");
        assert!(wf.phase(&PhaseId::new("coding")).unwrap().auto_play);
        assert!(wf.phase(&PhaseId::new("missing")).is_none());
    }

    #[test]
    fn coding_phase_starts_an_agent() {
        let wf = Workflow::default_workflow();
        let coding = wf.phase(&PhaseId::new("coding")).unwrap();
        assert_eq!(
            coding.action,
            PhaseAction::StartAgent {
                agent_ids: vec!["architect".into()]
            }
        );
    }
}
```

- [ ] **Step 4: Run tests to verify they fail**

Run: `cargo test -p komrade-workflow`
Expected: FAIL — `cannot find type Workflow`.

- [ ] **Step 5: Add the domain types**

Insert between the `use` lines and the `#[cfg(test)]` module in `komrade-workflow/src/lib.rs`:

```rust
/// What playing a ticket in a phase does.
///
/// This is the extension seam: new phase behaviors are new variants.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PhaseAction {
    /// Playing does nothing but mark the ticket running.
    None,
    /// Start an agent session for the ticket, using the given agents.
    StartAgent { agent_ids: Vec<String> },
    /// Run a shell command (tests are just a command).
    RunCmd { command: String },
}

/// A single phase in a [`Workflow`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Phase {
    pub id: PhaseId,
    pub name: String,
    pub action: PhaseAction,
    /// When true, a ticket dropped into this phase starts playing immediately.
    pub auto_play: bool,
}

/// An ordered set of phases a ticket flows through.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    pub phases: Vec<Phase>,
}

impl Workflow {
    /// The hardcoded default workflow.
    ///
    /// Phases are hardcoded but fully modeled, so extending a board is a data
    /// change (add a `Phase`) rather than a code change.
    pub fn default_workflow() -> Self {
        Self {
            phases: vec![
                Phase {
                    id: PhaseId::new("backlog"),
                    name: "Backlog".into(),
                    action: PhaseAction::None,
                    auto_play: false,
                },
                Phase {
                    id: PhaseId::new("ready"),
                    name: "Ready".into(),
                    action: PhaseAction::None,
                    auto_play: false,
                },
                Phase {
                    id: PhaseId::new("coding"),
                    name: "Coding".into(),
                    action: PhaseAction::StartAgent {
                        agent_ids: vec!["architect".into()],
                    },
                    auto_play: true,
                },
                Phase {
                    id: PhaseId::new("testing"),
                    name: "Testing".into(),
                    action: PhaseAction::RunCmd {
                        command: "cargo test".into(),
                    },
                    auto_play: true,
                },
                Phase {
                    id: PhaseId::new("done"),
                    name: "Done".into(),
                    action: PhaseAction::None,
                    auto_play: false,
                },
            ],
        }
    }

    /// Look up a phase by id.
    pub fn phase(&self, id: &PhaseId) -> Option<&Phase> {
        self.phases.iter().find(|p| &p.id == id)
    }
}
```

- [ ] **Step 6: Run tests to verify they pass**

Run: `cargo test -p komrade-workflow`
Expected: PASS (2 tests).

- [ ] **Step 7: Commit**

```bash
git add Cargo.toml komrade-workflow
git commit -m "feat(workflow): add workflow domain crate"
```

---

### Task 3: `komrade-ticket` crate

**Files:**
- Create: `komrade-ticket/Cargo.toml`
- Create: `komrade-ticket/src/lib.rs`
- Create: `komrade-ticket/src/repository.rs`
- Modify: `Cargo.toml` (workspace members)

**Interfaces:**
- Consumes: `komrade_kernel::{TicketId, PhaseId}`.
- Produces:
  - `TicketState { Idle, Running, Paused }` with `is_running(self) -> bool` (derives `Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize`).
  - `Ticket { id: TicketId, phase: PhaseId, title: String, description: String, state: TicketState }` (derives `Clone, Debug, PartialEq, Serialize, Deserialize`).
  - `TicketRepositoryError` — a `thiserror` enum with at least `Backend` and `NotFound` variants.
  - `TicketRepository` trait (methods return `impl Future<Output = Result<_, TicketRepositoryError>> + Send`): `list`, `get(&TicketId)`, `create(Ticket)`, `move_to(&TicketId, PhaseId)`, `set_state(&TicketId, TicketState)`, `remove(&TicketId)`.

- [ ] **Step 1: Add the crate to the workspace members**

In the root `Cargo.toml`, add `"komrade-ticket",` to `members` (after `komrade-tmux-layout`, keep alphabetical).

- [ ] **Step 2: Create `komrade-ticket/Cargo.toml`**

```toml
[package]
name = "komrade-ticket"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "The ticket domain for komrade: units of work placed in a workflow phase"

[dependencies]
komrade-kernel.workspace = true
serde.workspace = true
thiserror.workspace = true

[dev-dependencies]
serde_json = "1"
```

- [ ] **Step 3: Write the failing test**

Create `komrade-ticket/src/lib.rs`:

```rust
//! The ticket domain: standalone units of work placed in a workflow phase.
//!
//! A ticket is intentionally minimal — no attached session, no workspace.
//! Its `state` is a run-state that will later be derived from an attached agent
//! session rather than stored directly.

pub mod repository;

pub use komrade_kernel::{PhaseId, TicketId};
pub use repository::{TicketRepository, TicketRepositoryError};

use serde::{Deserialize, Serialize};

/// Run-state of a ticket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TicketState {
    Idle,
    Running,
    Paused,
}

impl TicketState {
    pub fn is_running(self) -> bool {
        matches!(self, TicketState::Running)
    }
}

/// A single ticket.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    pub id: TicketId,
    /// Which workflow phase the ticket sits in.
    pub phase: PhaseId,
    pub title: String,
    /// Free text; a future agent session's prompt draws from this.
    pub description: String,
    pub state: TicketState,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_state_running_predicate() {
        assert!(TicketState::Running.is_running());
        assert!(!TicketState::Idle.is_running());
        assert!(!TicketState::Paused.is_running());
    }

    #[test]
    fn ticket_roundtrips_through_json() {
        let ticket = Ticket {
            id: TicketId::from("seed-1"),
            phase: PhaseId::new("backlog"),
            title: "Add dark mode".into(),
            description: "Respect the system preference.".into(),
            state: TicketState::Idle,
        };
        let json = serde_json::to_string(&ticket).unwrap();
        let back: Ticket = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ticket);
    }
}
```

- [ ] **Step 4: Create the repository port**

Create `komrade-ticket/src/repository.rs`:

```rust
//! The persistence port for tickets.
//!
//! The domain owns the trait; storage backends (e.g. `komrade-store-sqlite`)
//! implement it. Methods return `impl Future + Send` to match the codebase's
//! established async-trait style and to keep the futures usable behind the
//! api-server's `+ Send` handler bounds.

use std::future::Future;

use komrade_kernel::{PhaseId, TicketId};

use crate::{Ticket, TicketState};

/// An error raised by a [`TicketRepository`].
#[derive(Debug, thiserror::Error)]
pub enum TicketRepositoryError {
    /// The storage backend failed (I/O, query, decode).
    #[error("ticket store backend error: {0}")]
    Backend(String),

    /// No ticket with the given id exists.
    #[error("ticket not found")]
    NotFound,
}

/// Storage of tickets.
pub trait TicketRepository: Send + Sync {
    /// Every ticket, unordered.
    fn list(&self) -> impl Future<Output = Result<Vec<Ticket>, TicketRepositoryError>> + Send;

    /// One ticket by id, if present.
    fn get(
        &self,
        id: &TicketId,
    ) -> impl Future<Output = Result<Option<Ticket>, TicketRepositoryError>> + Send;

    /// Insert a new ticket.
    fn create(
        &self,
        ticket: Ticket,
    ) -> impl Future<Output = Result<(), TicketRepositoryError>> + Send;

    /// Move a ticket into a different phase.
    fn move_to(
        &self,
        id: &TicketId,
        phase: PhaseId,
    ) -> impl Future<Output = Result<(), TicketRepositoryError>> + Send;

    /// Set a ticket's run-state.
    fn set_state(
        &self,
        id: &TicketId,
        state: TicketState,
    ) -> impl Future<Output = Result<(), TicketRepositoryError>> + Send;

    /// Delete a ticket.
    fn remove(
        &self,
        id: &TicketId,
    ) -> impl Future<Output = Result<(), TicketRepositoryError>> + Send;
}
```

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p komrade-ticket`
Expected: PASS (2 tests). The crate compiles, proving the trait is well-formed.

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml komrade-ticket
git commit -m "feat(ticket): add ticket domain crate with TicketRepository port"
```

---

### Task 4: `komrade-store-sqlite` crate

**Files:**
- Create: `komrade-store-sqlite/Cargo.toml`
- Create: `komrade-store-sqlite/src/lib.rs`
- Modify: `Cargo.toml` (workspace members + `turso` in `[workspace.dependencies]`)

**Interfaces:**
- Consumes: `komrade_ticket::{Ticket, TicketState, TicketId, PhaseId, TicketRepository, TicketRepositoryError}`.
- Produces: `SqliteTicketRepository` with `SqliteTicketRepository::open(path: &str) -> Result<Self, TicketRepositoryError>` (creates the `tickets` table) implementing `TicketRepository`.

- [ ] **Step 1: Add `turso` to the workspace and the crate to members**

In the root `Cargo.toml`:
- Add `"komrade-store-sqlite",` to `members`.
- Add `turso` under `[workspace.dependencies]`. Resolve the current version at build time with `cargo add`, so do not hand-write a version yet — Step 2 uses `cargo add` which fills it in.

- [ ] **Step 2: Create `komrade-store-sqlite/Cargo.toml` and pin `turso`**

Create `komrade-store-sqlite/Cargo.toml`:

```toml
[package]
name = "komrade-store-sqlite"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "Turso/libSQL-backed TicketRepository for komrade"

[dependencies]
komrade-ticket.workspace = true
komrade-kernel.workspace = true

[dev-dependencies]
tokio = { workspace = true, features = ["rt", "macros"] }
```

Add `komrade-ticket` and `komrade-kernel` to `[workspace.dependencies]` in the root `Cargo.toml` if not already present (mirror the existing `path`/`version` style used by the other `komrade-*` workspace deps).

Then add `turso` to this crate, letting cargo resolve the latest version:

```bash
cargo add turso -p komrade-store-sqlite
```

Move the resolved `turso = "X.Y"` line into `[workspace.dependencies]` in the root `Cargo.toml` and replace it in `komrade-store-sqlite/Cargo.toml` with `turso.workspace = true`.

- [ ] **Step 3: Write the failing test**

Create `komrade-store-sqlite/src/lib.rs` with the module doc, imports, and the test module (implementation follows in Step 5):

```rust
//! A [`TicketRepository`] backed by an embedded Turso (libSQL/SQLite) database.
//!
//! Tickets live in a single `tickets` table with every column stored as TEXT;
//! `state` is a lowercase string (`idle` / `running` / `paused`).

use komrade_kernel::{PhaseId, TicketId};
use komrade_ticket::{Ticket, TicketRepository, TicketRepositoryError, TicketState};
use turso::{Builder, Connection};

#[cfg(test)]
mod tests {
    use super::*;

    async fn seeded() -> SqliteTicketRepository {
        let repo = SqliteTicketRepository::open(":memory:").await.unwrap();
        repo.create(Ticket {
            id: TicketId::from("t1"),
            phase: PhaseId::new("backlog"),
            title: "First".into(),
            description: "desc".into(),
            state: TicketState::Idle,
        })
        .await
        .unwrap();
        repo
    }

    #[tokio::test]
    async fn create_then_list_and_get() {
        let repo = seeded().await;
        let all = repo.list().await.unwrap();
        assert_eq!(all.len(), 1);
        let got = repo.get(&TicketId::from("t1")).await.unwrap().unwrap();
        assert_eq!(got.title, "First");
        assert_eq!(got.phase, PhaseId::new("backlog"));
        assert_eq!(got.state, TicketState::Idle);
    }

    #[tokio::test]
    async fn get_missing_is_none() {
        let repo = seeded().await;
        assert!(repo.get(&TicketId::from("nope")).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn move_to_changes_phase() {
        let repo = seeded().await;
        repo.move_to(&TicketId::from("t1"), PhaseId::new("coding"))
            .await
            .unwrap();
        let got = repo.get(&TicketId::from("t1")).await.unwrap().unwrap();
        assert_eq!(got.phase, PhaseId::new("coding"));
    }

    #[tokio::test]
    async fn set_state_changes_state() {
        let repo = seeded().await;
        repo.set_state(&TicketId::from("t1"), TicketState::Running)
            .await
            .unwrap();
        let got = repo.get(&TicketId::from("t1")).await.unwrap().unwrap();
        assert_eq!(got.state, TicketState::Running);
    }

    #[tokio::test]
    async fn remove_deletes() {
        let repo = seeded().await;
        repo.remove(&TicketId::from("t1")).await.unwrap();
        assert!(repo.list().await.unwrap().is_empty());
    }
}
```

- [ ] **Step 4: Run tests to verify they fail**

Run: `cargo test -p komrade-store-sqlite`
Expected: FAIL — `cannot find type SqliteTicketRepository`.

- [ ] **Step 5: Implement `SqliteTicketRepository`**

Insert between the `use` lines and the `#[cfg(test)]` module in `komrade-store-sqlite/src/lib.rs`:

```rust
/// A ticket store over an embedded Turso database.
pub struct SqliteTicketRepository {
    conn: Connection,
}

impl SqliteTicketRepository {
    /// Open (or create) the database at `path` and ensure the schema exists.
    ///
    /// Pass `":memory:"` for an ephemeral database (used in tests).
    pub async fn open(path: &str) -> Result<Self, TicketRepositoryError> {
        let db = Builder::new_local(path)
            .build()
            .await
            .map_err(backend)?;
        let conn = db.connect().map_err(backend)?;
        conn.execute(
            r#"CREATE TABLE IF NOT EXISTS tickets (
                id          TEXT PRIMARY KEY,
                phase       TEXT NOT NULL,
                title       TEXT NOT NULL,
                description TEXT NOT NULL,
                state       TEXT NOT NULL
            )"#,
            (),
        )
        .await
        .map_err(backend)?;
        Ok(Self { conn })
    }
}

impl TicketRepository for SqliteTicketRepository {
    async fn list(&self) -> Result<Vec<Ticket>, TicketRepositoryError> {
        let mut rows = self
            .conn
            .query(
                "SELECT id, phase, title, description, state FROM tickets",
                (),
            )
            .await
            .map_err(backend)?;
        let mut tickets = Vec::new();
        while let Some(row) = rows.next().await.map_err(backend)? {
            tickets.push(row_to_ticket(&row)?);
        }
        Ok(tickets)
    }

    async fn get(&self, id: &TicketId) -> Result<Option<Ticket>, TicketRepositoryError> {
        let mut rows = self
            .conn
            .query(
                "SELECT id, phase, title, description, state FROM tickets WHERE id = ?1",
                [id.as_str()],
            )
            .await
            .map_err(backend)?;
        match rows.next().await.map_err(backend)? {
            Some(row) => Ok(Some(row_to_ticket(&row)?)),
            None => Ok(None),
        }
    }

    async fn create(&self, ticket: Ticket) -> Result<(), TicketRepositoryError> {
        self.conn
            .execute(
                "INSERT INTO tickets (id, phase, title, description, state) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (
                    ticket.id.as_str().to_string(),
                    ticket.phase.as_str().to_string(),
                    ticket.title,
                    ticket.description,
                    state_to_str(ticket.state).to_string(),
                ),
            )
            .await
            .map_err(backend)?;
        Ok(())
    }

    async fn move_to(&self, id: &TicketId, phase: PhaseId) -> Result<(), TicketRepositoryError> {
        let affected = self
            .conn
            .execute(
                "UPDATE tickets SET phase = ?1 WHERE id = ?2",
                (phase.as_str().to_string(), id.as_str().to_string()),
            )
            .await
            .map_err(backend)?;
        ensure_found(affected)
    }

    async fn set_state(
        &self,
        id: &TicketId,
        state: TicketState,
    ) -> Result<(), TicketRepositoryError> {
        let affected = self
            .conn
            .execute(
                "UPDATE tickets SET state = ?1 WHERE id = ?2",
                (state_to_str(state).to_string(), id.as_str().to_string()),
            )
            .await
            .map_err(backend)?;
        ensure_found(affected)
    }

    async fn remove(&self, id: &TicketId) -> Result<(), TicketRepositoryError> {
        let affected = self
            .conn
            .execute("DELETE FROM tickets WHERE id = ?1", [id.as_str()])
            .await
            .map_err(backend)?;
        ensure_found(affected)
    }
}

/// Map any Turso error into a backend error.
fn backend(err: turso::Error) -> TicketRepositoryError {
    TicketRepositoryError::Backend(err.to_string())
}

/// `NotFound` when a write touched no rows, otherwise `Ok`.
fn ensure_found(affected: u64) -> Result<(), TicketRepositoryError> {
    if affected == 0 {
        Err(TicketRepositoryError::NotFound)
    } else {
        Ok(())
    }
}

/// Read a text column, erroring if it is missing or not text.
fn text(row: &turso::Row, idx: usize) -> Result<String, TicketRepositoryError> {
    row.get_value(idx)
        .map_err(backend)?
        .as_text()
        .cloned()
        .ok_or_else(|| TicketRepositoryError::Backend(format!("column {idx} is not text")))
}

/// Rebuild a [`Ticket`] from a result row.
fn row_to_ticket(row: &turso::Row) -> Result<Ticket, TicketRepositoryError> {
    Ok(Ticket {
        id: TicketId::from(text(row, 0)?),
        phase: PhaseId::from(text(row, 1)?),
        title: text(row, 2)?,
        description: text(row, 3)?,
        state: state_from_str(&text(row, 4)?)?,
    })
}

fn state_to_str(state: TicketState) -> &'static str {
    match state {
        TicketState::Idle => "idle",
        TicketState::Running => "running",
        TicketState::Paused => "paused",
    }
}

fn state_from_str(s: &str) -> Result<TicketState, TicketRepositoryError> {
    match s {
        "idle" => Ok(TicketState::Idle),
        "running" => Ok(TicketState::Running),
        "paused" => Ok(TicketState::Paused),
        other => Err(TicketRepositoryError::Backend(format!(
            "unknown ticket state {other:?}"
        ))),
    }
}
```

If `turso`'s param binding rejects a mixed-type tuple (all our values are `String`, so this should be accepted), fall back to passing `turso::Value::Text(...)` explicitly. The row/value accessors (`row.get_value(i)?`, `Value::as_text() -> Option<&String>`) match the verified `turso` 0.x API.

- [ ] **Step 6: Run tests to verify they pass**

Run: `cargo test -p komrade-store-sqlite`
Expected: PASS (5 tests).

- [ ] **Step 7: Commit**

```bash
git add Cargo.toml komrade-store-sqlite
git commit -m "feat(store-sqlite): add Turso-backed TicketRepository"
```

---

### Task 5: `komrade-api-spec` — ticket & workflow wire types

**Files:**
- Create: `komrade-api-spec/src/ticket.rs`
- Create: `komrade-api-spec/src/workflow.rs`
- Modify: `komrade-api-spec/src/lib.rs`

**Interfaces:**
- Consumes: `komrade_kernel::{TicketId, PhaseId}`.
- Produces (all `Debug, Clone, PartialEq, Serialize, Deserialize`):
  - `TicketStateDto { Idle, Running, Paused }` with `is_running(&self) -> bool`.
  - `TicketSummary { id: TicketId, phase: PhaseId, title: String, description: String, state: TicketStateDto }`.
  - `PhaseActionDto { None, StartAgent { agent_ids: Vec<String> }, RunCmd { command: String } }`.
  - `PhaseView { id: PhaseId, name: String, action: PhaseActionDto, auto_play: bool }`.
  - `WorkflowView { phases: Vec<PhaseView> }`.
  - Re-exports at crate root: `PhaseId`, `TicketSummary`, `TicketStateDto`, `WorkflowView`, `PhaseView`, `PhaseActionDto`.

- [ ] **Step 1: Write the failing tests**

Create `komrade-api-spec/src/ticket.rs`:

```rust
use komrade_kernel::{PhaseId, TicketId};
use serde::{Deserialize, Serialize};

/// A ticket's run-state on the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TicketStateDto {
    Idle,
    Running,
    Paused,
}

impl TicketStateDto {
    pub fn is_running(&self) -> bool {
        matches!(self, TicketStateDto::Running)
    }
}

/// A ticket as shown in listings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TicketSummary {
    pub id: TicketId,
    pub phase: PhaseId,
    pub title: String,
    pub description: String,
    pub state: TicketStateDto,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_summary_roundtrip() {
        let summary = TicketSummary {
            id: TicketId::from("seed-1"),
            phase: PhaseId::new("backlog"),
            title: "Add dark mode".into(),
            description: "Respect the system preference.".into(),
            state: TicketStateDto::Idle,
        };
        let json = serde_json::to_string(&summary).unwrap();
        let back: TicketSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(back, summary);
    }
}
```

Create `komrade-api-spec/src/workflow.rs`:

```rust
use komrade_kernel::PhaseId;
use serde::{Deserialize, Serialize};

/// What playing a ticket in a phase does, on the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PhaseActionDto {
    None,
    StartAgent { agent_ids: Vec<String> },
    RunCmd { command: String },
}

/// A workflow phase as shown to the console.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhaseView {
    pub id: PhaseId,
    pub name: String,
    pub action: PhaseActionDto,
    pub auto_play: bool,
}

/// The ordered phases a ticket flows through.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowView {
    pub phases: Vec<PhaseView>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workflow_view_roundtrip() {
        let view = WorkflowView {
            phases: vec![PhaseView {
                id: PhaseId::new("coding"),
                name: "Coding".into(),
                action: PhaseActionDto::StartAgent {
                    agent_ids: vec!["architect".into()],
                },
                auto_play: true,
            }],
        };
        let json = serde_json::to_string(&view).unwrap();
        let back: WorkflowView = serde_json::from_str(&json).unwrap();
        assert_eq!(back, view);
    }
}
```

- [ ] **Step 2: Wire the modules into the crate root**

Edit `komrade-api-spec/src/lib.rs` to add the modules and re-exports. The result:

```rust
pub mod error;
pub mod event;
pub mod health;
pub mod session;
pub mod ticket;
pub mod workflow;

pub use error::ErrorResponse;
pub use event::Event;
pub use health::HealthResponse;
pub use komrade_kernel::{PhaseId, SessionId, TicketId};
pub use session::SessionSummary;
pub use ticket::{TicketStateDto, TicketSummary};
pub use workflow::{PhaseActionDto, PhaseView, WorkflowView};
```

(Confirm `komrade-api-spec/Cargo.toml` has `serde_json` as a dev-dependency; the existing session tests already rely on it, so no change needed.)

- [ ] **Step 3: Run tests to verify they pass**

Run: `cargo test -p komrade-api-spec`
Expected: PASS (existing tests + `ticket_summary_roundtrip` + `workflow_view_roundtrip`).

- [ ] **Step 4: Commit**

```bash
git add komrade-api-spec
git commit -m "feat(api-spec): add ticket and workflow wire types"
```

---

### Task 6: `komrade-api-server` — ops ports & routes

**Files:**
- Create: `komrade-api-server/src/ops/tickets.rs`
- Create: `komrade-api-server/src/ops/workflow.rs`
- Create: `komrade-api-server/src/routes/tickets.rs`
- Create: `komrade-api-server/src/routes/workflow.rs`
- Modify: `komrade-api-server/src/ops/mod.rs`
- Modify: `komrade-api-server/src/routes/mod.rs`
- Modify: `komrade-api-server/src/lib.rs`

**Interfaces:**
- Consumes: `komrade_api_spec::{TicketSummary, WorkflowView}`, `crate::ServerError`.
- Produces:
  - `TicketsOps` trait: `list(&self) -> impl Future<Output = Result<Vec<TicketSummary>, ServerError>> + Send`.
  - `WorkflowOps` trait: `get(&self) -> impl Future<Output = Result<WorkflowView, ServerError>> + Send`.
  - `ServerOps` gains `type Tickets: TicketsOps; fn tickets(&self) -> &Self::Tickets;` and `type Workflow: WorkflowOps; fn workflow(&self) -> &Self::Workflow;`.
  - Routes `GET /api/tickets` and `GET /api/workflow`.

- [ ] **Step 1: Add the ops traits**

Create `komrade-api-server/src/ops/tickets.rs`:

```rust
use std::future::Future;

use komrade_api_spec::TicketSummary;

use crate::ServerError;

/// Ticket-related operations exposed by the API.
pub trait TicketsOps: Send + Sync {
    /// List all tickets.
    fn list(&self) -> impl Future<Output = Result<Vec<TicketSummary>, ServerError>> + Send;
}
```

Create `komrade-api-server/src/ops/workflow.rs`:

```rust
use std::future::Future;

use komrade_api_spec::WorkflowView;

use crate::ServerError;

/// Workflow-related operations exposed by the API.
pub trait WorkflowOps: Send + Sync {
    /// Get the (currently hardcoded) workflow.
    fn get(&self) -> impl Future<Output = Result<WorkflowView, ServerError>> + Send;
}
```

- [ ] **Step 2: Extend `ServerOps`**

Edit `komrade-api-server/src/ops/mod.rs`:

```rust
//! The operations the HTTP API exposes, grouped by domain.
//!
//! [`ServerOps`] is the root port; each domain hangs off it as a sub-namespace
//! (e.g. `ops.sessions().list()`), mirroring `komrade-api-client`'s
//! `client.sessions().list()` and core's `Client` accessors.
//!
//! Implemented by composition adapters in the `komrade` crate. The server stays
//! generic over these ports and never depends on `komrade-core`.

pub mod sessions;
pub mod tickets;
pub mod workflow;

use komrade_api_spec::Event;
use tokio::sync::broadcast;

pub use sessions::SessionsOps;
pub use tickets::TicketsOps;
pub use workflow::WorkflowOps;

/// Root port describing the API's domains.
pub trait ServerOps: Send + Sync + 'static {
    type Sessions: SessionsOps;
    type Tickets: TicketsOps;
    type Workflow: WorkflowOps;

    /// Session-related operations.
    fn sessions(&self) -> &Self::Sessions;

    /// Ticket-related operations.
    fn tickets(&self) -> &Self::Tickets;

    /// Workflow-related operations.
    fn workflow(&self) -> &Self::Workflow;

    /// Subscribe to the real-time event stream (for SSE).
    fn subscribe(&self) -> broadcast::Receiver<Event>;
}
```

- [ ] **Step 3: Add the route handlers**

Create `komrade-api-server/src/routes/tickets.rs`:

```rust
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use komrade_api_spec::TicketSummary;

use crate::ops::TicketsOps;
use crate::{ServerError, ServerOps};

/// `GET /api/tickets` — list all tickets.
pub async fn list<S: ServerOps>(
    State(ops): State<Arc<S>>,
) -> Result<Json<Vec<TicketSummary>>, ServerError> {
    let tickets = ops.tickets().list().await?;
    Ok(Json(tickets))
}

#[cfg(test)]
mod tests {
    use crate::{TestOps, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use komrade_api_spec::TicketSummary;
    use std::sync::Arc;
    use tower::ServiceExt;

    #[tokio::test]
    async fn tickets_returns_json_list() {
        let app = router(Arc::new(TestOps::default()));
        let resp = app
            .oneshot(Request::get("/api/tickets").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let tickets: Vec<TicketSummary> = serde_json::from_slice(&body).unwrap();
        assert!(tickets.is_empty());
    }
}
```

Create `komrade-api-server/src/routes/workflow.rs`:

```rust
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use komrade_api_spec::WorkflowView;

use crate::ops::WorkflowOps;
use crate::{ServerError, ServerOps};

/// `GET /api/workflow` — get the workflow.
pub async fn get<S: ServerOps>(
    State(ops): State<Arc<S>>,
) -> Result<Json<WorkflowView>, ServerError> {
    let workflow = ops.workflow().get().await?;
    Ok(Json(workflow))
}
```

Edit `komrade-api-server/src/routes/mod.rs`:

```rust
pub mod events;
pub mod health;
pub mod sessions;
pub mod tickets;
pub mod workflow;
```

- [ ] **Step 4: Register routes and re-exports, and update `TestOps`**

Edit `komrade-api-server/src/lib.rs`:

Add the routes inside `router` (after the sessions routes, before `.with_state(ops)`):

```rust
        .route("/tickets", get(routes::tickets::list::<S>))
        .route("/workflow", get(routes::workflow::get::<S>))
```

Extend the `pub use` line:

```rust
pub use ops::{ServerOps, SessionsOps, TicketsOps, WorkflowOps};
```

Update the `test_support` module so `TestOps` satisfies the new `ServerOps` bounds. Add imports at the top of the module:

```rust
    use komrade_api_spec::{TicketSummary, WorkflowView};
```

Add two zero-sized op structs and their impls, and wire them into `TestOps`:

```rust
    #[derive(Default)]
    pub(crate) struct TestTickets;

    #[derive(Default)]
    pub(crate) struct TestWorkflow;

    impl TicketsOps for TestTickets {
        #[allow(clippy::manual_async_fn)]
        fn list(
            &self,
        ) -> impl std::future::Future<Output = Result<Vec<TicketSummary>, ServerError>> + Send
        {
            async { Ok(Vec::new()) }
        }
    }

    impl WorkflowOps for TestWorkflow {
        #[allow(clippy::manual_async_fn)]
        fn get(
            &self,
        ) -> impl std::future::Future<Output = Result<WorkflowView, ServerError>> + Send {
            async { Ok(WorkflowView { phases: Vec::new() }) }
        }
    }
```

Extend the `TestOps` struct and its `ServerOps` impl:

```rust
    #[derive(Default)]
    pub(crate) struct TestOps {
        sessions: TestSessions,
        tickets: TestTickets,
        workflow: TestWorkflow,
    }

    impl ServerOps for TestOps {
        type Sessions = TestSessions;
        type Tickets = TestTickets;
        type Workflow = TestWorkflow;

        fn sessions(&self) -> &TestSessions {
            &self.sessions
        }

        fn tickets(&self) -> &TestTickets {
            &self.tickets
        }

        fn workflow(&self) -> &TestWorkflow {
            &self.workflow
        }

        fn subscribe(&self) -> tokio::sync::broadcast::Receiver<komrade_api_spec::Event> {
            tokio::sync::broadcast::channel(1).1
        }
    }
```

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p komrade-api-server`
Expected: PASS (existing sessions/health tests + `tickets_returns_json_list`).

Note: the `komrade` crate will not compile until Task 7 updates its `ServerOps` impls. Verify only this crate here with `-p`.

- [ ] **Step 6: Commit**

```bash
git add komrade-api-server
git commit -m "feat(api-server): add tickets and workflow ops and routes"
```

---

### Task 7: `komrade` composition root — wire domain into ops

**Files:**
- Modify: `komrade/Cargo.toml`
- Modify: `komrade/src/server/core.rs`
- Modify: `komrade/src/server/dev.rs`
- Modify: `komrade/src/bin/boris.rs`
- Create: `komrade/src/server/convert.rs`
- Modify: `komrade/src/server/mod.rs`

**Interfaces:**
- Consumes: `komrade_ticket::{Ticket, TicketState, TicketRepository}`, `komrade_store_sqlite::SqliteTicketRepository`, `komrade_workflow::{Workflow, Phase, PhaseAction}`, `komrade_api_spec::{TicketSummary, TicketStateDto, WorkflowView, PhaseView, PhaseActionDto}`, `komrade_api_server::{TicketsOps, WorkflowOps}`.
- Produces: `CoreServer`/`DevServer` implement the extended `ServerOps` (tickets + workflow). `boris` opens a Turso database.

- [ ] **Step 1: Add dependencies**

Add to `komrade/Cargo.toml` `[dependencies]`:

```toml
komrade-ticket.workspace = true
komrade-workflow.workspace = true
komrade-store-sqlite.workspace = true
```

Ensure these three appear in `[workspace.dependencies]` in the root `Cargo.toml` (add any missing, mirroring the existing `komrade-*` entries).

- [ ] **Step 2: Add the domain→wire conversions**

Create `komrade/src/server/convert.rs`:

```rust
//! Domain → wire projections for the API composition root.

use komrade_api_spec::{
    PhaseActionDto, PhaseView, TicketStateDto, TicketSummary, WorkflowView,
};
use komrade_ticket::{Ticket, TicketState};
use komrade_workflow::{Phase, PhaseAction, Workflow};

/// Project a domain [`Ticket`] onto the wire [`TicketSummary`].
pub fn ticket_summary(ticket: Ticket) -> TicketSummary {
    TicketSummary {
        id: ticket.id,
        phase: ticket.phase,
        title: ticket.title,
        description: ticket.description,
        state: ticket_state(ticket.state),
    }
}

fn ticket_state(state: TicketState) -> TicketStateDto {
    match state {
        TicketState::Idle => TicketStateDto::Idle,
        TicketState::Running => TicketStateDto::Running,
        TicketState::Paused => TicketStateDto::Paused,
    }
}

/// Project the domain [`Workflow`] onto the wire [`WorkflowView`].
pub fn workflow_view(workflow: Workflow) -> WorkflowView {
    WorkflowView {
        phases: workflow.phases.into_iter().map(phase_view).collect(),
    }
}

fn phase_view(phase: Phase) -> PhaseView {
    PhaseView {
        id: phase.id,
        name: phase.name,
        action: phase_action(phase.action),
        auto_play: phase.auto_play,
    }
}

fn phase_action(action: PhaseAction) -> PhaseActionDto {
    match action {
        PhaseAction::None => PhaseActionDto::None,
        PhaseAction::StartAgent { agent_ids } => PhaseActionDto::StartAgent { agent_ids },
        PhaseAction::RunCmd { command } => PhaseActionDto::RunCmd { command },
    }
}
```

Add `mod convert;` to `komrade/src/server/mod.rs` (near the other `mod` lines).

- [ ] **Step 3: Wire the ops into `CoreServer`**

In `komrade/src/server/core.rs`:

Add imports:

```rust
use std::sync::Arc;

use komrade_api_server::{ServerError, ServerOps, SessionsOps, TicketsOps, WorkflowOps};
use komrade_api_spec::{TicketSummary, WorkflowView};
use komrade_store_sqlite::SqliteTicketRepository;
use komrade_ticket::TicketRepository;
use komrade_workflow::Workflow;

use super::convert::{ticket_summary, workflow_view};
```

Give `CoreServer` a tickets repo and a workflow unit. Change the struct and constructor:

```rust
pub struct CoreServer {
    sessions: CoreSessions,
    tickets: CoreTickets,
    workflow: CoreWorkflow,
    events: EventBus,
}

impl CoreServer {
    pub fn new(client: Client<DefaultContext>, tickets: SqliteTicketRepository) -> Self {
        let events = EventBus::new();
        Self {
            sessions: CoreSessions {
                client: Arc::new(client),
                events: events.clone(),
            },
            tickets: CoreTickets {
                repo: Arc::new(tickets),
            },
            workflow: CoreWorkflow,
            events,
        }
    }
}
```

Extend the `ServerOps` impl with the new associated types and accessors:

```rust
impl ServerOps for CoreServer {
    type Sessions = CoreSessions;
    type Tickets = CoreTickets;
    type Workflow = CoreWorkflow;

    fn sessions(&self) -> &CoreSessions {
        &self.sessions
    }

    fn tickets(&self) -> &CoreTickets {
        &self.tickets
    }

    fn workflow(&self) -> &CoreWorkflow {
        &self.workflow
    }

    fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
}
```

Add the two op adapters at the end of the file (before the `#[cfg(test)]` module):

```rust
/// Ticket operations backed by a Turso store.
pub struct CoreTickets {
    repo: Arc<SqliteTicketRepository>,
}

impl TicketsOps for CoreTickets {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<TicketSummary>, ServerError>> + Send {
        let repo = Arc::clone(&self.repo);
        async move {
            let tickets = repo
                .list()
                .await
                .map_err(|e| ServerError::internal(e.to_string()))?;
            Ok(tickets.into_iter().map(ticket_summary).collect())
        }
    }
}

/// Workflow operations — hardcoded for now.
pub struct CoreWorkflow;

impl WorkflowOps for CoreWorkflow {
    #[allow(clippy::manual_async_fn)]
    fn get(&self) -> impl Future<Output = Result<WorkflowView, ServerError>> + Send {
        async { Ok(workflow_view(Workflow::default_workflow())) }
    }
}
```

Update the `core_server_is_send_and_sync` test only if the constructor signature makes it fail to compile — it constructs no `CoreServer`, so it needs no change.

- [ ] **Step 4: Wire the ops into `DevServer`**

In `komrade/src/server/dev.rs`, mirror the structure with in-memory seed data (no Turso). Add imports:

```rust
use komrade_api_server::{ServerError, ServerOps, SessionsOps, TicketsOps, WorkflowOps};
use komrade_api_spec::{
    Event, PhaseActionDto, PhaseView, SessionId, SessionSummary, TicketStateDto, TicketSummary,
    WorkflowView,
};
```

Add `tickets: DevTickets` and `workflow: DevWorkflow` fields to `DevServer`, construct them in `new`, and extend the `ServerOps` impl exactly as in `CoreServer` (associated types `DevTickets`/`DevWorkflow`, accessors returning `&self.tickets` / `&self.workflow`).

Add the adapters and seed data:

```rust
/// Seeded ticket operations for local UI development.
pub struct DevTickets {
    tickets: Vec<TicketSummary>,
}

impl TicketsOps for DevTickets {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<TicketSummary>, ServerError>> + Send {
        let tickets = self.tickets.clone();
        async move { Ok(tickets) }
    }
}

/// Workflow operations — the hardcoded default projected to the wire.
pub struct DevWorkflow;

impl WorkflowOps for DevWorkflow {
    #[allow(clippy::manual_async_fn)]
    fn get(&self) -> impl Future<Output = Result<WorkflowView, ServerError>> + Send {
        async { Ok(seed_workflow()) }
    }
}

fn seed_tickets() -> Vec<TicketSummary> {
    let ticket = |id: &str, phase: &str, title: &str, description: &str| TicketSummary {
        id: id.into(),
        phase: PhaseId::from(phase),
        title: title.into(),
        description: description.into(),
        state: TicketStateDto::Idle,
    };
    vec![
        ticket(
            "seed-1",
            "backlog",
            "Add dark mode toggle",
            "Persist the choice and respect the system preference.",
        ),
        ticket(
            "seed-2",
            "ready",
            "Rename branch helper",
            "Derive a short branch name from the ticket description.",
        ),
        ticket(
            "seed-3",
            "coding",
            "Wire session start endpoint",
            "Expose POST /sessions over the daemon so the console can start work.",
        ),
        ticket(
            "seed-4",
            "testing",
            "Cover the worktree prune path",
            "Add an integration test for pruning stale worktrees.",
        ),
    ]
}

fn seed_workflow() -> WorkflowView {
    let phase = |id: &str, name: &str, action: PhaseActionDto, auto_play: bool| PhaseView {
        id: PhaseId::from(id),
        name: name.into(),
        action,
        auto_play,
    };
    WorkflowView {
        phases: vec![
            phase("backlog", "Backlog", PhaseActionDto::None, false),
            phase("ready", "Ready", PhaseActionDto::None, false),
            phase(
                "coding",
                "Coding",
                PhaseActionDto::StartAgent {
                    agent_ids: vec!["architect".into()],
                },
                true,
            ),
            phase(
                "testing",
                "Testing",
                PhaseActionDto::RunCmd {
                    command: "cargo test".into(),
                },
                true,
            ),
            phase("done", "Done", PhaseActionDto::None, false),
        ],
    }
}
```

Add `PhaseId` to the `komrade_api_spec` import list (it is re-exported there). Construct `DevTickets { tickets: seed_tickets() }` and `DevWorkflow` in `DevServer::new`.

- [ ] **Step 5: Open the Turso database in `boris`**

Edit `komrade/src/bin/boris.rs`:

Add a `--database` arg and open the repo before building `CoreServer`:

```rust
    #[clap(long, env = "KOMRADE_DATABASE", default_value = "komrade.db")]
    database: String,
```

In `main`, after building `client`:

```rust
    let tickets = komrade_store_sqlite::SqliteTicketRepository::open(&args.database).await?;
    let ops = Arc::new(CoreServer::new(client, tickets));
```

(`dimitri` needs no change beyond `DevServer::new()` still taking no args.)

- [ ] **Step 6: Build and test the whole workspace**

Run: `cargo build` then `cargo test`
Expected: the workspace compiles; all tests pass. `CoreServer` and `DevServer` now satisfy the extended `ServerOps`.

- [ ] **Step 7: Commit**

```bash
git add Cargo.toml komrade
git commit -m "feat(komrade): wire ticket store and workflow into ServerOps"
```

---

### Task 8: `komrade-api-client` — tickets & workflow client

**Files:**
- Create: `komrade-api-client/src/tickets.rs`
- Create: `komrade-api-client/src/workflow.rs`
- Modify: `komrade-api-client/src/lib.rs`

**Interfaces:**
- Consumes: `komrade_api_spec::{TicketSummary, WorkflowView}`.
- Produces:
  - `ApiClient::tickets(&self) -> TicketsApi<'_>` with `async fn list(&self) -> Result<Vec<TicketSummary>, RequestError<TicketsError>>`.
  - `ApiClient::workflow(&self) -> WorkflowApi<'_>` with `async fn get(&self) -> Result<WorkflowView, RequestError<WorkflowError>>`.
  - Re-exports: `TicketSummary, TicketStateDto, WorkflowView, PhaseView, PhaseActionDto, PhaseId`.

- [ ] **Step 1: Add the endpoint modules**

Create `komrade-api-client/src/tickets.rs`:

```rust
use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::TicketSummary;

/// Listing tickets has no endpoint-specific errors.
#[derive(Debug, thiserror::Error)]
pub enum TicketsError {}

impl ApiError for TicketsError {
    fn from_response(_status: u16, _message: &str) -> Option<Self> {
        None
    }
}

pub struct TicketsApi<'a>(pub(crate) &'a ApiClient);

impl TicketsApi<'_> {
    pub async fn list(&self) -> Result<Vec<TicketSummary>, RequestError<TicketsError>> {
        self.0.get("/tickets").await
    }
}
```

Create `komrade-api-client/src/workflow.rs`:

```rust
use crate::{ApiClient, ApiError, RequestError};
use komrade_api_spec::WorkflowView;

/// Getting the workflow has no endpoint-specific errors.
#[derive(Debug, thiserror::Error)]
pub enum WorkflowError {}

impl ApiError for WorkflowError {
    fn from_response(_status: u16, _message: &str) -> Option<Self> {
        None
    }
}

pub struct WorkflowApi<'a>(pub(crate) &'a ApiClient);

impl WorkflowApi<'_> {
    pub async fn get(&self) -> Result<WorkflowView, RequestError<WorkflowError>> {
        self.0.get("/workflow").await
    }
}
```

- [ ] **Step 2: Wire them into `ApiClient`**

Edit `komrade-api-client/src/lib.rs`:

Add the module declarations (after `pub mod sessions;`):

```rust
pub mod tickets;
pub mod workflow;
```

Add to the `pub use` block:

```rust
pub use tickets::{TicketsApi, TicketsError};
pub use workflow::{WorkflowApi, WorkflowError};
```

Extend the spec re-export line:

```rust
pub use komrade_api_spec::{
    Event, HealthResponse, PhaseActionDto, PhaseId, PhaseView, SessionId, SessionSummary,
    TicketStateDto, TicketSummary, WorkflowView,
};
```

Add the accessor methods to `impl ApiClient` (next to `sessions`):

```rust
    pub fn tickets(&self) -> TicketsApi<'_> {
        TicketsApi(self)
    }

    pub fn workflow(&self) -> WorkflowApi<'_> {
        WorkflowApi(self)
    }
```

- [ ] **Step 3: Build to verify it compiles**

Run: `cargo build -p komrade-api-client`
Expected: compiles cleanly.

- [ ] **Step 4: Commit**

```bash
git add komrade-api-client
git commit -m "feat(api-client): add tickets and workflow endpoints"
```

---

### Task 9: Console — connect stores to the API

**Files:**
- Modify: `komrade-console/src/app/features/tickets/mod.rs`
- Modify: `komrade-console/src/app/features/tickets/states/store.rs`
- Modify: `komrade-console/src/app/features/workflow/mod.rs`
- Modify: `komrade-console/src/app/features/workflow/states/store.rs`
- Modify: `komrade-console/src/app/features/kanban/mod.rs` (import path only)
- Modify: `komrade-console/src/app/features/kanban/card.rs` (import path only)
- Modify: `komrade-console/src/app/features/kanban/lane.rs` (import path only)

**Interfaces:**
- Consumes: `komrade_api_client::{TicketSummary, TicketStateDto, WorkflowView, PhaseView, PhaseActionDto, PhaseId}`, `komrade_kernel::TicketId`.
- Produces: `TicketsStore` / `WorkflowStore` populated from the API; the domain type aliases `Ticket`/`TicketState`/`Workflow`/`Phase`/`PhaseAction` now point at the wire types.

The console keeps its in-memory stores and mutation methods (mutations stay client-only); only the seed source changes to a fetch, and the local domain structs are replaced by wire-type aliases.

- [ ] **Step 1: Replace the tickets domain module with wire-type aliases**

Replace the body of `komrade-console/src/app/features/tickets/mod.rs` with:

```rust
//! The tickets domain, as seen by the console: the api-spec wire types.
//!
//! The console renders `TicketSummary` directly; the alias keeps existing
//! call sites (`Ticket`, `TicketState`) readable. Mutations happen in the
//! in-memory store only — the server slice is read-only for now.

pub mod states;

pub use komrade_api_client::{TicketStateDto as TicketState, TicketSummary as Ticket};
pub use komrade_kernel::TicketId;
```

- [ ] **Step 2: Point the tickets store at the API**

Edit `komrade-console/src/app/features/tickets/states/store.rs`:

Change the imports at the top to use the wire aliases and the client, dropping `PhaseId` from the workflow feature:

```rust
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use dioxus::prelude::*;
use komrade_api_client::PhaseId;

use crate::app::core::client::use_api_client;
use crate::app::features::tickets::{Ticket, TicketId, TicketState};
```

In `add`, build the ticket with the wire type (identical field names, so the existing body works unchanged).

Replace `use_tickets_store_provider` and delete `seed_tickets`:

```rust
/// Install the [`TicketsStore`] into context and load tickets from the API.
pub fn use_tickets_store_provider() {
    let tickets = use_store(HashMap::new);
    use_context_provider(|| TicketsStore { tickets });

    let client = use_api_client();
    use_future(move || {
        let client = client.clone();
        let mut tickets = tickets;
        async move {
            if let Ok(list) = client.tickets().list().await {
                let map = list.into_iter().map(|t| (t.id.clone(), t)).collect();
                *tickets.write() = map;
            }
        }
    });
}
```

Leave `in_phase`, `get`, `add`, `remove`, `move_to`, `set_state`, `use_tickets_store`, and `next_ticket_id` as they are — they operate on `Ticket`/`TicketState`/`PhaseId`, which now resolve to the wire types.

- [ ] **Step 3: Replace the workflow domain module with wire-type aliases**

Replace the body of `komrade-console/src/app/features/workflow/mod.rs` with:

```rust
//! The workflow domain, as seen by the console: the api-spec wire types.
//!
//! The kanban board renders each phase as a lane; a phase is a domain concept
//! independent of any view. The console consumes the wire projection.

pub mod states;

pub use komrade_api_client::{
    PhaseActionDto as PhaseAction, PhaseId, PhaseView as Phase, WorkflowView as Workflow,
};
```

This deletes the console's own `PhaseId`, `PhaseAction`, `Phase`, `Workflow`, and `default_workflow`; the store now seeds from the API instead. The board's `PhaseLane`, `card.rs`, and `lane.rs` reference `Phase`, `PhaseAction`, `phase.id/name/action/auto_play` — all preserved by the aliases.

- [ ] **Step 4: Point the workflow store at the API**

Edit `komrade-console/src/app/features/workflow/states/store.rs`:

Imports:

```rust
use dioxus::prelude::*;

use crate::app::core::client::use_api_client;
use crate::app::features::workflow::{Phase, PhaseId, Workflow};
```

Keep `WorkflowStore`, `phases`, `phase`, `toggle_auto_play`, and `use_workflow_store` unchanged (they operate on `Workflow`/`Phase`/`PhaseId` = wire types).

Replace the provider:

```rust
/// Install the [`WorkflowStore`] into context and load the workflow from the API.
pub fn use_workflow_store_provider() {
    let workflow = use_store(|| Workflow { phases: Vec::new() });
    use_context_provider(|| WorkflowStore { workflow });

    let client = use_api_client();
    use_future(move || {
        let client = client.clone();
        let mut workflow = workflow;
        async move {
            if let Ok(view) = client.workflow().get().await {
                *workflow.write() = view;
            }
        }
    });
}
```

- [ ] **Step 5: Fix the kanban import paths**

The kanban files import domain types from the feature modules; those paths still resolve, but confirm each compiles. In `komrade-console/src/app/features/kanban/mod.rs`, `card.rs`, and `lane.rs`, the imports `use crate::app::features::tickets::{TicketId, TicketState};`, `use crate::app::features::workflow::{Phase, PhaseAction};`, etc. now resolve to the wire aliases — no path change is needed unless the compiler flags a specific item. Adjust only what the compiler reports.

If `PhaseLane::tickets` sorts by `title` (it does) and any method signature references the old owned types, no change is required — field names are identical.

- [ ] **Step 6: Build the console**

Run: `cargo build -p komrade-console`
Expected: compiles cleanly. Fix any residual references to removed items (e.g. a lingering `Workflow::default_workflow()` call, or `TicketState::is_running` — the wire `TicketStateDto` provides `is_running`, so `ticket.state.is_running()` still works).

- [ ] **Step 7: Full workspace check**

Run: `cargo build && cargo test && cargo clippy && cargo fmt --check`
Expected: all green.

- [ ] **Step 8: Commit**

```bash
git add komrade-console
git commit -m "feat(console): load tickets and workflow from the API"
```

---

## Self-Review Notes

- **Spec coverage:** kernel `PhaseId` (Task 1) → `komrade-ticket` (Task 3) + `komrade-workflow` (Task 2) → `komrade-store-sqlite` (Task 4) → api-spec wire types (Task 5) → api-server ops/routes (Task 6) → composition root wiring incl. `boris` Turso open + `dimitri` seed (Task 7) → api-client (Task 8) → console store connection (Task 9). Every spec section maps to a task.
- **Read-only slice:** honored — no ticket-mutation endpoints; console mutations stay in-memory.
- **Layering:** api-spec depends only on serde + kernel; api-server stays generic over `ServerOps`; domain + store crates linked only in `komrade`.
- **Type consistency:** wire names (`TicketSummary`, `TicketStateDto`, `WorkflowView`, `PhaseView`, `PhaseActionDto`) are used identically across Tasks 5–9; the console aliases them back to `Ticket`/`TicketState`/`Workflow`/`Phase`/`PhaseAction` so existing components compile unchanged.
- **Turso API:** `Builder::new_local(path).build().await` → `db.connect()` → `conn.execute/query`, `rows.next().await`, `row.get_value(i)?.as_text()` — matches the verified crate docs. `cargo add turso` resolves the version at build time.
</content>
</invoke>
