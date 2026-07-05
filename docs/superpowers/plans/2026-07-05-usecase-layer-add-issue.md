# Usecase Layer + `AddIssue` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a compile-time-enforced usecase (Command → Event) layer behind the api-server, and implement `AddIssue` (`POST /api/issues`) end to end so creating an issue mints its number server-side and streams an `IssueAdded` event to the console over SSE.

**Architecture:** A `komrade-usecase` crate holds usecase functions annotated with a `#[command]` proc-macro from `komrade-usecase-macros`. The macro emits a `Command` impl whose associated-type bounds force `Result<Ok: Event, Err: FailureEvent>` — it will not compile otherwise. Commands *return* their event; the `komrade` composition crate broadcasts success onto the existing `EventBus`/SSE and maps failure to an HTTP error. DI is a single `Store` facade (issues + counters + workflow) passed by generics; the DI surface never grows per-port. Number allocation is `komrade_issue::next_issue_number`, a domain function over a generic `Counters` registry (`komrade-counter`) backed by SQLite.

**Tech Stack:** Rust 2024, tokio, axum 0.8, turso (SQLite), serde, thiserror, syn 2 / quote (proc-macro), trybuild (macro test), Dioxus/WASM (console).

## Global Constraints

- Rust edition 2024, `rust-version = "1.92"` (workspace values — copy verbatim into new crate manifests).
- Error handling: `thiserror` enums; never `#[from]` across module boundaries — map with `.map_err(...)`.
- Async trait methods use `impl Future<Output = ...> + Send`, NOT `#[async_trait]` (matches `IssueRepository` / `ServerOps`). In impls that need it, add `#[allow(clippy::manual_async_fn)]`.
- One sentence per line in docs/markdown and doc comments.
- Comments explain the non-obvious *why*, never restate the code.
- `komrade-usecase` must NOT depend on `komrade-store-sqlite`, `komrade-api-*`, or any SSE/broadcast machinery.
- `komrade-counter` is dependency-light (only `thiserror`); nothing issue-specific.
- New wire types live in `komrade-api-spec`; the api-server speaks only wire types (never depends on `komrade-usecase`).
- Run `cargo fmt` and `cargo clippy` clean before each commit.

---

### Task 1: `komrade-counter` crate — generic counter registry

A dependency-light crate holding the generic `Counter` / `Counters` ports.

**Files:**
- Modify: `Cargo.toml` (workspace: add member + dep path + macro/test build-deps used later)
- Create: `komrade-counter/Cargo.toml`
- Create: `komrade-counter/src/lib.rs`

**Interfaces:**
- Produces: `komrade_counter::{Counter, Counters, CounterError}`

- [ ] **Step 1: Register this crate in the workspace** — in the root `Cargo.toml`.

Register ONLY `komrade-counter` here; the other new crates (`komrade-usecase`, `komrade-usecase-macros`) and the proc-macro/test deps are registered in their own tasks, so the workspace stays buildable at every step (a `members` entry pointing at a non-existent directory breaks all `cargo` commands).

Add to `[workspace] members` (after `"komrade-workflow",`):
```toml
    "komrade-counter",
```
Add to `[workspace.dependencies]` (near the other `komrade-*` path deps):
```toml
komrade-counter = { path = "komrade-counter" }
```

- [ ] **Step 2: Create `komrade-counter/Cargo.toml`**

```toml
[package]
name = "komrade-counter"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "Generic monotonic counters and a registry of them by name"

[dependencies]
thiserror.workspace = true
```

- [ ] **Step 3: Write the ports** — create `komrade-counter/src/lib.rs`:

```rust
//! Generic monotonic counters and a registry of them by name.
//!
//! Nothing domain-specific: a [`Counters`] registry hands out named [`Counter`]s
//! (`counters.get("issue")`), each yielding strictly increasing `u64`s. Any
//! sequence (issue numbers, and later others) draws from its own named counter.

use std::future::Future;

/// An error raised while allocating a counter value.
#[derive(Debug, thiserror::Error)]
pub enum CounterError {
    /// The backing store failed.
    #[error("counter backend error: {0}")]
    Backend(String),
}

/// A single monotonic counter.
pub trait Counter: Send + Sync {
    /// The next value: strictly greater than every value returned before.
    fn next(&self) -> impl Future<Output = Result<u64, CounterError>> + Send;
}

/// A registry of named [`Counter`]s.
pub trait Counters: Send + Sync {
    type Counter: Counter;

    /// The counter registered under `name` (created on first use).
    fn get(&self, name: &str) -> Self::Counter;
}
```

- [ ] **Step 4: Verify it builds**

Run: `cargo build -p komrade-counter`
Expected: compiles clean.

- [ ] **Step 5: Commit**

```bash
cargo fmt
git add Cargo.toml Cargo.lock komrade-counter
git commit -m "feat(counter): add komrade-counter crate (Counter/Counters ports)"
```

---

### Task 2: SQLite counter registry

Implements `Counters` over a `counters(name, value)` table.

**Files:**
- Modify: `komrade-store-sqlite/Cargo.toml` (add `komrade-counter`)
- Create: `komrade-store-sqlite/src/counters.rs` (impl + test)
- Modify: `komrade-store-sqlite/src/store.rs` (`counters` table + `counters()` accessor)
- Modify: `komrade-store-sqlite/src/lib.rs` (module + re-export)

**Interfaces:**
- Consumes: `komrade_counter::{Counter, Counters, CounterError}`
- Produces: `komrade_store_sqlite::{SqliteCounters, SqliteCounter}` and `SqliteStore::counters() -> SqliteCounters`

- [ ] **Step 1: Add the dependency** — in `komrade-store-sqlite/Cargo.toml`, under `[dependencies]` add:

```toml
komrade-counter.workspace = true
```

- [ ] **Step 2: Write the failing test** — create `komrade-store-sqlite/src/counters.rs` with the test first:

```rust
#[cfg(test)]
mod tests {
    use komrade_counter::{Counter, Counters};

    use crate::SqliteStore;

    #[tokio::test]
    async fn named_counter_increments_from_one() {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let issue = store.counters().get("issue");
        assert_eq!(issue.next().await.unwrap(), 1);
        assert_eq!(issue.next().await.unwrap(), 2);
    }

    #[tokio::test]
    async fn counters_are_independent_by_name() {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let counters = store.counters();
        assert_eq!(counters.get("a").next().await.unwrap(), 1);
        assert_eq!(counters.get("b").next().await.unwrap(), 1);
        assert_eq!(counters.get("a").next().await.unwrap(), 2);
    }
}
```

- [ ] **Step 3: Run test to verify it fails**

Run: `cargo test -p komrade-store-sqlite named_counter_increments_from_one`
Expected: FAIL to compile — no `counters()` / `mod counters`.

- [ ] **Step 4: Write the implementation** — prepend to `komrade-store-sqlite/src/counters.rs` (above the test module):

