# Usecase Layer + `AddIssue` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a compile-time-enforced usecase (Command → Event) layer behind the api-server, and implement `AddIssue` (`POST /api/issues`) end to end so creating an issue mints it server-side and streams an `IssueAdded` event to the console over SSE.

**Architecture:** A new `komrade-usecase` crate holds usecase functions annotated with a `#[command]` proc-macro from `komrade-usecase-macros`. The macro generates a `Command` impl whose associated-type bounds force `Result<Ok: Event, Err: FailureEvent>` — it will not compile otherwise. Commands *return* their event; the `komrade` composition crate broadcasts success onto the existing `EventBus`/SSE and maps failure to an HTTP error. Dependency injection is by generics over a `Ctx` trait (the repo uses RPITIT and is not object-safe).

**Tech Stack:** Rust 2024, tokio, axum 0.8, turso (SQLite), serde, thiserror, syn 2 / quote (proc-macro), trybuild (macro test), Dioxus/WASM (console).

## Global Constraints

- Rust edition 2024, `rust-version = "1.92"` (workspace values — copy verbatim into new crate manifests).
- Error handling: `thiserror` enums; never `#[from]` across module boundaries.
- Async trait methods use `impl Future<Output = ...> + Send`, NOT `#[async_trait]` (matches `IssueRepository` / `ServerOps`). In impls that need it, add `#[allow(clippy::manual_async_fn)]`.
- One sentence per line in docs/markdown and doc comments.
- Comments explain the non-obvious *why*, never restate the code.
- `komrade-usecase` must NOT depend on `komrade-store-sqlite`, `komrade-api-*`, or any SSE/broadcast machinery.
- New wire types live in `komrade-api-spec`; the api-server speaks only wire types (never depends on `komrade-usecase`).
- Run `cargo fmt` and `cargo clippy` clean before each commit.

---

### Task 1: Repository `create` (domain + SQLite)

Adds `NewIssue` and `IssueRepository::create` (assigns the number), plus the SQLite implementation. The trait method and its only impl land together to keep the build green.

**Files:**
- Modify: `komrade-issue/src/lib.rs` (add `NewIssue`)
- Modify: `komrade-issue/src/repository.rs` (add `create` to the trait)
- Modify: `komrade-store-sqlite/src/issue.rs` (implement `create` + test)

**Interfaces:**
- Produces: `komrade_issue::NewIssue { phase: PhaseId, title: String, description: String }`
- Produces: `IssueRepository::create(&self, new: NewIssue) -> impl Future<Output = Result<Issue, IssueRepositoryError>> + Send`

- [ ] **Step 1: Write the failing test** — append to the `tests` module in `komrade-store-sqlite/src/issue.rs` (before the closing `}`), and add `NewIssue` to the test import:

```rust
    #[tokio::test]
    async fn create_assigns_increasing_numbers() {
        let store = SqliteStore::open_at(":memory:").await.unwrap();
        let repo = store.issues();
        let a = repo
            .create(NewIssue {
                phase: PhaseId::new("backlog"),
                title: "A".into(),
                description: "d".into(),
            })
            .await
            .unwrap();
        let b = repo
            .create(NewIssue {
                phase: PhaseId::new("backlog"),
                title: "B".into(),
                description: "d".into(),
            })
            .await
            .unwrap();
        assert_eq!(a.number, IssueNumber::from(1));
        assert_eq!(b.number, IssueNumber::from(2));
        assert_eq!(repo.list().await.unwrap().len(), 2);
    }
```

Change the module's use of `komrade_issue` at the top of the `tests` module from `use komrade_issue::IssueRepository;` to `use komrade_issue::{IssueRepository, NewIssue};`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p komrade-store-sqlite create_assigns_increasing_numbers`
Expected: FAIL to compile — `NewIssue` unresolved and no method `create`.

- [ ] **Step 3: Add `NewIssue` to the domain** — in `komrade-issue/src/lib.rs`, after the `Issue` struct:

```rust
/// The data needed to create an [`Issue`]; the number is assigned on insert.
#[derive(Clone, Debug, PartialEq)]
pub struct NewIssue {
    pub phase: PhaseId,
    pub title: String,
    pub description: String,
}
```

