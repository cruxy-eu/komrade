# Console & API Scaffolding

Scaffold four new crates for a web console and API layer: `komrade-api-spec`, `komrade-api-client`, `komrade-console`, and `komrade` (server).

## Crates

### komrade-api-spec

Shared request/response types used by both the server and the client.
Plain serde structs, no codegen.

**Contents for scaffolding:**
- `HealthResponse` struct with a `status: String` field
- Re-export of `serde` derives via a prelude if useful

**Dependencies:** `serde`, `thiserror`

### komrade-api-client

Typed HTTP client for the API.
Used by the console (WASM target).

**Contents for scaffolding:**
- `Client` struct holding a base URL
- `Client::new(base_url)` constructor
- No API methods yet

**Dependencies:** `komrade-api-spec`, `reqwest` (with WASM-compatible features)

### komrade-console

Dioxus WASM frontend.
Kanban board / social feed for dispatching work to agents.

**Contents for scaffolding:**
- Dioxus project initialized with `dx` tooling
- Tailwind CSS 4 configured
- Placeholder home page component
- `Dioxus.toml` configured for WASM target

**Dependencies:** `komrade-api-spec`, `komrade-api-client`, `dioxus`

### komrade (server)

Axum server with composition root pattern via `src/bin/`.

**Binary entry points:**
- `src/bin/boris.rs` — production server
- `src/bin/dimitri.rs` — dev server with stub context and seed data

**Contents for scaffolding:**
- Shared `lib.rs` with router setup and a `/health` endpoint
- Both binaries wire up the router and serve on a configurable port
- `dimitri.rs` defaults to port 3000, `boris.rs` to 8080

**Dependencies:** `komrade-api-spec`, `axum`, `tokio`, `clap`, `tracing`, `tracing-subscriber`

## Dependency graph

```
komrade-console ──> komrade-api-client ──> komrade-api-spec
komrade (server) ──────────────────────> komrade-api-spec
komrade (server) ──> komrade-core (later, not in this scaffolding)
```

## Workspace integration

All four crates added to the workspace `Cargo.toml` members list.
New workspace dependencies: `axum`, `dioxus`.
Existing workspace deps reused where applicable (`serde`, `tokio`, `clap`, `tracing`, `tracing-subscriber`, `thiserror`).

## Out of scope

- Authentication/authorization
- Real API endpoints beyond `/health`
- Integration with `komrade-core`
- Embedding WASM assets in the server (using `dx serve` for now)
- Database or persistence layer