```rust
//! A SQLite-backed [`Counters`] registry over a `counters(name, value)` table.

use std::sync::Arc;

use komrade_counter::{Counter, CounterError, Counters};
use turso::Connection;

/// A registry of named counters sharing a [`SqliteStore`](crate::SqliteStore)'s connection.
#[derive(Clone)]
pub struct SqliteCounters {
    conn: Arc<Connection>,
}

impl SqliteCounters {
    /// Construct over `conn`. Called by the store.
    pub(crate) fn new(conn: Arc<Connection>) -> Self {
        Self { conn }
    }
}

impl Counters for SqliteCounters {
    type Counter = SqliteCounter;

    fn get(&self, name: &str) -> SqliteCounter {
        SqliteCounter {
            conn: Arc::clone(&self.conn),
            name: name.to_string(),
        }
    }
}

/// One named counter row.
pub struct SqliteCounter {
    conn: Arc<Connection>,
    name: String,
}

impl Counter for SqliteCounter {
    async fn next(&self) -> Result<u64, CounterError> {
        // Ensure the row exists at 0, bump it, then read it back. The shared
        // connection serializes these, so the read reflects this bump.
        self.conn
            .execute(
                "INSERT OR IGNORE INTO counters (name, value) VALUES (?1, 0)",
                [self.name.clone()],
            )
            .await
            .map_err(backend)?;
        self.conn
            .execute(
                "UPDATE counters SET value = value + 1 WHERE name = ?1",
                [self.name.clone()],
            )
            .await
            .map_err(backend)?;
        let mut rows = self
            .conn
            .query(
                "SELECT value FROM counters WHERE name = ?1",
                [self.name.clone()],
            )
            .await
            .map_err(backend)?;
        let row = rows
            .next()
            .await
            .map_err(backend)?
            .ok_or_else(|| CounterError::Backend("counter row missing".into()))?;
        let value = *row
            .get_value(0)
            .map_err(backend)?
            .as_integer()
            .ok_or_else(|| CounterError::Backend("counter is not an integer".into()))?;
        Ok(value as u64)
    }
}

/// Map a database error into a [`CounterError`].
fn backend(err: turso::Error) -> CounterError {
    CounterError::Backend(err.to_string())
}
```

- [ ] **Step 5: Add the table + accessor** — in `komrade-store-sqlite/src/store.rs`:

Add the accessor to `impl SqliteStore` (after `issues()`):
```rust
    /// A registry of named counters over this store's connection.
    pub fn counters(&self) -> crate::counters::SqliteCounters {
        crate::counters::SqliteCounters::new(Arc::clone(&self.conn))
    }
```
In `migrate`, after the `issues` table statement's `.map_err(db_err)?;`, add:
```rust
    conn.execute(
        r#"CREATE TABLE IF NOT EXISTS counters (
            name  TEXT PRIMARY KEY,
            value INTEGER NOT NULL
        )"#,
        (),
    )
    .await
    .map_err(db_err)?;
```

- [ ] **Step 6: Register + re-export** — in `komrade-store-sqlite/src/lib.rs`, add `mod counters;` with the other module declarations and re-export:

```rust
pub use counters::{SqliteCounter, SqliteCounters};
```

- [ ] **Step 7: Run tests to verify they pass**

Run: `cargo test -p komrade-store-sqlite`
Expected: PASS (both counter tests + existing issue tests).

- [ ] **Step 8: Commit**

```bash
cargo fmt && cargo clippy -p komrade-store-sqlite
git add komrade-store-sqlite Cargo.lock
git commit -m "feat(store-sqlite): SQLite Counters registry over a counters table"
```

---

### Task 3: `next_issue_number` (domain generator function)

The number generator: a plain domain function mapping a counter value onto an `IssueNumber`. No trait.

**Files:**
- Modify: `komrade-issue/Cargo.toml` (add `komrade-counter`, dev `tokio`)
- Create: `komrade-issue/src/numbers.rs` (`NumberError` + `next_issue_number` + test)
- Modify: `komrade-issue/src/lib.rs` (module + re-exports)

**Interfaces:**
- Consumes: `komrade_counter::{Counter, Counters}`
- Produces: `komrade_issue::NumberError`
- Produces: `komrade_issue::next_issue_number(counters: &impl Counters) -> Result<IssueNumber, NumberError>`

- [ ] **Step 1: Add dependencies** — in `komrade-issue/Cargo.toml`:

Under `[dependencies]` add:
```toml
komrade-counter.workspace = true
```
Under `[dev-dependencies]` add:
```toml
tokio = { workspace = true, features = ["rt", "macros"] }
```

- [ ] **Step 2: Write the function + failing test** — create `komrade-issue/src/numbers.rs`:

```rust
//! Issue-number allocation: a generator function over a generic counter.
//!
//! Minting an issue number is a domain decision, kept out of storage: it draws
//! the next value from the `"issue"` counter and wraps it as an [`IssueNumber`].

use komrade_counter::{Counter, Counters, CounterError};
use komrade_kernel::IssueNumber;

/// The counter name issues draw their numbers from.
const ISSUE_COUNTER: &str = "issue";

/// An error raised while allocating an issue number.
#[derive(Debug, thiserror::Error)]
pub enum NumberError {
    /// The underlying counter failed.
    #[error("number generator backend error: {0}")]
    Backend(String),
}

/// The next unused issue number.
pub async fn next_issue_number(counters: &impl Counters) -> Result<IssueNumber, NumberError> {
    let value = counters
        .get(ISSUE_COUNTER)
        .next()
        .await
        .map_err(|e: CounterError| NumberError::Backend(e.to_string()))?;
    Ok(IssueNumber::from(value))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use komrade_counter::{Counter, CounterError, Counters};

    use super::*;

    #[derive(Clone, Default)]
    struct MemCounters {
        value: Arc<AtomicU64>,
    }
    struct MemCounter {
        value: Arc<AtomicU64>,
    }
    impl Counters for MemCounters {
        type Counter = MemCounter;
        fn get(&self, _name: &str) -> MemCounter {
            MemCounter {
                value: self.value.clone(),
            }
        }
    }
    impl Counter for MemCounter {
        async fn next(&self) -> Result<u64, CounterError> {
            Ok(self.value.fetch_add(1, Ordering::Relaxed) + 1)
        }
    }

    #[tokio::test]
    async fn maps_counter_values_to_issue_numbers() {
        let counters = MemCounters::default();
        assert_eq!(
            next_issue_number(&counters).await.unwrap(),
            IssueNumber::from(1)
        );
        assert_eq!(
            next_issue_number(&counters).await.unwrap(),
            IssueNumber::from(2)
        );
    }
}
```

- [ ] **Step 3: Wire the module** — in `komrade-issue/src/lib.rs`, add `pub mod numbers;` next to `pub mod repository;`, and add the re-export:

```rust
pub use numbers::{NumberError, next_issue_number};
```

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p komrade-issue`
Expected: PASS (including `maps_counter_values_to_issue_numbers`).

- [ ] **Step 5: Commit**

```bash
cargo fmt && cargo clippy -p komrade-issue
git add komrade-issue Cargo.lock
git commit -m "feat(issue): next_issue_number generator over a counter"
```

---

### Task 4: `komrade-usecase` crate — enforcement traits + `Store`

Creates the layer crate with the Command → Event traits and the single `Store` DI facade.

**Files:**
- Modify: `Cargo.toml` (register the `komrade-usecase` member + path dep)
- Create: `komrade-usecase/Cargo.toml`
- Create: `komrade-usecase/src/lib.rs`
- Create: `komrade-usecase/src/traits.rs`
- Create: `komrade-usecase/src/store.rs`

**Interfaces:**
- Produces: `komrade_usecase::{Event, FailureEvent, Command, Query, Store}`

- [ ] **Step 1: Register the crate in the workspace** — in the root `Cargo.toml`, add to `[workspace] members` (after `"komrade-counter",`):
```toml
    "komrade-usecase",
```
and to `[workspace.dependencies]`:
```toml
komrade-usecase = { path = "komrade-usecase" }
```
(The `komrade-usecase-macros` member + dep are added in Task 5, so this crate does NOT depend on the macros crate yet.)

- [ ] **Step 2: Create `komrade-usecase/Cargo.toml`**

```toml
[package]
name = "komrade-usecase"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "The application/usecase layer for komrade: commands and queries"

[dependencies]
komrade-kernel.workspace = true
komrade-issue.workspace = true
komrade-workflow.workspace = true
komrade-counter.workspace = true
serde.workspace = true
thiserror.workspace = true

[dev-dependencies]
tokio = { workspace = true, features = ["rt", "macros"] }
serde_json = "1"
```

- [ ] **Step 3: Write the marker traits** — create `komrade-usecase/src/traits.rs`:

```rust
//! The Command → Event contract.
//!
//! `#[command]` generates a [`Command`] impl whose associated-type bounds force
//! the success type to be an [`Event`] and the failure type to be a
//! [`FailureEvent`]; a usecase that returns anything else does not compile.

use serde::Serialize;

/// A serializable domain event describing something that happened.
pub trait Event: Serialize + Send + Sync + 'static {
    /// Stable, snake_case event name (used on the wire and for dispatch).
    const KIND: &'static str;
}

/// A failure that is both an error and an event — an outcome returned to the caller.
pub trait FailureEvent: Event + std::error::Error {}

/// A mutating usecase: succeeds with an [`Event`], fails with a [`FailureEvent`].
pub trait Command {
    type Ok: Event;
    type Err: FailureEvent;
    const NAME: &'static str;
}

/// A read-only usecase. Its success side is plain data (not an event).
pub trait Query {
    type Ok;
    type Err: std::error::Error;
    const NAME: &'static str;
}
```

- [ ] **Step 4: Write the `Store` facade** — create `komrade-usecase/src/store.rs`:

```rust
//! The single dependency-injection facade for usecases.
//!
//! `IssueRepository` / `Counters` return `impl Future` (RPITIT) and so are not
//! object-safe; usecases are generic over `S: Store` rather than boxing. Putting
//! every backend capability (and the workflow) on one facade means the DI
//! surface never grows an associated type per usecase — new usecases just call
//! `store.<thing>()`.

use komrade_counter::Counters;
use komrade_issue::IssueRepository;
use komrade_workflow::Workflow;

/// Everything a usecase can reach for.
pub trait Store: Send + Sync {
    type Issues: IssueRepository;
    type Counters: Counters;

    /// The issue repository.
    fn issues(&self) -> Self::Issues;

    /// The named-counter registry.
    fn counters(&self) -> Self::Counters;

    /// The active workflow (phase definitions).
    fn workflow(&self) -> Workflow;
}
```

- [ ] **Step 5: Write `lib.rs`** — create `komrade-usecase/src/lib.rs`:

```rust
//! The application/usecase layer: commands and queries behind the api-server.

mod store;
mod traits;

pub use store::Store;
pub use traits::{Command, Event, FailureEvent, Query};
```

- [ ] **Step 6: Verify it builds**

Run: `cargo build -p komrade-usecase`
Expected: compiles clean.

- [ ] **Step 7: Commit**

```bash
cargo fmt
git add Cargo.toml Cargo.lock komrade-usecase
git commit -m "feat(usecase): add komrade-usecase crate with Command/Event/Store"
```

---

### Task 5: `komrade-usecase-macros` — `#[command]` / `#[query]`

The proc-macro crate. Parses the annotated function's return type, derives a PascalCase marker type, and emits a `Command`/`Query` impl. Re-exports from `komrade-usecase`.

**Files:**
- Modify: `Cargo.toml` (register the macros member + path dep + proc-macro deps)
- Create: `komrade-usecase-macros/Cargo.toml`
- Create: `komrade-usecase-macros/src/lib.rs`
- Modify: `komrade-usecase/Cargo.toml` (depend on the macros crate)
- Modify: `komrade-usecase/src/lib.rs` (re-export the macros)

**Interfaces:**
- Produces: attribute macros `komrade_usecase_macros::{command, query}`, re-exported as `komrade_usecase::{command, query}`
- Consumes: `komrade_usecase::{Command, Query}` (referenced by generated code via absolute path `::komrade_usecase::…`)

- [ ] **Step 1: Register the macros crate + proc-macro deps in the workspace** — in the root `Cargo.toml`:

Add to `[workspace] members` (after `"komrade-usecase",`):
```toml
    "komrade-usecase-macros",
```
Add to `[workspace.dependencies]` (path dep near the other `komrade-*`):
```toml
komrade-usecase-macros = { path = "komrade-usecase-macros" }
```
Add to `[workspace.dependencies]` (proc-macro toolchain, near `serde_json`):
```toml
syn = { version = "2", features = ["full"] }
quote = "1"
proc-macro2 = "1"
```

- [ ] **Step 2: Create `komrade-usecase-macros/Cargo.toml`**

```toml
[package]
name = "komrade-usecase-macros"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "Attribute macros (#[command] / #[query]) for komrade-usecase"

[lib]
proc-macro = true

[dependencies]
syn.workspace = true
quote.workspace = true
proc-macro2.workspace = true
```

- [ ] **Step 3: Write the macro** — create `komrade-usecase-macros/src/lib.rs`:

```rust
//! `#[command]` / `#[query]` attribute macros.
//!
//! Each reads the annotated function's `-> Result<Ok, Err>` return type, derives
//! a PascalCase marker type from the function name, and emits a `Command` (resp.
//! `Query`) impl. The trait's associated-type bounds force adherence: a command
//! whose `Ok` is not an `Event` fails to compile.

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{GenericArgument, ItemFn, PathArguments, ReturnType, Type, parse_macro_input};

/// Mark an async function as a command (returns `Result<Event, FailureEvent>`).
#[proc_macro_attribute]
pub fn command(_attr: TokenStream, item: TokenStream) -> TokenStream {
    expand(parse_macro_input!(item as ItemFn), Kind::Command)
}