- [ ] **Step 4: Add `create` to the trait** — in `komrade-issue/src/repository.rs`, change `use crate::Issue;` to `use crate::{Issue, NewIssue};`, then add this method to `trait IssueRepository` (after `save`):

```rust
    /// Create a new issue, assigning its number, and return the stored issue.
    fn create(&self, new: NewIssue)
        -> impl Future<Output = Result<Issue, IssueRepositoryError>> + Send;
```

- [ ] **Step 5: Implement `create` for SQLite** — in `komrade-store-sqlite/src/issue.rs`, change the import `use komrade_issue::{Issue, IssueRepository, IssueRepositoryError};` to add `NewIssue`, then add this method inside `impl IssueRepository for SqliteIssueRepository` (after `save`):

```rust
    async fn create(&self, new: NewIssue) -> Result<Issue, IssueRepositoryError> {
        // Allocate the next number in-db rather than trusting the caller.
        let mut rows = self
            .conn
            .query("SELECT COALESCE(MAX(number), 0) + 1 FROM issues", ())
            .await
            .map_err(backend)?;
        let number = match rows.next().await.map_err(backend)? {
            Some(row) => issue_number(&row, 0)?,
            None => IssueNumber::from(1),
        };
        self.conn
            .execute(
                "INSERT INTO issues (number, phase, title, description) \
                 VALUES (?1, ?2, ?3, ?4)",
                (
                    number.value() as i64,
                    new.phase.as_str().to_string(),
                    new.title.clone(),
                    new.description.clone(),
                ),
            )
            .await
            .map_err(backend)?;
        Ok(Issue {
            number,
            phase: new.phase,
            title: new.title,
            description: new.description,
        })
    }
```

- [ ] **Step 6: Run tests to verify they pass**

Run: `cargo test -p komrade-issue -p komrade-store-sqlite`
Expected: PASS (including the new `create_assigns_increasing_numbers`).

- [ ] **Step 7: Commit**

```bash
cargo fmt && cargo clippy -p komrade-issue -p komrade-store-sqlite
git add komrade-issue komrade-store-sqlite
git commit -m "feat(issue): add IssueRepository::create assigning the number"
```

---

### Task 2: `komrade-usecase` crate — marker traits + `Ctx`

Creates the layer crate with the enforcement traits and the DI context trait. No macro usage yet.

**Files:**
- Modify: `Cargo.toml` (workspace: add member + dep paths + macro build-deps)
- Create: `komrade-usecase/Cargo.toml`
- Create: `komrade-usecase/src/lib.rs`
- Create: `komrade-usecase/src/traits.rs`
- Create: `komrade-usecase/src/context.rs`

**Interfaces:**
- Produces: `komrade_usecase::{Event, FailureEvent, Command, Query, Ctx}`

- [ ] **Step 1: Register the crate + shared deps in the workspace** — in the root `Cargo.toml`:

Add to `[workspace] members` (after `"komrade-workflow",`):
```toml
    "komrade-usecase",
    "komrade-usecase-macros",
```
Add to `[workspace.dependencies]` (path deps, near the other `komrade-*` entries):
```toml
komrade-usecase = { path = "komrade-usecase" }
komrade-usecase-macros = { path = "komrade-usecase-macros" }
```
Add to `[workspace.dependencies]` (proc-macro toolchain, near `serde_json`):
```toml
syn = { version = "2", features = ["full"] }
quote = "1"
proc-macro2 = "1"
trybuild = "1"
```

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
komrade-usecase-macros.workspace = true
serde.workspace = true
thiserror.workspace = true

[dev-dependencies]
tokio = { workspace = true, features = ["rt", "macros"] }
serde_json = "1"
trybuild = { workspace = true }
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

/// A failure that is both an error and an event — an outcome returned to the
/// caller.
pub trait FailureEvent: Event + std::error::Error {}

/// A mutating usecase: succeeds with an [`Event`], fails with a
/// [`FailureEvent`].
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

- [ ] **Step 4: Write the `Ctx` trait** — create `komrade-usecase/src/context.rs`:

```rust
//! The dependency-injection seam for usecases.
//!
//! `IssueRepository` returns `impl Future` (RPITIT) and so is not object-safe;
//! usecases take `&C: Ctx` generically rather than a boxed trait object.

use komrade_issue::IssueRepository;
use komrade_workflow::Workflow;

/// The ports a usecase may reach for.
pub trait Ctx: Send + Sync {
    type Issues: IssueRepository;

    /// The issue repository.
    fn issues(&self) -> &Self::Issues;

    /// The active workflow (phase definitions).
    fn workflow(&self) -> &Workflow;
}
```

- [ ] **Step 5: Write `lib.rs`** — create `komrade-usecase/src/lib.rs`:

```rust
//! The application/usecase layer: commands and queries behind the api-server.

mod context;
mod traits;

pub use context::Ctx;
pub use traits::{Command, Event, FailureEvent, Query};
```

- [ ] **Step 6: Verify it builds**

Run: `cargo build -p komrade-usecase`
Expected: compiles clean.

- [ ] **Step 7: Commit**

```bash
cargo fmt
git add Cargo.toml Cargo.lock komrade-usecase
git commit -m "feat(usecase): add komrade-usecase crate with Command/Event/Ctx traits"
```

---

### Task 3: `komrade-usecase-macros` — `#[command]` / `#[query]`

The proc-macro crate. Parses the annotated function's return type, derives a PascalCase marker type, and emits a `Command`/`Query` impl. Re-exports it from `komrade-usecase`.

**Files:**
- Create: `komrade-usecase-macros/Cargo.toml`
- Create: `komrade-usecase-macros/src/lib.rs`
- Modify: `komrade-usecase/Cargo.toml` (already deps macros — no change)
- Modify: `komrade-usecase/src/lib.rs` (re-export the macros)

**Interfaces:**
- Produces: attribute macros `komrade_usecase_macros::{command, query}`, re-exported as `komrade_usecase::{command, query}`
- Consumes: `komrade_usecase::{Command, Query}` (referenced by generated code via absolute path `::komrade_usecase::…`)

- [ ] **Step 1: Create `komrade-usecase-macros/Cargo.toml`**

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

- [ ] **Step 2: Write the macro** — create `komrade-usecase-macros/src/lib.rs`:

```rust
//! `#[command]` / `#[query]` attribute macros.
//!
//! Each reads the annotated function's `-> Result<Ok, Err>` return type,
//! derives a PascalCase marker type from the function name, and emits a
//! `Command` (resp. `Query`) impl. The trait's associated-type bounds are what
//! force adherence: a command whose `Ok` is not an `Event` fails to compile.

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

- [ ] **Step 3: Re-export the macros from the layer** — in `komrade-usecase/src/lib.rs`, add below the existing `pub use`:

```rust
pub use komrade_usecase_macros::{command, query};
```

- [ ] **Step 4: Verify it builds**

Run: `cargo build -p komrade-usecase-macros -p komrade-usecase`
Expected: both compile clean.

- [ ] **Step 5: Commit**

```bash
cargo fmt
git add Cargo.lock komrade-usecase-macros komrade-usecase/src/lib.rs
git commit -m "feat(usecase): add #[command]/#[query] proc-macros"
```

---

### Task 4: `add_issue` usecase + events + enforcement test

The first real command. Defines `IssueAdded` / `AddIssueFailed`, the `add_issue` function, unit tests against an in-memory repo, and a `trybuild` test proving a non-event command fails to compile.

**Files:**
- Create: `komrade-usecase/src/add_issue.rs`
- Modify: `komrade-usecase/src/lib.rs` (module + re-exports)
- Create: `komrade-usecase/tests/ui.rs`
- Create: `komrade-usecase/tests/ui/not_an_event.rs`

**Interfaces:**
- Consumes: `komrade_usecase::{Ctx, Event, FailureEvent, command}`, `komrade_issue::NewIssue`
- Produces: `komrade_usecase::{IssueAdded, AddIssueFailed}` and `add_issue<C: Ctx>(&C, String, String, Option<PhaseId>) -> Result<IssueAdded, AddIssueFailed>`
- Produces marker type `komrade_usecase::AddIssue` (implements `Command`)

