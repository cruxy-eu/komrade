# komrade-api-server & composition roots

Extract the HTTP/API server out of the `komrade` crate into a new `komrade-api-server` crate, leaving `komrade` as composition roots only.
The server is generic over a single `Context` trait, mirroring `Client<C: Context>` in `komrade-core`.
A real context (`ProdContext`) and a dev context (`DevContext`) live in `komrade` and back the `boris`/`dimitri` binaries respectively.

## Motivation

The `komrade` crate currently mixes two concerns: the HTTP server implementation (router, handlers, `serve`) in `lib.rs`, and the composition roots (`boris`/`dimitri` binaries) in `src/bin/`.
We want `komrade` to be composition roots only, and the web server to be a separate, modular crate that can later be split into smaller route crates.

## Crate boundaries

```
komrade-api-spec      shared request/response types
komrade-api-client    typed consumer (WASM)
komrade-api-server    typed producer  ← new
komrade               composition roots only (boris, dimitri)
```

Dependency direction:

- `komrade-api-server` → `komrade-api-spec` only. It never depends on `komrade-core`.
- `komrade` → `komrade-api-server` + `komrade-core` + `komrade-api-spec`. It does the wiring.

The server declares the hole (the `Context` trait); the composition crate fills it.

## komrade-api-server

A library crate holding all HTTP concerns, generic over a `Context` trait.

### Layout

```
komrade-api-server/
  Cargo.toml
  src/lib.rs            // pub fn router<C: Context>(ctx) -> Router; pub async fn serve<C: Context>(addr, ctx)
  src/context.rs        // pub trait Context
  src/routes/
    mod.rs              // mounts index + health
    index.rs            // index handler
    health.rs           // health handler
```

### The Context trait

Mirrors the DI seam in `komrade-core`.
It starts empty because `index` and `health` need no dependencies; it grows one associated type per domain as endpoints land.

```rust
pub trait Context: Clone + Send + Sync + 'static {
    // type Sessions: SessionStore;
    // fn sessions(&self) -> &Self::Sessions;
}
```

### Router and serve

```rust
pub fn router<C: Context>(ctx: C) -> Router {
    Router::new()
        .route("/", get(routes::index::index))
        .route("/health", get(routes::health::health))
        .with_state(ctx)
}

pub async fn serve<C: Context>(addr: SocketAddr, ctx: C) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on {addr}");
    axum::serve(listener, router(ctx)).await
}
```

The axum `State` is the `Context`.
Handlers that need data extract `State(ctx): State<C>` and call into associated-type services — statically dispatched, no trait objects.

### Routes

- `GET /` → `index` returns `"OK"` (plain text, 200).
- `GET /health` → `health` returns `Json(HealthResponse { status: "ok" })`.

Each route is its own file exposing handler fn(s); `routes/mod.rs` mounts them.
When a route grows to several endpoints it exposes its own `pub fn routes() -> Router<C>` sub-router that `mod.rs` nests, with no rename — and can later be extracted to its own crate (e.g. `komrade-api-sessions`).

### Tests

Unit tests per route module (`oneshot` against `router(TestContext)`), asserting status and body for `/` and `/health`.
The server defines its own empty `TestContext` in `#[cfg(test)]` — it cannot use `DevContext`, which lives in the downstream `komrade` crate.

## komrade (composition roots)

`komrade` keeps only composition: the two concrete contexts and the two binaries.
`komrade/src/lib.rs` no longer contains the server; it exposes the contexts.

### Layout

```
komrade/
  Cargo.toml
  src/lib.rs            // pub mod context;
  src/context/
    mod.rs
    prod.rs            // ProdContext (boris)
    dev.rs             // DevContext (dimitri)
  src/bin/boris.rs     // build ProdContext -> serve
  src/bin/dimitri.rs   // build DevContext -> serve
```

### Contexts

Both start as empty structs implementing the empty `Context` trait.
Real wiring (over `komrade-core`) and seed data arrive with the first endpoint that needs them.

```rust
#[derive(Clone)]
pub struct ProdContext;          // boris; will hold Arc<Client<…>>
impl komrade_api_server::Context for ProdContext {}

#[derive(Clone)]
pub struct DevContext;           // dimitri; will hold seed data
impl komrade_api_server::Context for DevContext {}
```

### Binaries

`boris` and `dimitri` keep their existing clap arg parsing and tracing setup.
They differ only in which context they build:

```rust
// boris.rs:   komrade_api_server::serve(addr, ProdContext).await
// dimitri.rs: komrade_api_server::serve(addr, DevContext).await
```

Ports stay as today: `boris` 8080, `dimitri` 3000, both `--port` / `KOMRADE_PORT` overridable.

## Workspace integration

- Add `komrade-api-server` to workspace `members` and `[workspace.dependencies]`.
- `komrade` gains a dependency on `komrade-api-server`.
- `tower` (dev-dependency, for `oneshot` in tests) moves to wherever the route tests live (`komrade-api-server`).

## Cleanup

The orphaned `komrade/src/routes.rs` (started mid-discussion, not wired in) is removed; its handlers and tests move into `komrade-api-server/src/routes/`.

## Out of scope

- Any real associated type on `Context` (e.g. `Sessions`) and any endpoint beyond `/` and `/health`.
- Integration with `komrade-core` (the contexts are empty structs for now).
- Splitting routes into per-domain crates (the layout supports it, but we don't do it yet).
- Auth, persistence, embedding console assets.