/// Mark an async function as a query (returns `Result<Data, Error>`).
#[proc_macro_attribute]
pub fn query(_attr: TokenStream, item: TokenStream) -> TokenStream {
    expand(parse_macro_input!(item as ItemFn), Kind::Query)
}

enum Kind {
    Command,
    Query,
}

fn expand(func: ItemFn, kind: Kind) -> TokenStream {
    let (ok_ty, err_ty) = match result_types(&func.sig.output) {
        Ok(pair) => pair,
        Err(err) => return err.to_compile_error().into(),
    };
    let name = func.sig.ident.to_string();
    let marker = format_ident!("{}", pascal_case(&name));
    let trait_impl = match kind {
        Kind::Command => quote! {
            impl ::komrade_usecase::Command for #marker {
                type Ok = #ok_ty;
                type Err = #err_ty;
                const NAME: &'static str = #name;
            }
        },
        Kind::Query => quote! {
            impl ::komrade_usecase::Query for #marker {
                type Ok = #ok_ty;
                type Err = #err_ty;
                const NAME: &'static str = #name;
            }
        },
    };
    quote! {
        #func

        #[doc(hidden)]
        #[derive(Debug)]
        pub struct #marker;

        #trait_impl
    }
    .into()
}

/// Pull `(Ok, Err)` out of a `-> Result<Ok, Err>` return type.
fn result_types(output: &ReturnType) -> syn::Result<(Type, Type)> {
    let msg = "usecase must return Result<Ok, Err>";
    let ReturnType::Type(_, ty) = output else {
        return Err(syn::Error::new_spanned(output, msg));
    };
    let Type::Path(path) = ty.as_ref() else {
        return Err(syn::Error::new_spanned(ty, msg));
    };
    let segment = path
        .path
        .segments
        .last()
        .ok_or_else(|| syn::Error::new_spanned(ty, msg))?;
    if segment.ident != "Result" {
        return Err(syn::Error::new_spanned(ty, msg));
    }
    let PathArguments::AngleBracketed(args) = &segment.arguments else {
        return Err(syn::Error::new_spanned(ty, msg));
    };
    let types: Vec<Type> = args
        .args
        .iter()
        .filter_map(|arg| match arg {
            GenericArgument::Type(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    match <[Type; 2]>::try_from(types) {
        Ok([ok, err]) => Ok((ok, err)),
        Err(_) => Err(syn::Error::new_spanned(ty, msg)),
    }
}

/// `add_issue` -> `AddIssue`.
fn pascal_case(snake: &str) -> String {
    snake
        .split('_')
        .filter(|s| !s.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect()
}
```

- [ ] **Step 4: Depend on the macros crate** — in `komrade-usecase/Cargo.toml`, add to `[dependencies]`:

```toml
komrade-usecase-macros.workspace = true
```

- [ ] **Step 5: Re-export the macros** — in `komrade-usecase/src/lib.rs`, add below the existing `pub use`:

```rust
pub use komrade_usecase_macros::{command, query};
```

- [ ] **Step 6: Verify it builds**

Run: `cargo build -p komrade-usecase-macros -p komrade-usecase`
Expected: both compile clean.

- [ ] **Step 7: Commit**

```bash
cargo fmt
git add Cargo.toml Cargo.lock komrade-usecase-macros komrade-usecase/Cargo.toml komrade-usecase/src/lib.rs
git commit -m "feat(usecase): add #[command]/#[query] proc-macros"
```

---

### Task 6: `add_issue` usecase + events + enforcement test

The first real command. Defines `IssueAdded` / `AddIssueFailed`, the `add_issue` function over a `Store`, `MockStore` unit tests, and a `trybuild` test proving a non-event command fails to compile.

**Files:**
- Create: `komrade-usecase/src/add_issue.rs`
- Modify: `komrade-usecase/src/lib.rs` (module + re-exports)
- Create: `komrade-usecase/tests/ui.rs`
- Create: `komrade-usecase/tests/ui/not_an_event.rs`

**Interfaces:**
- Consumes: `komrade_usecase::{Store, Event, FailureEvent, command}`, `komrade_issue::{Issue, IssueRepository, next_issue_number}`
- Produces: `komrade_usecase::{IssueAdded, AddIssueFailed, add_issue, AddIssue}`
- `add_issue<S: Store>(store: &S, title: String, description: String, phase: Option<PhaseId>) -> Result<IssueAdded, AddIssueFailed>`

- [ ] **Step 1: Write the usecase + events + tests** — create `komrade-usecase/src/add_issue.rs`:

```rust
//! `add_issue`: create an issue in a workflow phase (defaulting to backlog).
//!
//! Spans two domains — it reads the workflow (from the store) to validate the
//! phase, then writes an issue. Landing in a phase can *trigger* actions
//! (auto_play); that is a downstream reactor on [`IssueAdded`], not this
//! command's concern.

use komrade_issue::{Issue, IssueRepository, next_issue_number};
use komrade_kernel::{IssueNumber, PhaseId};
use serde::Serialize;

use crate::{Event, FailureEvent, Store, command};

/// An issue was created.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IssueAdded {
    pub number: IssueNumber,
    pub phase: PhaseId,
    pub title: String,
    pub description: String,
}

impl Event for IssueAdded {
    const KIND: &'static str = "issue_added";
}

/// Why adding an issue failed.
#[derive(Debug, PartialEq, Serialize, thiserror::Error)]
pub enum AddIssueFailed {
    /// The requested phase is not part of the workflow.
    #[error("unknown phase: {0}")]
    UnknownPhase(PhaseId),
    /// A backend (counter or repository) rejected the write.
    #[error("issue store error: {0}")]
    Store(String),
}

impl Event for AddIssueFailed {
    const KIND: &'static str = "add_issue_failed";
}

impl FailureEvent for AddIssueFailed {}

/// Create an issue in `phase` (defaulting to `backlog`).
#[command]
pub async fn add_issue<S: Store>(
    store: &S,
    title: String,
    description: String,
    phase: Option<PhaseId>,
) -> Result<IssueAdded, AddIssueFailed> {
    let phase = phase.unwrap_or_else(|| PhaseId::from("backlog"));
    if store.workflow().phase(&phase).is_none() {
        return Err(AddIssueFailed::UnknownPhase(phase));
    }
    let counters = store.counters();
    let number = next_issue_number(&counters)
        .await
        .map_err(|e| AddIssueFailed::Store(e.to_string()))?;
    let issue = Issue {
        number,
        phase,
        title,
        description,
    };
    let added = IssueAdded {
        number: issue.number,
        phase: issue.phase.clone(),
        title: issue.title.clone(),
        description: issue.description.clone(),
    };
    store
        .issues()
        .save(issue)
        .await
        .map_err(|e| AddIssueFailed::Store(e.to_string()))?;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    use komrade_counter::{Counter, CounterError, Counters};
    use komrade_issue::{Issue, IssueRepository, IssueRepositoryError};
    use komrade_workflow::Workflow;

    use super::*;

    #[derive(Clone, Default)]
    struct MockRepo {
        issues: Arc<Mutex<Vec<Issue>>>,
    }
    impl IssueRepository for MockRepo {
        async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError> {
            Ok(self.issues.lock().unwrap().clone())
        }
        async fn get(&self, number: &IssueNumber) -> Result<Option<Issue>, IssueRepositoryError> {
            Ok(self
                .issues
                .lock()
                .unwrap()
                .iter()
                .find(|i| &i.number == number)
                .cloned())
        }
        async fn save(&self, issue: Issue) -> Result<(), IssueRepositoryError> {
            let mut all = self.issues.lock().unwrap();
            all.retain(|i| i.number != issue.number);
            all.push(issue);
            Ok(())
        }
        async fn remove(&self, number: &IssueNumber) -> Result<(), IssueRepositoryError> {
            self.issues.lock().unwrap().retain(|i| &i.number != number);
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct MemCounters {
        value: Arc<AtomicU64>,
    }
    struct MemCounter {
        value: Arc<AtomicU64>,
    }
    impl Counters for MemCounters {
        type Counter = MemCounter;
        fn get(&self, _name: &str) -> MemCounter {
            MemCounter {
                value: self.value.clone(),
            }
        }
    }
    impl Counter for MemCounter {
        async fn next(&self) -> Result<u64, CounterError> {
            Ok(self.value.fetch_add(1, Ordering::Relaxed) + 1)
        }
    }

    #[derive(Clone, Default)]
    struct MockStore {
        issues: MockRepo,
        counters: MemCounters,
    }
    impl Store for MockStore {
        type Issues = MockRepo;
        type Counters = MemCounters;
        fn issues(&self) -> MockRepo {
            self.issues.clone()
        }
        fn counters(&self) -> MemCounters {
            self.counters.clone()
        }
        fn workflow(&self) -> Workflow {
            Workflow::default_workflow()
        }
    }

    #[tokio::test]
    async fn defaults_to_backlog_and_assigns_number() {
        let store = MockStore::default();
        let added = add_issue(&store, "Title".into(), "Desc".into(), None)
            .await
            .unwrap();
        assert_eq!(added.phase, PhaseId::from("backlog"));
        assert_eq!(added.number, IssueNumber::from(1));
        assert_eq!(added.title, "Title");
        assert_eq!(added.description, "Desc");
    }

    #[tokio::test]
    async fn rejects_unknown_phase() {
        let store = MockStore::default();
        let err = add_issue(&store, "T".into(), "D".into(), Some(PhaseId::from("nope")))
            .await
            .unwrap_err();
        assert_eq!(err, AddIssueFailed::UnknownPhase(PhaseId::from("nope")));
    }

    #[tokio::test]
    async fn assigns_increasing_numbers() {
        let store = MockStore::default();
        let a = add_issue(&store, "A".into(), String::new(), None)
            .await
            .unwrap();
        let b = add_issue(&store, "B".into(), String::new(), None)
            .await
            .unwrap();
        assert_eq!(a.number, IssueNumber::from(1));
        assert_eq!(b.number, IssueNumber::from(2));
    }
}
```

- [ ] **Step 2: Wire the module + re-exports** — in `komrade-usecase/src/lib.rs`, add `mod add_issue;` with the other `mod`s and the re-export:

```rust
pub use add_issue::{AddIssue, AddIssueFailed, IssueAdded, add_issue};
```

- [ ] **Step 3: Run the usecase tests to verify they pass**

Run: `cargo test -p komrade-usecase`
Expected: PASS (three tests) — also proves the `#[command]` marker + `Command` impl compile for a valid command.

- [ ] **Step 4: Register `trybuild` + write the compile-fail (enforcement) test**

First register `trybuild`. In the root `Cargo.toml` `[workspace.dependencies]` (near `serde_json`):
```toml
trybuild = "1"
```
In `komrade-usecase/Cargo.toml` `[dev-dependencies]`:
```toml
trybuild = { workspace = true }
```

Then create `komrade-usecase/tests/ui/not_an_event.rs`:

```rust
use komrade_usecase::command;

// `String` is not an `Event` and `()` is not a `FailureEvent`, so the generated
// `Command` impl must fail to compile.
#[command]
async fn bad() -> Result<String, ()> {
    Ok(String::new())
}

fn main() {}
```

Create `komrade-usecase/tests/ui.rs`:

```rust
#[test]
fn command_rejects_non_event_result() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/ui/not_an_event.rs");
}
```

- [ ] **Step 5: Generate the expected compiler output and run the test**

Run: `TRYBUILD=overwrite cargo test -p komrade-usecase --test ui`
Then confirm stability: `cargo test -p komrade-usecase --test ui`
Expected: PASS. A `tests/ui/not_an_event.stderr` is produced; confirm it mentions `Event` is not implemented for `String` (the enforcement working). Commit the generated `.stderr`.

- [ ] **Step 6: Commit**

```bash
cargo fmt && cargo clippy -p komrade-usecase
git add Cargo.toml Cargo.lock komrade-usecase
git commit -m "feat(usecase): add_issue command + compile-time enforcement test"
```

---

### Task 7: Wire types — `Event::IssueAdded` + `AddIssueRequest`

Adds the SSE event variant and the request body to `komrade-api-spec`.

**Files:**
- Modify: `komrade-api-spec/src/event.rs` (new variant + test)
- Modify: `komrade-api-spec/src/issue.rs` (`AddIssueRequest` + test)
- Modify: `komrade-api-spec/src/lib.rs` (re-export `AddIssueRequest`)

**Interfaces:**
- Produces: `komrade_api_spec::Event::IssueAdded { number: IssueNumber, phase: PhaseId, title: String, description: String }`
- Produces: `komrade_api_spec::AddIssueRequest { title: String, description: String, phase: Option<PhaseId> }`

- [ ] **Step 1: Write the failing tests** — in `komrade-api-spec/src/event.rs`, add to the `tests` module:

```rust
    #[test]
    fn issue_added_roundtrip() {
        let event = Event::IssueAdded {
            number: komrade_kernel::IssueNumber::from(7),
            phase: komrade_kernel::PhaseId::new("backlog"),
            title: "Add dark mode".into(),
            description: "Respect the system preference.".into(),
        };
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(
            json,
            r#"{"type":"issue_added","number":7,"phase":"backlog","title":"Add dark mode","description":"Respect the system preference."}"#
        );
        let back: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(back, event);
    }
```

In `komrade-api-spec/src/issue.rs`, add to the `tests` module:

```rust
    #[test]
    fn add_issue_request_defaults_phase_to_none() {
        let req: AddIssueRequest =
            serde_json::from_str(r#"{"title":"T","description":"D"}"#).unwrap();
        assert_eq!(req.phase, None);
    }
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-api-spec issue_added_roundtrip add_issue_request_defaults_phase_to_none`
Expected: FAIL to compile — `Event::IssueAdded` and `AddIssueRequest` do not exist.

- [ ] **Step 3: Add the event variant** — in `komrade-api-spec/src/event.rs`, change the top import to `use komrade_kernel::{IssueNumber, PhaseId, SessionId};` and add a variant inside `enum Event`:

```rust
    /// An issue was created.
    IssueAdded {
        number: IssueNumber,
        phase: PhaseId,
        title: String,
        description: String,
    },
```

- [ ] **Step 4: Add the request type** — in `komrade-api-spec/src/issue.rs`, after `IssueSummary`:

```rust
/// Request body for `POST /api/issues`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AddIssueRequest {
    pub title: String,
    pub description: String,
    /// Target phase; the server defaults to `backlog` when absent.
    #[serde(default)]
    pub phase: Option<PhaseId>,
}
```

- [ ] **Step 5: Re-export it** — in `komrade-api-spec/src/lib.rs`, change the issue re-export line to:

```rust
pub use issue::{AddIssueRequest, IssueSummary, ListIssuesResponse};
```

- [ ] **Step 6: Run tests to verify they pass**

Run: `cargo test -p komrade-api-spec`
Expected: PASS.

- [ ] **Step 7: Commit**

```bash
cargo fmt
git add komrade-api-spec
git commit -m "feat(api-spec): add Event::IssueAdded and AddIssueRequest"
```

---

### Task 8: `IssuesOps::add` port + `POST /api/issues` route

Extends the existing issues port and router. api-server stays domain-agnostic.

**Files:**
- Modify: `komrade-api-server/src/ops/issues.rs` (add `add` to the trait)
- Modify: `komrade-api-server/src/routes/issues.rs` (handler + test)
- Modify: `komrade-api-server/src/lib.rs` (register route + `TestIssues::add`)

**Interfaces:**
- Consumes: `komrade_api_spec::{AddIssueRequest, IssueSummary}`
- Produces: `IssuesOps::add(&self, request: AddIssueRequest) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send`
- Produces route: `POST /api/issues` → `201 Created` with `IssueSummary`

- [ ] **Step 1: Write the failing route test** — in `komrade-api-server/src/routes/issues.rs`, add to the `tests` module:

```rust
    #[tokio::test]
    async fn add_issue_returns_created() {
        use komrade_api_spec::IssueSummary;
        let app = router(Arc::new(TestOps::default()));
        let body = serde_json::json!({ "title": "T", "description": "D" }).to_string();
        let resp = app
            .oneshot(
                Request::post("/api/issues")
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let issue: IssueSummary = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(issue.title, "T");
    }
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-api-server add_issue_returns_created`
Expected: FAIL — no `add` method / no POST route.

- [ ] **Step 3: Add `add` to the port** — replace the body of `komrade-api-server/src/ops/issues.rs`:

```rust
use std::future::Future;

use komrade_api_spec::{AddIssueRequest, IssueSummary};

use crate::ServerError;

/// Issue-related operations exposed by the API.
pub trait IssuesOps: Send + Sync {
    /// List all issues.
    fn list(&self) -> impl Future<Output = Result<Vec<IssueSummary>, ServerError>> + Send;

    /// Create an issue, returning the stored form.
    fn add(
        &self,
        request: AddIssueRequest,
    ) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send;
}
```

- [ ] **Step 4: Add the handler** — in `komrade-api-server/src/routes/issues.rs`, replace the imports at the top with:

```rust
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use komrade_api_spec::{AddIssueRequest, IssueSummary, ListIssuesResponse};

use crate::ops::IssuesOps;
use crate::{ServerError, ServerOps};
```
Add after the `list` handler:
```rust
/// `POST /api/issues` — create an issue.
pub async fn add<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Json(request): Json<AddIssueRequest>,
) -> Result<(StatusCode, Json<IssueSummary>), ServerError> {
    let issue = ops.issues().add(request).await?;
    Ok((StatusCode::CREATED, Json(issue)))
}
```

- [ ] **Step 5: Register the route + extend `TestIssues`** — in `komrade-api-server/src/lib.rs`:

Change the issues route line to chain POST:
```rust
        .route("/issues", get(routes::issues::list::<S>).post(routes::issues::add::<S>))
```
In `mod test_support`, change the spec import to:
```rust
    use komrade_api_spec::{AddIssueRequest, IssueNumber, IssueSummary, PhaseId, SessionSummary, Workflow};
```
Add an `add` impl inside `impl IssuesOps for TestIssues` (after `list`):
```rust
        #[allow(clippy::manual_async_fn)]
        fn add(
            &self,
            request: AddIssueRequest,
        ) -> impl std::future::Future<Output = Result<IssueSummary, ServerError>> + Send {
            async move {
                Ok(IssueSummary {
                    number: IssueNumber::from(1),
                    phase: request.phase.unwrap_or_else(|| PhaseId::from("backlog")),
                    title: request.title,
                    description: request.description,
                })
            }
        }
```

- [ ] **Step 6: Run tests to verify they pass**

Run: `cargo test -p komrade-api-server`
Expected: PASS (including `add_issue_returns_created`).

- [ ] **Step 7: Commit**

```bash
cargo fmt && cargo clippy -p komrade-api-server
git add komrade-api-server
git commit -m "feat(api-server): POST /api/issues via IssuesOps::add"
```

---

### Task 9: Composition — `ProdStore`, run the usecase, broadcast

Wires `add_issue` into production (`CoreIssues::add`, through a `ProdStore`, emitting `Event::IssueAdded`) and a dev stub (`DevIssues::add`).

**Files:**
- Modify: `komrade/Cargo.toml` (add `komrade-usecase`)
- Modify: `komrade/src/server/convert.rs` (`issue_added` projection)
- Modify: `komrade/src/server/core.rs` (`ProdStore`, `CoreIssues` over `SqliteStore`, `add`, error mapping)
- Modify: `komrade/src/bin/boris.rs` (pass the whole store)
- Modify: `komrade/src/server/dev.rs` (mutable `DevIssues` + `add`)

**Interfaces:**
- Consumes: `komrade_usecase::{Store, add_issue, AddIssueFailed, IssueAdded}`, `komrade_api_spec::AddIssueRequest`, `convert::issue_added`
- Produces: `CoreServer::new(client, store: SqliteStore)`, `IssuesOps::add` for `CoreIssues` and `DevIssues`

- [ ] **Step 1: Add the dependency** — in `komrade/Cargo.toml`, under `[dependencies]` add:

```toml
komrade-usecase.workspace = true
```

- [ ] **Step 2: Add the wire projection** — in `komrade/src/server/convert.rs`, add at the end:

```rust
/// Project a usecase [`IssueAdded`](komrade_usecase::IssueAdded) onto the wire event.
pub fn issue_added(added: &komrade_usecase::IssueAdded) -> wire::Event {
    wire::Event::IssueAdded {
        number: added.number,
        phase: added.phase.clone(),
        title: added.title.clone(),
        description: added.description.clone(),
    }
}
```

- [ ] **Step 3: Rework `CoreIssues` + add `ProdStore`** — in `komrade/src/server/core.rs`:

Update imports:
- Change `use komrade_api_spec::{self as wire, Event, IssueSummary, SessionSummary};` to add `AddIssueRequest`:
  `use komrade_api_spec::{self as wire, AddIssueRequest, Event, IssueSummary, SessionSummary};`
- Change `use komrade_store_sqlite::SqliteIssueRepository;` to
  `use komrade_store_sqlite::{SqliteCounters, SqliteIssueRepository, SqliteStore};`
- Add `use axum::http::StatusCode;`
- Change `use super::convert::{self, issue_summary};` to `use super::convert::{self, issue_added, issue_summary};`
- `use komrade_workflow::Workflow;` already present.

Change `CoreServer::new` to take the whole store, and build `CoreIssues` over it:
```rust
    pub fn new(client: Client<DefaultContext>, store: SqliteStore) -> Self {
        let events = EventBus::new();
        Self {
            sessions: CoreSessions {
                client: Arc::new(client),
                events: events.clone(),
            },
            issues: CoreIssues {
                store,
                events: events.clone(),
            },
            workflow: CoreWorkflow,
            events,
        }
    }
```

Replace the `CoreIssues` struct + impl with:
```rust
/// Issue operations backed by the SQLite store.
pub struct CoreIssues {
    store: SqliteStore,
    events: EventBus,
}

impl IssuesOps for CoreIssues {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<IssueSummary>, ServerError>> + Send {
        let repo = self.store.issues();
        async move {
            let issues = repo
                .list()
                .await
                .map_err(|e| ServerError::internal(e.to_string()))?;
            Ok(issues.into_iter().map(issue_summary).collect())
        }
    }

    #[allow(clippy::manual_async_fn)]
    fn add(
        &self,
        request: AddIssueRequest,
    ) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send {
        let store = ProdStore {
            store: self.store.clone(),
        };
        let events = self.events.clone();
        async move {
            match komrade_usecase::add_issue(&store, request.title, request.description, request.phase)
                .await
            {
                Ok(added) => {
                    events.emit(issue_added(&added));
                    Ok(IssueSummary {
                        number: added.number,
                        phase: added.phase,
                        title: added.title,
                        description: added.description,
                    })
                }
                Err(err) => Err(add_issue_error(err)),
            }
        }
    }
}

/// Adapts `SqliteStore` to the usecase [`Store`](komrade_usecase::Store) facade,
/// keeping `komrade-store-sqlite` free of any usecase-layer dependency.
struct ProdStore {
    store: SqliteStore,
}

impl komrade_usecase::Store for ProdStore {
    type Issues = SqliteIssueRepository;
    type Counters = SqliteCounters;
    fn issues(&self) -> SqliteIssueRepository {
        self.store.issues()
    }
    fn counters(&self) -> SqliteCounters {
        self.store.counters()
    }
    fn workflow(&self) -> Workflow {
        Workflow::default_workflow()
    }
}

/// Map a usecase failure onto an HTTP error.
fn add_issue_error(err: komrade_usecase::AddIssueFailed) -> ServerError {
    use komrade_usecase::AddIssueFailed;
    let message = err.to_string();
    match err {
        AddIssueFailed::UnknownPhase(_) => {
            ServerError::new(StatusCode::UNPROCESSABLE_ENTITY, message)
        }
        AddIssueFailed::Store(_) => ServerError::internal(message),
    }
}
```
(Keep the existing `CoreWorkflow` struct/impl below unchanged.)

- [ ] **Step 4: Simplify boris wiring** — in `komrade/src/bin/boris.rs`, replace the store/ops lines:

```rust
    let store = komrade_store_sqlite::SqliteStore::open().await?;
    let ops = Arc::new(CoreServer::new(client, store));
```

- [ ] **Step 5: Implement `DevIssues::add`** — in `komrade/src/server/dev.rs`:

Change the spec import to include `AddIssueRequest`:
```rust
use komrade_api_spec::{
    AddIssueRequest, Event, IssueNumber, IssueSummary, Phase, PhaseAction, PhaseId, SessionId,
    SessionSummary, Workflow,
};
```
Change `DevIssues` to mutable state + the bus:
```rust
/// Seeded issue operations for local UI development.
pub struct DevIssues {
    issues: Mutex<Vec<IssueSummary>>,
    events: EventBus,
}
```
In `DevServer::new`, change the `issues` init to:
```rust
            issues: DevIssues {
                issues: Mutex::new(seed_issues()),
                events: events.clone(),
            },
```
Replace the whole `impl IssuesOps for DevIssues { ... }` block with:
```rust
impl IssuesOps for DevIssues {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<IssueSummary>, ServerError>> + Send {
        let issues = self.issues.lock().unwrap().clone();
        async move { Ok(issues) }
    }

    #[allow(clippy::manual_async_fn)]
    fn add(
        &self,
        request: AddIssueRequest,
    ) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send {
        let phase = request.phase.unwrap_or_else(|| PhaseId::from("backlog"));
        let summary = {
            let mut issues = self.issues.lock().unwrap();
            let number =
                IssueNumber::from(issues.iter().map(|i| i.number.value()).max().unwrap_or(0) + 1);
            let summary = IssueSummary {
                number,
                phase: phase.clone(),
                title: request.title.clone(),
                description: request.description.clone(),
            };
            issues.push(summary.clone());
            summary
        };
        self.events.emit(Event::IssueAdded {
            number: summary.number,
            phase,
            title: request.title,
            description: request.description,
        });
        async move { Ok(summary) }
    }
}
```

- [ ] **Step 6: Build + test the workspace**

Run: `cargo test -p komrade`
Then: `cargo build`
Expected: compiles; `core_server_is_send_and_sync` still passes (proves `CoreIssues::add`'s future is `Send`).

- [ ] **Step 7: Manual smoke test (dev daemon)**

Run in one shell: `cargo run --bin dimitri`
In another:
```bash
curl -sS -X POST localhost:8080/api/issues -H 'content-type: application/json' \
  -d '{"title":"Smoke","description":"from curl"}' -i
```
Expected: `HTTP/1.1 201 Created` and a JSON `IssueSummary` with `"phase":"backlog"` and a fresh number; `curl -sS localhost:8080/api/issues` then lists it. (Stop `dimitri` afterward.)

- [ ] **Step 8: Commit**

```bash
cargo fmt && cargo clippy -p komrade
git add komrade/Cargo.toml komrade/src Cargo.lock
git commit -m "feat(komrade): wire add_issue usecase via ProdStore + DevIssues"
```

---

### Task 10: api-client — `IssuesApi::add`

Adds a JSON POST helper and the client method.

**Files:**
- Modify: `komrade-api-client/src/lib.rs` (`post_json` helper + re-export `AddIssueRequest`)
- Modify: `komrade-api-client/src/issues.rs` (`add` method)

**Interfaces:**
- Consumes: `komrade_api_spec::{AddIssueRequest, IssueSummary}`
- Produces: `ApiClient::post_json`, `IssuesApi::add(&self, request: &AddIssueRequest) -> Result<IssueSummary, RequestError<IssuesError>>`

- [ ] **Step 1: Add the JSON POST helper** — in `komrade-api-client/src/lib.rs`, add to `impl ApiClient` (after `post_empty`):

```rust
    /// POST a JSON body and decode a JSON response; succeeds on any 2xx.
    pub(crate) async fn post_json<B, T, E>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, RequestError<E>>
    where
        B: serde::Serialize,
        T: DeserializeOwned,
        E: ApiError,
    {
        let resp = self.client.post(self.url(path)).json(body).send().await?;
        if resp.status().is_success() {
            Ok(resp.json::<T>().await?)
        } else {
            Err(Self::error(resp).await)
        }
    }
```
Change the re-export block to add `AddIssueRequest`:
```rust
pub use komrade_api_spec::{
    AddIssueRequest, Event, HealthResponse, IssueSummary, ListIssuesResponse, Phase, PhaseAction,
    PhaseId, SessionId, SessionSummary, Workflow,
};
```

- [ ] **Step 2: Add the `add` method** — in `komrade-api-client/src/issues.rs`, change the import line to:

```rust
use komrade_api_spec::{AddIssueRequest, IssueSummary, ListIssuesResponse};
```
Add to `impl IssuesApi<'_>` (after `list`):
```rust
    pub async fn add(
        &self,
        request: &AddIssueRequest,
    ) -> Result<IssueSummary, RequestError<IssuesError>> {
        self.0.post_json("/issues", request).await
    }
```

- [ ] **Step 3: Verify it builds**

Run: `cargo build -p komrade-api-client`
Expected: compiles clean.

- [ ] **Step 4: Commit**

```bash
cargo fmt && cargo clippy -p komrade-api-client
git add komrade-api-client
git commit -m "feat(api-client): IssuesApi::add via post_json"
```

---

### Task 11: Console — create via API + insert on `IssueAdded`

Switches the create button from local minting to a real POST, inserts the new card when the `IssueAdded` SSE event arrives, and removes the `next_number()` stopgap.

**Files:**
- Modify: `komrade-console/src/app/features/tickets/states/store.rs` (drop `add`/`next_number`; subscribe to `IssueAdded`)
- Modify: `komrade-console/src/app/features/kanban/lane.rs` (POST on save)

**Interfaces:**
- Consumes: `komrade_api_client::{AddIssueRequest, Event, IssueSummary}`, `use_console_events`, `use_api_client`

- [ ] **Step 1: Subscribe to `IssueAdded` and drop the stopgap** — in `komrade-console/src/app/features/tickets/states/store.rs`:

Delete the `add` method, the `next_number()` function, and `use std::sync::atomic::{AtomicU64, Ordering};`.

Change the top imports to:
```rust
use std::collections::HashMap;

use dioxus::prelude::*;
use komrade_api_client::{Event, IssueSummary, PhaseId};

use crate::app::core::client::use_api_client;
use crate::app::core::events::use_console_events;
use crate::app::features::tickets::{Ticket, TicketId, TicketState};
```
(Drop `IssueNumber` from the `tickets::{...}` import — it was only used by `next_number`. Keep `PhaseId` only if `in_phase`/`move_to` still use it; they do.)

In `use_tickets_store_provider`, after the existing `use_future(...)` that loads issues, add:
```rust
    use_console_events(move |event| {
        if let Event::IssueAdded {
            number,
            phase,
            title,
            description,
        } = event
        {
            let ticket = Ticket::new(IssueSummary {
                number,
                phase,
                title,
                description,
            });
            tickets.write().insert(ticket.id.clone(), ticket);
        }
    });
```

- [ ] **Step 2: POST on save** — in `komrade-console/src/app/features/kanban/lane.rs`:

Add imports (with the other `use` lines):
```rust
use komrade_api_client::AddIssueRequest;

use crate::app::core::client::use_api_client;
```
In `LaneColumn`, add near `let store = use_tickets_store();`:
```rust
    let client = use_api_client();
```
Replace the `save` closure with a POST (the card is inserted when the `IssueAdded` event returns over SSE, so no local insert):
```rust
    let save = {
        let phase_id = phase.id.clone();
        move |_| {
            let title = new_title().trim().to_string();
            if !title.is_empty() {
                let request = AddIssueRequest {
                    title,
                    description: new_description().trim().to_string(),
                    phase: Some(phase_id.clone()),
                };
                let client = client.clone();
                spawn(async move {
                    let _ = client.issues().add(&request).await;
                });
                new_title.set(String::new());
                new_description.set(String::new());
                adding.set(false);
            }
        }
    };
```

- [ ] **Step 3: Verify the console builds**

Run: `cargo build -p komrade-console`
Expected: compiles clean (no unused-import or dead-code warnings for the removed `add`/`next_number`).

- [ ] **Step 4: Manual end-to-end check (optional but recommended)**

Build the console bundle, serve via `dimitri` (or `boris`), add a ticket in a lane, and confirm the card appears (it arrives via the `IssueAdded` SSE event, not a local insert). Follow the project's existing console build/serve steps.

- [ ] **Step 5: Commit**

```bash
cargo fmt && cargo clippy -p komrade-console
git add komrade-console
git commit -m "feat(console): create issues via API and insert on IssueAdded SSE"
```

---

## Self-Review

**Spec coverage:**
- Compile-time Command → Event enforcement → Tasks 4–6 (traits, macro, `trybuild` compile-fail).
- `komrade-usecase` + `komrade-usecase-macros` split → Tasks 4, 5.
- `#[command]`/`#[query]` on functions; single `Store` DI facade (no per-port context) → Tasks 4, 5, 6.
- Counter registry (`komrade-counter`) + SQLite impl + `next_issue_number` generator function → Tasks 1, 2, 3.
- Commands return events; composition broadcasts success, returns failure → Task 9 (`CoreIssues::add` emits + `add_issue_error`).
- `add_issue` two-domain flow (validate phase / mint / create), default backlog → Task 6.
- Route `POST /api/issues` on existing `IssuesOps` → Tasks 7, 8.
- `Event::IssueAdded` over SSE → Tasks 7, 9.
- Retire console `next_number()` stopgap → Task 11.
- `#[query]` defined but no query usecase wired (intentional) → Tasks 4, 5.

**Placeholder scan:** No TBD/TODO; every code step shows complete code.

**Type consistency:** `Counter`/`Counters`/`CounterError`, `SqliteCounters`/`SqliteCounter`, `next_issue_number`/`NumberError`, `Store`, `Event`/`FailureEvent`/`Command`/`Query`, `add_issue`/`AddIssue`/`IssueAdded`/`AddIssueFailed`, `AddIssueRequest`, `Event::IssueAdded`, `IssuesOps::add`, `IssuesApi::add`, `ProdStore`, `convert::issue_added`, `add_issue_error` are referenced with identical signatures across tasks. `CoreServer::new(client, store: SqliteStore)` is used consistently by Task 9's boris change. The macro-derived marker for `add_issue` is `AddIssue` (PascalCase of the fn name).

## Execution Handoff

*(Offered after save — see message.)*
