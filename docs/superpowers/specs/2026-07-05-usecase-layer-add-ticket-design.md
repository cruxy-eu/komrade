# Usecase / Application Layer + `AddIssue`

## Summary

Introduce a usecase (application) layer behind the api-server, driven by a
compile-time-enforced Command → Event structure.
The first usecase is `AddIssue`: create an issue in a workflow phase (defaulting
to `backlog`).

The layer's defining property is a **compile-time guarantee**: anything marked
`#[command]` is forced by the type system to return `Result<Ok, Err>` where
`Ok` is an event and `Err` is a failure event.
There is no runtime CQRS framework — the enforcement is trait bounds the
compiler checks.

## Goals

- A `komrade-usecase` layer that sits behind `komrade-api-server` and holds the
  business logic for mutating operations, expressed as annotated functions.
- `#[command]` / `#[query]` attribute macros that force every usecase to adhere
  to the Command → Event structure at compile time.
- Implement `AddIssue` end to end: `POST /api/issues` → usecase → issue created
  in a phase → `IssueAdded` event broadcast over SSE → console updates live.
- Retire the console-side `next_number()` stopgap by assigning `IssueNumber`
  server-side.

## Non-goals (recorded for later)

- **Phaseless issue creation.**
  Today `AddIssue` does two things at once — mint the issue *and* place it in a
  phase — because `Issue.phase` is still mandatory.
  The intended evolution is to split these: create a phaseless issue, then a
  separate operation places it into a phase.
  We are not building that split now.
- **Phase-action triggers.**
  Landing an issue in an `auto_play` phase (e.g. `coding` → `StartAgent`) is a
  downstream reactor that observes `IssueAdded`, not part of `AddIssue`.
  For `backlog` (`PhaseAction::None`) nothing fires, so this usecase stays clean.
- **A query usecase.**
  `#[query]` is defined for symmetry, but no query is wired now — the existing
  `GET /api/issues` `list` path is untouched.

## Context: what exists today

- Domain crates `komrade-issue`, `komrade-workflow`, `komrade-store-sqlite` are
  wired into the daemon, but only the **read** side.
  There is no server-side create path; the console mints issue numbers locally
  as an admitted stopgap (`next_number()`, an `AtomicU64` from 1000).
- `Issue { number: IssueNumber, phase: PhaseId, title, description }` — identity
  is the number; the phase is mandatory.
- `Workflow { phases: Vec<Phase> }`, hardcoded `default_workflow()`:
  `backlog → ready → coding → testing → done`.
  `Phase { id, name, action: PhaseAction, auto_play }`, with
  `Workflow::phase(&PhaseId) -> Option<&Phase>` for lookup.
- `IssueRepository`: `list / get / save (upsert) / remove`.
  No `create`, no next-number allocation.
- Wire `Event` (in `komrade-api-spec`) has one variant, `SessionRemoved`,
  broadcast via a `tokio::broadcast` `EventBus` living in the `komrade`
  composition crate; the console consumes `/api/events` via `EventSource`.
- Layering: `route handler → ServerOps port (api-server) → composition adapter
  (komrade crate) → SQLite repo`, with `EventBus.emit` on mutations.
  There is no Command/Query/CQRS abstraction anywhere yet.
  Core's own convention is "use cases as plain functions".

## Architecture

### New crates

- **`komrade-usecase-macros`** (`proc-macro = true`) — the `#[command]` and
  `#[query]` attribute macros.
  Standard Rust split, like `serde` / `serde_derive`.
- **`komrade-usecase`** — the layer.
  Defines the `Event` / `FailureEvent` / `Command` / `Query` marker traits, a
  `Ctx` trait exposing the ports each usecase needs (`issues()`, `workflow()`),
  the usecase functions (`add_issue`), and the usecase event types
  (`IssueAdded`, `AddIssueFailed`).
  Depends on `komrade-issue`, `komrade-workflow`, `komrade-kernel`, and
  `komrade-usecase-macros`.
  Has **no** dependency on SSE/broadcast machinery or on `komrade-store-sqlite`
  — commands return events; broadcasting and storage live outside.