- [ ] **Step 1: Write the usecase + events + tests** — create `komrade-usecase/src/add_issue.rs`:

```rust
//! `add_issue`: create an issue in a workflow phase (defaulting to backlog).
//!
//! Spans two domains — it reads the [`Workflow`](komrade_workflow::Workflow) to
//! validate the phase, then writes an issue via the repository. Landing in a
//! phase can *trigger* actions (auto_play); that is a downstream reactor on
//! [`IssueAdded`], not this command's concern.

use komrade_issue::{IssueRepository, NewIssue};
use komrade_kernel::{IssueNumber, PhaseId};
use serde::Serialize;

use crate::{Ctx, Event, FailureEvent, command};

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
    /// The issue store rejected the write.
    #[error("issue store error: {0}")]
    Store(String),
}

impl Event for AddIssueFailed {
    const KIND: &'static str = "add_issue_failed";
}

impl FailureEvent for AddIssueFailed {}

/// Create an issue in `phase` (defaulting to `backlog`).
#[command]
pub async fn add_issue<C: Ctx>(
    cx: &C,
    title: String,
    description: String,
    phase: Option<PhaseId>,
) -> Result<IssueAdded, AddIssueFailed> {
    let phase = phase.unwrap_or_else(|| PhaseId::from("backlog"));
    if cx.workflow().phase(&phase).is_none() {
        return Err(AddIssueFailed::UnknownPhase(phase));
    }
    let issue = cx
        .issues()
        .create(NewIssue {
            phase,
            title,
            description,
        })
        .await
        .map_err(|e| AddIssueFailed::Store(e.to_string()))?;
    Ok(IssueAdded {
        number: issue.number,
        phase: issue.phase,
        title: issue.title,
        description: issue.description,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use komrade_issue::{Issue, IssueRepository, IssueRepositoryError};
    use komrade_workflow::Workflow;

    use super::*;

    #[derive(Default)]
    struct MockRepo {
        issues: Mutex<Vec<Issue>>,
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
        async fn create(&self, new: NewIssue) -> Result<Issue, IssueRepositoryError> {
            let mut all = self.issues.lock().unwrap();
            let number =
                IssueNumber::from(all.iter().map(|i| i.number.value()).max().unwrap_or(0) + 1);
            let issue = Issue {
                number,
                phase: new.phase,
                title: new.title,
                description: new.description,
            };
            all.push(issue.clone());
            Ok(issue)
        }
    }

    struct TestCtx {
        issues: MockRepo,
        workflow: Workflow,
    }

    impl Ctx for TestCtx {
        type Issues = MockRepo;
        fn issues(&self) -> &MockRepo {
            &self.issues
        }
        fn workflow(&self) -> &Workflow {
            &self.workflow
        }
    }

    fn ctx() -> TestCtx {
        TestCtx {
            issues: MockRepo::default(),
            workflow: Workflow::default_workflow(),
        }
    }

    #[tokio::test]
    async fn defaults_to_backlog_and_assigns_number() {
        let cx = ctx();
        let added = add_issue(&cx, "Title".into(), "Desc".into(), None)
            .await
            .unwrap();
        assert_eq!(added.phase, PhaseId::from("backlog"));
        assert_eq!(added.number, IssueNumber::from(1));
        assert_eq!(added.title, "Title");
        assert_eq!(added.description, "Desc");
    }

    #[tokio::test]
    async fn rejects_unknown_phase() {
        let cx = ctx();
        let err = add_issue(&cx, "T".into(), "D".into(), Some(PhaseId::from("nope")))
            .await
            .unwrap_err();
        assert_eq!(err, AddIssueFailed::UnknownPhase(PhaseId::from("nope")));
    }

    #[tokio::test]
    async fn assigns_increasing_numbers() {
        let cx = ctx();
        let a = add_issue(&cx, "A".into(), String::new(), None)
            .await
            .unwrap();
        let b = add_issue(&cx, "B".into(), String::new(), None)
            .await
            .unwrap();
        assert_eq!(a.number, IssueNumber::from(1));
        assert_eq!(b.number, IssueNumber::from(2));
    }
}
```

