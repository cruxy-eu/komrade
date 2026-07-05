# Ticket & Workflow Domains — Design

## Summary

Extract the ticket and workflow domains — currently mocked inside the Dioxus console — into standalone, backend-side Rust crates, back tickets with a Turso/libSQL store behind a repository trait, expose both over the daemon, and connect the console's stores to real data.

The console's kanban board component is **not** touched.
It renders whatever its stores hold; only the stores' data source changes.

Core (the session domain) is out of scope.
Tickets and workflows are a separate bounded context that core knows nothing about.

## Scope

In scope:

- `komrade-kernel`: add `PhaseId`.
- `komrade-ticket`: new domain crate (`Ticket`, `TicketState`, `TicketRepository` port).
- `komrade-workflow`: new domain crate (`Workflow`, `Phase`, `PhaseAction`).
- `komrade-store-sqlite`: new crate implementing `TicketRepository` over Turso/libSQL.
- `komrade-api-spec`: ticket and workflow wire types.
- `komrade-api-server`: `ServerOps` methods and routes.
- `komrade` composition root: wire the repository and hardcoded workflow into `ServerOps`.
- `komrade-api-client`: typed client methods.
- console `TicketsStore` / `WorkflowStore`: load from the client instead of hardcoded seeds.

Out of scope:

- The console kanban board component and its lane/card rendering.
- `komrade-core` (the session domain).
- Workflow persistence (the workflow is hardcoded for now).
- A dedicated `komrade-kanban` crate (dropped; the board is assembled in the console).

## Crate graph

```
komrade-kernel        + PhaseId  (next to SessionId / TicketId)
  ^
komrade-ticket        Ticket, TicketState, TicketRepository (trait/port)
komrade-workflow      Workflow, Phase, PhaseAction — hardcoded default_workflow()
  ^
komrade-store-sqlite  SqliteTicketRepository: impl TicketRepository
  ^
komrade (boris/dimitri) — wires repo + workflow into ServerOps
  ^  (serves via)
komrade-api-server -> komrade-api-spec -> komrade-api-client -> console stores
```

The domain and store crates are linked **only** in the `komrade` composition root.
`komrade-api-server` stays api-spec-only; `komrade-api-spec` depends only on serde and kernel.

## Components

### 1. `komrade-kernel` — add `PhaseId`

Add `PhaseId` alongside `SessionId` and `TicketId`.
Same shape: a transparent-string serde newtype with `as_str`, `Display`, `From<String>`, `From<&str>`, `AsRef<str>`, and a `serializes_as_a_bare_string` test.

The console mock's `PhaseId` (in `komrade-console/src/app/features/workflow/mod.rs`) is removed in favour of the kernel type once the console imports it.

### 2. `komrade-ticket` (new)

Dependencies: `komrade-kernel`, `serde`, `thiserror`, `exn`.

Types:

- `Ticket { id: TicketId, phase: PhaseId, title: String, description: String, state: TicketState }`
- `TicketState { Idle, Running, Paused }` with `is_running()`.

Both derive `Serialize`/`Deserialize` to match kernel and to ease conversion, though the wire types remain separate (see api-spec).

`TicketRepository` — the persistence port, owned by the domain crate (the same way `komrade-git` owns `GitBackend`).
Async via native `async fn` in traits (2024 edition, Rust 1.96):

- `list(&self) -> Result<Vec<Ticket>, TicketRepositoryError>`
- `get(&self, id: &TicketId) -> Result<Option<Ticket>, TicketRepositoryError>`
- `create(&self, ticket: Ticket) -> Result<(), TicketRepositoryError>`
- `move_to(&self, id: &TicketId, phase: PhaseId) -> Result<(), TicketRepositoryError>`
- `set_state(&self, id: &TicketId, state: TicketState) -> Result<(), TicketRepositoryError>`
- `remove(&self, id: &TicketId) -> Result<(), TicketRepositoryError>`

These mirror the mock `TicketsStore`'s operations (`in_phase` is a caller-side filter over `list`, not a repository method — grouping is a view concern).

Error: `TicketRepositoryError` (a `thiserror` enum), raised across module boundaries with `or_raise()`.

### 3. `komrade-workflow` (new)

Dependencies: `komrade-kernel`, `serde`.

Types, ported verbatim from the console mock:

- `Workflow { phases: Vec<Phase> }` with `default_workflow()` and `phase(&PhaseId) -> Option<&Phase>`.
- `Phase { id: PhaseId, name: String, action: PhaseAction, auto_play: bool }`.
- `PhaseAction { None, StartAgent { agent_ids: Vec<String> }, RunCmd { command: String } }`.