### The enforcement contract

Marker traits in `komrade-usecase`:

```rust
pub trait Event: Serialize + Send + Sync + 'static {
    /// Stable event name for the wire / dispatch.
    const KIND: &'static str;
}

/// A failure that is both an error and an event ("Error + Event").
pub trait FailureEvent: Event + std::error::Error {}

pub trait Command {
    type Ok: Event;          // bound enforces success is an event
    type Err: FailureEvent;  // bound enforces failure is an error + event
    const NAME: &'static str;
}
```

`#[command]` on a function reads its return type `Result<Ok, Err>`, derives a
PascalCase marker type from the function name, and generates a `Command` impl:

```rust
#[command]
async fn add_issue<C: Ctx>(
    cx: &C,
    title: String,
    description: String,
    phase: Option<PhaseId>,       // defaults to backlog
) -> Result<IssueAdded, AddIssueFailed> { ... }

// macro emits (roughly):
pub struct AddIssue;
impl Command for AddIssue {
    type Ok = IssueAdded;         // compiler checks: IssueAdded: Event
    type Err = AddIssueFailed;    // compiler checks: AddIssueFailed: FailureEvent
    const NAME: &'static str = "add_issue";
}
```

If a `#[command]` function returns anything that is not
`Result<impl Event, impl FailureEvent>`, **it does not compile** — the
associated-type bounds on `Command` fail.
That is the force-adherence property: no runtime framework, just bounds the
compiler checks.
`#[query]` is the sibling attribute; its `Query` trait leaves the `Ok` side
unconstrained (queries return data, not events).

### Dependency injection

`IssueRepository` uses return-position `impl Future` (RPITIT), so it is **not**
object-safe — DI must be by generics, matching core's `Client<C: Context>` style.
The usecase is generic over a `Ctx` trait:

```rust
pub trait Ctx: Send + Sync {
    type Issues: IssueRepository;
    fn issues(&self) -> &Self::Issues;
    fn workflow(&self) -> &Workflow;
}
```

First parameter is `cx: &C`; the remaining parameters are the inputs.

### Events return, they do not inject

A command **returns** its event; it is never handed an event bus.
`Ok(IssueAdded)` flows back to the api layer, and the composition crate
publishes it onto the existing `EventBus` → SSE.
This keeps `komrade-usecase` free of any SSE/broadcast dependency.

- **Success** → broadcast to all SSE subscribers (state changed, every console
  updates).
- **Failure** → returned to the calling request only, as the HTTP error body.

## `AddIssue` — the two-domain flow

`AddIssue` spans two domains: it reads **Workflow** (validate the phase) and
writes **Issue** (create the record).

1. Resolve the phase: `phase.unwrap_or_else(|| PhaseId::from("backlog"))`.
2. **Workflow (read):** `cx.workflow().phase(&phase)` — if the phase does not
   exist, return `Err(AddIssueFailed::UnknownPhase(phase))`.
3. **Issue (write):** build a `NewIssue`, call `cx.issues().create(...)`, which
   assigns the number.
4. Return `Ok(IssueAdded { number, phase, title, description })`.

### Number assignment

The repo gains a `create` method distinct from `save`:

```rust
fn create(&self, new: NewIssue)
    -> impl Future<Output = Result<Issue, IssueRepositoryError>> + Send;
```

`NewIssue { phase, title, description }` carries everything but the number.
`create` allocates the next `IssueNumber` (`SELECT COALESCE(MAX(number), 0) + 1
FROM issues`, then `INSERT`) and returns the persisted `Issue`.
`save` remains the upsert used for updates/moves.
This retires the console's local `next_number()` stopgap.

### Event types