- [ ] **Step 2: Wire the module + re-exports** — in `komrade-usecase/src/lib.rs`, add `mod add_issue;` with the other `mod`s and add the re-export:

```rust
pub use add_issue::{AddIssue, AddIssueFailed, IssueAdded, add_issue};
```

- [ ] **Step 3: Run the usecase tests to verify they pass**

Run: `cargo test -p komrade-usecase`
Expected: PASS (three tests) — this also proves the `#[command]` marker + `Command` impl compile for a valid command.

- [ ] **Step 4: Write the compile-fail (enforcement) test** — create `komrade-usecase/tests/ui/not_an_event.rs`:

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
Then run again to confirm it is stable: `cargo test -p komrade-usecase --test ui`
Expected: PASS. A `tests/ui/not_an_event.stderr` file is produced showing the unsatisfied `Event` / `FailureEvent` bounds. Confirm that `.stderr` mentions `Event` is not implemented for `String` (that is the enforcement working).

- [ ] **Step 6: Commit**

```bash
cargo fmt && cargo clippy -p komrade-usecase
git add komrade-usecase
git commit -m "feat(usecase): add_issue command + compile-time enforcement test"
```

---

### Task 5: Wire types — `Event::IssueAdded` + `AddIssueRequest`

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

### Task 6: `IssuesOps::add` port + `POST /api/issues` route

Extends the existing issues port and router. api-server stays domain-agnostic.

**Files:**
- Modify: `komrade-api-server/src/ops/issues.rs` (add `add` to the trait)
- Modify: `komrade-api-server/src/routes/issues.rs` (add handler + test)
- Modify: `komrade-api-server/src/lib.rs` (register route + `TestIssues::add`)

**Interfaces:**
- Consumes: `komrade_api_spec::{AddIssueRequest, IssueSummary}`
- Produces: `IssuesOps::add(&self, request: AddIssueRequest) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send`
- Produces route: `POST /api/issues` → `201 Created` with `IssueSummary`

- [ ] **Step 1: Write the failing route test** — in `komrade-api-server/src/routes/issues.rs`, add to the `tests` module (and add `StatusCode`/`json` usage):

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
Expected: FAIL — no `add` method / no POST route (404 or compile error).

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

- [ ] **Step 4: Add the handler** — in `komrade-api-server/src/routes/issues.rs`, update imports and add the handler:

Change the imports at the top to:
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
In `mod test_support`, add to the `use` line the needed spec types:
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

### Task 7: Composition adapters — run the usecase + broadcast

Wires `add_issue` into production (`CoreIssues::add`, through the usecase, emitting `Event::IssueAdded`) and provides a dev stub (`DevIssues::add`). This is where the layers meet.

**Files:**
- Modify: `komrade/Cargo.toml` (add `komrade-usecase` dep)
- Modify: `komrade/src/server/convert.rs` (`issue_added` projection)
- Modify: `komrade/src/server/core.rs` (`IssueCtx`, `CoreIssues::add`, error mapping, pass `EventBus` into `CoreIssues`)
- Modify: `komrade/src/server/dev.rs` (mutable `DevIssues` + `add`)

**Interfaces:**
- Consumes: `komrade_usecase::{Ctx, add_issue, AddIssueFailed, IssueAdded}`, `komrade_api_spec::AddIssueRequest`, `convert::issue_added`
- Produces: `IssuesOps::add` for both `CoreIssues` and `DevIssues`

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

- [ ] **Step 3: Implement `CoreIssues::add`** — in `komrade/src/server/core.rs`:

Update imports:
- Change `use komrade_api_spec::{self as wire, Event, IssueSummary, SessionSummary};` to add `AddIssueRequest`:
  `use komrade_api_spec::{self as wire, AddIssueRequest, Event, IssueSummary, SessionSummary};`
- Add `use axum::http::StatusCode;`
- Change `use super::convert::{self, issue_summary};` to `use super::convert::{self, issue_added, issue_summary};`