The mock's existing tests move here unchanged (`default_workflow_has_phases_and_lookup_works`, `coding_phase_starts_an_agent`).

No repository — the workflow is hardcoded for now.

### 4. `komrade-store-sqlite` (new)

Dependencies: `komrade-ticket`, `komrade-kernel`, Turso/libSQL client, `tokio`, `thiserror`, `exn`.

`SqliteTicketRepository` implements `TicketRepository` over a single table:

```sql
CREATE TABLE IF NOT EXISTS tickets (
    id          TEXT PRIMARY KEY,
    phase       TEXT NOT NULL,
    title       TEXT NOT NULL,
    description TEXT NOT NULL,
    state       TEXT NOT NULL
);
```

`state` is stored as a lowercase string (`idle` / `running` / `paused`).
The table is created on construction (`open`/`connect`), so there is no separate migration step yet.
Store errors map into `TicketRepositoryError` via `or_raise()`.

### 5. `komrade-api-spec` — wire types

Own serde wire types (depending only on serde and kernel, **not** on the domain crates):

- `TicketSummary { id: TicketId, phase: PhaseId, title, description, state: TicketStateDto }`
- `TicketStateDto { Idle, Running, Paused }`
- `WorkflowView { phases: Vec<PhaseView> }`
- `PhaseView { id: PhaseId, name, action: PhaseActionDto, auto_play }`
- `PhaseActionDto { None, StartAgent { agent_ids }, RunCmd { command } }`

Domain-to-wire conversion lives on the server side (composition root), never in spec.

### 6. `komrade-api-server` — ServerOps + routes

Extend the `ServerOps` port trait (owned by api-server) with:

- list tickets -> `Vec<TicketSummary>`
- get workflow -> `WorkflowView`

Add the corresponding `/api` routes.
Follows the existing nested-namespace `ServerOps` and `RequestError<E>` conventions.

### 7. `komrade` composition root

Implement the new `ServerOps` methods against the domain:

- tickets: delegate to `SqliteTicketRepository`, converting `Ticket` -> `TicketSummary`.
- workflow: `Workflow::default_workflow()` converted to `WorkflowView`.

This is the only crate that links `komrade-ticket`, `komrade-workflow`, and `komrade-store-sqlite`.
`boris` (prod) opens a real Turso database; `dimitri` (dev) may seed a few tickets to match today's mock board on first load.

### 8. `komrade-api-client` + console stores

Add typed client methods mirroring the server (list tickets, get workflow), re-exporting the spec types.

Rewire the console:

- `WorkflowStore` is seeded from a fetched `WorkflowView` instead of `Workflow::default_workflow()`.
- `TicketsStore` loads tickets from the client instead of `seed_tickets()`.
- The console's inline `Ticket` / `TicketState` / `Workflow` / `Phase` / `PhaseAction` / `PhaseId` mock types are replaced by the api-client wire types.
- The kanban board, lane, and card components are unchanged.

## Data flow

```
console store  --GET-->  api-client  --HTTP-->  api-server (ServerOps)
                                                     |
                                         komrade composition root
                                            /                  \
                              SqliteTicketRepository       Workflow::default_workflow()
                                     |
                                 Turso / libSQL
```

Reads only, for this slice: the console lists tickets and gets the workflow.
Mutations (create / move / play) stay mocked in the console as they are today; wiring them through `ServerOps` is a follow-up.

## Error handling

`thiserror` enums plus `exn` chaining, always via `or_raise()` (never `#[from]` across modules), per the workspace style guide:

- `TicketRepositoryError` in `komrade-ticket`.
- Store-specific errors in `komrade-store-sqlite`, mapped into `TicketRepositoryError`.
- Server errors surface as `RequestError<E>` following the existing api layering.

## Testing

- `komrade-ticket`: unit tests for `TicketState::is_running` and any conversions; the repository trait is exercised through the store crate.
- `komrade-workflow`: the ported mock tests.
- `komrade-store-sqlite`: integration tests against an in-memory / temp-file Turso database covering the full `TicketRepository` surface (create, list, get, move_to, set_state, remove).
- `komrade-api-spec`: serde round-trip tests for the new wire types.
- Console: compiles and renders against the client types (no new UI tests for the untouched board).

## Conventions

- `thiserror` + `exn`, `or_raise()` everywhere.
- Unit tests in `#[cfg(test)] mod tests` at the bottom of source files.
- One sentence per line in docs and markdown.
- Naming: `<Domain>Error`, trait names as capability nouns (`TicketRepository`).

## Open follow-ups (not this spec)

- Wiring ticket mutations (create / move / play) through `ServerOps`.
- Workflow persistence and editing.
- Live updates over the SSE event stream.
</content>
</invoke>
