# komrade-api-server & composition roots

Extract the HTTP/API server out of the `komrade` crate into a new `komrade-api-server` crate, leaving `komrade` as composition roots only.
The server is a thin HTTP adapter over a `ServerOps` port trait it owns; it knows nothing about `komrade-core`.
The `komrade` crate binds core to that port via a `CoreServer` adapter (for `boris`) and ships a `DevServer` stub (for `dimitri`).

## Motivation

The `komrade` crate currently mixes two concerns: the HTTP server (router, handlers, `serve`) in `lib.rs`, and the composition roots (`boris`/`dimitri` binaries) in `src/bin/`.
We want `komrade` to be composition roots only, and the web server to be a separate, modular crate.

This is **step 1** of a larger arc: the `komrade` server is a daemon, and a later project restructures `komrade-cli` to talk to it over HTTP (via `komrade-api-client`) instead of calling `komrade-core` in-process.
That restructure is out of scope here; this step only makes it possible.

## Key insight: core already is the application layer

`komrade-core`'s `Client<C: Context>` already exposes the use cases (`start_session`, `list_sessions`, `open_session`, `prune_sessions`, `remove_session`).
The api-server is a thin HTTP adapter over those use cases — exactly as the CLI is today a thin in-process adapter over them.
There is no new application layer to build.

## Crate boundaries

```
komrade-api-spec      shared request/response types
komrade-api-client    typed consumer (WASM)
komrade-api-server    typed producer: HTTP + the ServerOps port  ← new
komrade               composition roots only (boris, dimitri) + the ServerOps adapters
```

Dependency direction:

- `komrade-api-server` → `komrade-api-spec` **only**. It never depends on `komrade-core`.
- `komrade` → `komrade-api-server` + `komrade-core`. It owns the adapters that bind core to the port. (It gains a direct `komrade-api-spec` dependency only once an adapter method returns spec types.)

The server defines the port (`ServerOps`); the composition crate fills it. Core never appears in the server crate, and core's `#[cfg(test)]` mocks never leak into any public surface.

## komrade-api-server

A library crate holding all HTTP concerns, generic over a `ServerOps` port trait it defines.

### Layout

```
komrade-api-server/
  Cargo.toml
  src/lib.rs            // pub fn router<S: ServerOps>(ops) -> Router; pub async fn serve<S: ServerOps>(addr, ops)
  src/ops.rs            // pub trait ServerOps
  src/routes/
    mod.rs              // mounts index + health
    index.rs            // index handler
    health.rs           // health handler
```

### The ServerOps port

`ServerOps` is a **narrow** trait — only the operations the API surface exposes, not core's wide `Context` (which carries Git/Sessions/Windows/Pty).
It starts empty because `index` and `health` need no operations; it grows one method per endpoint as the API surface lands.

Generic, static dispatch — the same shape as `Client<C: Context>`, so no trait objects and no `async_trait`:

```rust
pub trait ServerOps: Send + Sync + 'static {
    // grows with the API surface, e.g.:
    // async fn list_sessions(&self, opts: ListSessionsOpts) -> Result<Vec<SessionSummary>, ServerError>;
}
```

> **Do not** add a blanket `impl ServerOps for Client<C>` here. Binding core to the port is composition; it lives in the `komrade` crate.

### Router and serve

```rust
pub fn router<S: ServerOps>(ops: Arc<S>) -> Router {
    Router::new()
        .route("/", get(routes::index::index))
        .route("/health", get(routes::health::health))
        .with_state(ops)
}

pub async fn serve<S: ServerOps>(addr: SocketAddr, ops: Arc<S>) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on {addr}");
    axum::serve(listener, router(ops)).await
}
```

The axum `State` is `Arc<S>`.
Handlers that need data extract `State(ops): State<Arc<S>>` and call into `ServerOps` methods — statically dispatched.

### Routes

- `GET /` → `index` returns `"OK"` (plain text, 200).
- `GET /health` → `health` returns `Json(HealthResponse { status: "ok" })`.

Each route is its own file exposing handler fn(s); `routes/mod.rs` mounts them.
When a route grows to several endpoints it exposes its own `pub fn routes<S: ServerOps>() -> Router<Arc<S>>` sub-router that `mod.rs` nests, with no rename — and can later be extracted to its own crate (e.g. `komrade-api-sessions`).

### Tests

Unit tests per route module (`oneshot` against `router(Arc::new(TestOps))`), asserting status and body for `/` and `/health`.
The server defines its own empty `TestOps` (implementing `ServerOps`) under `#[cfg(test)]`.

## komrade (composition roots + adapters)

`komrade` keeps only composition: the two `ServerOps` adapters and the two binaries.
`komrade/src/lib.rs` no longer contains the server.

### Layout

```
komrade/
  Cargo.toml
  src/lib.rs            // pub mod server;
  src/server/
    mod.rs
    core.rs            // CoreServer<C> — binds komrade-core (boris)
    dev.rs             // DevServer — stub + seed data (dimitri)
  src/bin/boris.rs     // build CoreServer -> serve
  src/bin/dimitri.rs   // build DevServer  -> serve
```

### Adapters

`CoreServer<C>` wraps a `komrade-core` `Client<C>` and implements `ServerOps` by delegating to its use cases.
`DevServer` implements `ServerOps` directly with canned/seed data — no core involved, so none of core's test mocks are needed.

Both start trivial because `ServerOps` is empty for this step:

```rust
// core.rs
pub struct CoreServer<C: Context> { client: Client<C> }
impl<C: Context + Send + Sync + 'static> komrade_api_server::ServerOps for CoreServer<C> {}

// dev.rs
pub struct DevServer; // will carry seed data
impl komrade_api_server::ServerOps for DevServer {}
```

### Binaries

`boris` and `dimitri` keep their existing clap arg parsing and tracing setup.
They differ only in which `ServerOps` they build:

```rust
// boris.rs:   serve(addr, Arc::new(CoreServer::new(Client::from_config(config)?))).await
// dimitri.rs: serve(addr, Arc::new(DevServer::seeded())).await
```

Ports stay as today: `boris` 8080, `dimitri` 3000, both `--port` / `KOMRADE_PORT` overridable.

## Workspace integration

- Add `komrade-api-server` to workspace `members` and `[workspace.dependencies]`.
- `komrade` gains dependencies on `komrade-api-server` and `komrade-core`.
- `tower` (dev-dependency, for `oneshot` in tests) lives where the route tests live (`komrade-api-server`).

## Cleanup

The orphaned `komrade/src/routes.rs` (started mid-discussion, not wired in) is removed; its handlers and tests move into `komrade-api-server/src/routes/`.

## Out of scope

- Any real `ServerOps` method (e.g. `list_sessions`) and any endpoint beyond `/` and `/health`.
- Seed data for `DevServer` (the struct exists; it carries nothing yet).
- The `komrade-cli` → daemon restructure (its own future spec).
- Splitting routes into per-domain crates (the layout supports it; we don't do it yet).
- Auth, persistence, embedding console assets.