Change the `CoreIssues` struct to carry the bus and update its construction:
```rust
/// Issue operations backed by the SQLite store.
pub struct CoreIssues {
    repo: SqliteIssueRepository,
    events: EventBus,
}
```
In `CoreServer::new`, change the `issues` field init to:
```rust
            issues: CoreIssues {
                repo: issues,
                events: events.clone(),
            },
```

Add an `IssueCtx` + `add` impl. Append the `add` method inside `impl IssuesOps for CoreIssues` (after `list`):
```rust
    #[allow(clippy::manual_async_fn)]
    fn add(
        &self,
        request: AddIssueRequest,
    ) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send {
        let repo = self.repo.clone();
        let events = self.events.clone();
        async move {
            let cx = IssueCtx {
                issues: repo,
                workflow: Workflow::default_workflow(),
            };
            match komrade_usecase::add_issue(&cx, request.title, request.description, request.phase)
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
```
Add these below the `CoreIssues` impl block:
```rust
/// The usecase context for production: the SQLite repo + the default workflow.
struct IssueCtx {
    issues: SqliteIssueRepository,
    workflow: Workflow,
}

impl komrade_usecase::Ctx for IssueCtx {
    type Issues = SqliteIssueRepository;
    fn issues(&self) -> &SqliteIssueRepository {
        &self.issues
    }
    fn workflow(&self) -> &Workflow {
        &self.workflow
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

- [ ] **Step 4: Implement `DevIssues::add`** — in `komrade/src/server/dev.rs`:

Change the imports to add `AddIssueRequest` and `Mutex`:
- Add `use std::sync::Mutex;` is already imported at the top (used by `DevSessions`); confirm it is present.
- Change the spec import to include `AddIssueRequest`:
  `use komrade_api_spec::{AddIssueRequest, Event, IssueNumber, IssueSummary, Phase, PhaseAction, PhaseId, SessionId, SessionSummary, Workflow};`

Change `DevIssues` to hold mutable state + the bus:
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
            let number = IssueNumber::from(
                issues.iter().map(|i| i.number.value()).max().unwrap_or(0) + 1,
            );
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

- [ ] **Step 5: Build + test the workspace**

Run: `cargo test -p komrade`
Then: `cargo build`
Expected: compiles and `core_server_is_send_and_sync` still passes (proves `CoreIssues::add`'s future is `Send`).

- [ ] **Step 6: Manual smoke test (dev daemon)**

Run in one shell: `cargo run --bin dimitri`
In another: `curl -sS -X POST localhost:8080/api/issues -H 'content-type: application/json' -d '{"title":"Smoke","description":"from curl"}' -i`
Expected: `HTTP/1.1 201 Created` and a JSON `IssueSummary` with `"phase":"backlog"` and a fresh number. Then `curl -sS localhost:8080/api/issues` shows it in the list. (Stop `dimitri` afterward.)

- [ ] **Step 7: Commit**

```bash
cargo fmt && cargo clippy -p komrade
git add komrade/Cargo.toml komrade/src Cargo.lock
git commit -m "feat(komrade): wire add_issue usecase into CoreIssues + DevIssues"
```

---

### Task 8: api-client — `IssuesApi::add`

Adds a JSON POST helper and the client method, so the console (and any Rust consumer) can create issues.

**Files:**
- Modify: `komrade-api-client/src/lib.rs` (`post_json` helper + re-export `AddIssueRequest`)
- Modify: `komrade-api-client/src/issues.rs` (`add` method + test)

**Interfaces:**
- Consumes: `komrade_api_spec::{AddIssueRequest, IssueSummary}`
- Produces: `ApiClient::post_json`, `IssuesApi::add(&self, request: &AddIssueRequest) -> Result<IssueSummary, RequestError<IssuesError>>`

- [ ] **Step 1: Add the JSON POST helper** — in `komrade-api-client/src/lib.rs`, add a method to `impl ApiClient` (after `post_empty`):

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
Add `AddIssueRequest` and `IssueSummary` to the re-export block:
```rust
pub use komrade_api_spec::{
    AddIssueRequest, Event, HealthResponse, IssueSummary, ListIssuesResponse, Phase, PhaseAction,
    PhaseId, SessionId, SessionSummary, Workflow,
};
```

- [ ] **Step 2: Add the `add` method + test** — replace `komrade-api-client/src/issues.rs` body's `impl IssuesApi` and imports:

Change the import line to:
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

### Task 9: Console — create via API + insert on `IssueAdded`

Switches the create button from local minting to a real POST, and inserts the new card when the `IssueAdded` SSE event arrives. Removes the `next_number()` stopgap.

**Files:**
- Modify: `komrade-console/src/app/features/tickets/states/store.rs` (drop `add`/`next_number`; subscribe to `IssueAdded`)
- Modify: `komrade-console/src/app/features/kanban/lane.rs` (POST on save)

**Interfaces:**
- Consumes: `komrade_api_client::{AddIssueRequest, Event, IssueSummary}`, `use_console_events`, `use_api_client`

- [ ] **Step 1: Subscribe to `IssueAdded` and drop the stopgap** — in `komrade-console/src/app/features/tickets/states/store.rs`:

Remove the now-unused imports and helper:
- Delete `use std::sync::atomic::{AtomicU64, Ordering};`
- Delete the entire `add` method (lines defining `pub fn add(&self, ...) -> TicketId { ... }`).
- Delete the entire `next_number()` function at the bottom.

Change the top imports to:
```rust
use std::collections::HashMap;