```rust
#[derive(Debug, Clone, Serialize)]
pub struct IssueAdded {
    pub number: IssueNumber,
    pub phase: PhaseId,
    pub title: String,
    pub description: String,
}
// impl Event for IssueAdded { const KIND: &str = "issue_added"; }

#[derive(Debug, Serialize, thiserror::Error)]
pub enum AddIssueFailed {
    #[error("unknown phase: {0}")]
    UnknownPhase(PhaseId),
    #[error("issue store error: {0}")]
    Store(String),
}
// impl Event for AddIssueFailed { const KIND: &str = "add_issue_failed"; }
// impl FailureEvent for AddIssueFailed {}
```

`IssueAdded` carries the full issue (including `description`) so the console can
render the card straight from the SSE event.

## Wiring to SSE

- **Route:** `POST /api/issues`, body `AddIssueRequest { title, description,
  phase: Option<PhaseId> }` (a new wire type in `komrade-api-spec`).
  Returns `201 Created` with the created `IssueSummary`.
- **Port:** the existing `IssuesOps` trait gains
  `add(&self, request: AddIssueRequest) -> Result<IssueSummary, ServerError>`.
  No new port. api-server stays domain-agnostic (speaks wire types only).
- **Wire event:** a new variant in `komrade-api-spec`:

  ```rust
  Event::IssueAdded { number: IssueNumber, phase: PhaseId, title: String, description: String }
  ```

- **Adapter (composition crate):** `CoreIssues` gains the `add` impl — builds a
  `Ctx` (wiring `SqliteIssueRepository` + `Workflow::default_workflow()`), calls
  `add_issue`, then:
  - on `Ok(IssueAdded)`: convert to `Event::IssueAdded` (via the existing
    `convert.rs` domain→wire pattern), emit on `EventBus`, return `201` with the
    created `IssueSummary`;
  - on `Err(AddIssueFailed)`: map to an HTTP status (`UnknownPhase` → 422,
    `Store` → 500).
  `DevIssues` (dimitri) gets a simple parallel `add` that mints a number, stores
  in its in-memory list, and emits `Event::IssueAdded`, so the SSE path is
  exercisable without core.
- **Console:** the `EventSource` handler decodes `Event::IssueAdded` and inserts
  the card; the create button POSTs via the api-client instead of minting
  locally.

## Testing

- **Usecase tests** in `komrade-usecase` with an in-memory mock `IssueRepository`
  and the default workflow:
  - phase defaults to `backlog` when omitted;
  - unknown phase → `AddIssueFailed::UnknownPhase`;
  - number is assigned by `create`;
  - returned `IssueAdded` carries the expected number / phase / title /
    description.
- **Macro test** via `trybuild`: a `#[command]` returning a non-event
  (`Result<String, ()>`) **fails to compile**, proving the enforcement.
- **Repository tests** in `komrade-store-sqlite`: `create` assigns increasing
  numbers and persists the row.
- **Wire round-trip** in `komrade-api-spec`: `Event::IssueAdded` and
  `AddIssueRequest` serialize to the expected JSON.
- **Route test** in `komrade-api-server`: `POST /api/issues` returns 201 with the
  created issue (using the in-test `TestOps`).

## Decisions locked

- `komrade-usecase` + `komrade-usecase-macros`; `#[command]` / `#[query]` on
  **functions**.
- `#[command]` enforces `Result<Ok: Event, Err: FailureEvent>` at **compile
  time**.
- Commands **return** events; the composition crate broadcasts success to SSE
  and returns failure to the caller.
- `add_issue` spans **Workflow (validate phase)** + **Issue (create)**; route
  `POST /api/issues` on the existing `IssuesOps`; phase defaults to `backlog`.
- Repo gains `create` (server assigns `IssueNumber`), retiring the console
  stopgap.
- Scope now: `#[command]` + `add_issue`.
  `#[query]` shape defined, no query usecase wired.
  Future: phaseless issue creation, phase-action reactors.