use dioxus::prelude::*;
use komrade_api_client::{Event, IssueSummary, PhaseId};

use crate::app::core::client::use_api_client;
use crate::app::core::events::use_console_events;
use crate::app::features::tickets::{Ticket, TicketId, TicketState};
```
(Note: `IssueNumber` and `PhaseId` may now be unused depending on remaining methods — keep `PhaseId` if `in_phase`/`move_to` still reference it; drop `IssueNumber` from the `tickets::{...}` import since `next_number` is gone.)

In `use_tickets_store_provider`, after the existing `use_future(...)` that loads issues, add the SSE subscription:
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

Add imports near the top (with the other `use` lines):
```rust
use komrade_api_client::AddIssueRequest;

use crate::app::core::client::use_api_client;
```
In `LaneColumn`, add a client handle near `let store = use_tickets_store();`:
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

Build the console bundle and serve it via `dimitri` (or `boris`), open the board, add a ticket in a lane, and confirm the card appears (it arrives via the `IssueAdded` SSE event, not a local insert). Follow the project's existing console build/serve steps.

- [ ] **Step 5: Commit**

```bash
cargo fmt && cargo clippy -p komrade-console
git add komrade-console
git commit -m "feat(console): create issues via API and insert on IssueAdded SSE"
```

---

## Self-Review

**Spec coverage:**
- Compile-time Command → Event enforcement → Tasks 2–4 (traits, macro, `trybuild` compile-fail).
- `komrade-usecase` + `komrade-usecase-macros` split → Tasks 2, 3.
- `#[command]`/`#[query]` on functions, DI by `Ctx` generics → Tasks 2, 3, 4.
- Commands return events; composition broadcasts success, returns failure → Task 7 (`CoreIssues::add` emits + `add_issue_error`).
- `add_issue` two-domain flow (validate phase / create), default backlog → Task 4.
- Repo `create` assigns `IssueNumber` → Task 1.
- Route `POST /api/issues` on existing `IssuesOps` → Tasks 5, 6.
- `Event::IssueAdded` over SSE → Tasks 5, 7.
- Retire console `next_number()` stopgap → Task 9.
- `#[query]` defined but unused → Tasks 2, 3 (trait + macro); no query usecase wired (intentional).

**Placeholder scan:** No TBD/TODO; every code step shows complete code.

**Type consistency:** `NewIssue`, `IssueRepository::create`, `Ctx`, `add_issue`, `IssueAdded`, `AddIssueFailed`, `AddIssueRequest`, `Event::IssueAdded`, `IssuesOps::add`, `IssuesApi::add`, `convert::issue_added`, `add_issue_error`, `IssueCtx` are referenced with identical signatures across tasks. The macro-derived marker type for `add_issue` is `AddIssue` (PascalCase of the fn name), re-exported in Task 4.

## Execution Handoff

*(Filled in after the plan is saved — see below.)*
