# komrade-api-server & Composition Roots Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Extract the HTTP server out of the `komrade` crate into a new `komrade-api-server` crate (generic over a `ServerOps` port), and reduce `komrade` to composition roots whose `boris`/`dimitri` binaries hold a live, thread-safe `Client<DefaultContext>`.

**Architecture:** `komrade-api-server` owns the `ServerOps` port and all HTTP wiring, depending only on `komrade-api-spec`. The `komrade` crate binds `komrade-core` to that port via a `CoreServer` adapter (prod, `boris`) and a `DevServer` stub (dev, `dimitri`). Because the adapter holds a live `Client<DefaultContext>` in axum shared state, `komrade-git` is first made thread-safe so the client is `Send + Sync`.

**Tech Stack:** Rust 2024 edition, Axum 0.8, Tokio, gix 0.77, serde, clap, tower (test-only).

## Global Constraints

- Rust 2024 edition; workspace `rust-version = "1.92"`. All new crates use `version.workspace`, `edition.workspace`, `authors.workspace`, `license.workspace`, `rust-version.workspace`.
- Error handling: this code lives at the composition boundary; binaries return `Result<(), Box<dyn std::error::Error>>`. Do **not** introduce `#[from]` across module boundaries (project rule).
- `komrade-api-server` depends on `komrade-api-spec` **only** — never on `komrade-core`. Do not add a blanket `impl ServerOps for Client<C>`.
- One sentence per line in markdown/docs.
- Server bind ports unchanged: `boris` 8080, `dimitri` 3000, both overridable via `--port` / `KOMRADE_PORT`.
- The four leaf `Send`/`Sync` guards already committed (`Registry`, `DtachBackend`, `TmuxWindows<TmuxContext>`, `TmuxPtyBackend<TmuxContext>`) stay; this plan adds the remaining guards.

---

### Task 1: Make `komrade-git` thread-safe and guard the composite

**Files:**
- Modify: `komrade-git/src/gitoxide.rs` (struct field + `open` + 6 methods)
- Test: `komrade-git/src/gitoxide.rs` (`#[cfg(test)]` leaf guard)
- Test: `komrade-core/src/client/mod.rs` (`#[cfg(test)]` composite guards)

**Interfaces:**
- Consumes: nothing new.
- Produces: `GitoxideBackend`, `DefaultContext`, `Client<DefaultContext>`, `FullTmuxContext`, `Client<FullTmuxContext>` are all `Send + Sync`. The `GitBackend` trait signature is unchanged.

- [ ] **Step 1: Write the failing composite guard in `komrade-core`**

Append to the end of `komrade-core/src/client/mod.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn default_context_client_is_send_and_sync() {
        assert_send::<DefaultContext>();
        assert_sync::<DefaultContext>();
        assert_send::<Client<DefaultContext>>();
        assert_sync::<Client<DefaultContext>>();
    }

    #[test]
    fn full_tmux_context_client_is_send_and_sync() {
        assert_send::<FullTmuxContext>();
        assert_sync::<FullTmuxContext>();
        assert_send::<Client<FullTmuxContext>>();
        assert_sync::<Client<FullTmuxContext>>();
    }
}
```

- [ ] **Step 2: Run the test to verify it fails to compile**

Run: `cargo test -p komrade-core --lib client::tests`
Expected: compile error — `Rc<gix_fs::snapshot::SharedFileSnapshotMut<…>> cannot be sent between threads safely`, originating in `GitoxideBackend` within `DefaultContext`.

- [ ] **Step 3: Store a `ThreadSafeRepository` in `GitoxideBackend`**

In `komrade-git/src/gitoxide.rs`, change the struct field type:

```rust
#[derive(Debug)]
pub struct GitoxideBackend {
    repo: gix::ThreadSafeRepository,
    git_options: HashMap<String, String>,
}
```

And in `open`, remove the trailing `.to_thread_local()` so the `ThreadSafeRepository` is stored directly:

```rust
        let repo = match path {
            Some(p) => gix::ThreadSafeRepository::open_opts(p, options)
                .map_err(|e| GitError::OpenError(e.to_string()))?,
            None => {
                let trust_map = Mapping {
                    full: options.clone(),
                    reduced: options,
                };
                gix::ThreadSafeRepository::discover_opts(".", Default::default(), trust_map)
                    .map_err(|e| GitError::OpenError(e.to_string()))?
            }
        };

        Ok(Self { repo, git_options })
```

- [ ] **Step 4: Derive a thread-local handle in each method that touches `self.repo`**

Prepend `let repo = self.repo.to_thread_local();` and use the local `repo` in each of these six methods. Full bodies:

```rust
    fn repo_path(&self) -> Result<PathBuf, GitError> {
        let repo = self.repo.to_thread_local();
        repo.workdir()
            .ok_or(GitError::NotARepository)?
            .canonicalize()
            .map_err(|e| GitError::OpenError(e.to_string()))
    }
```

```rust
    fn create_branch(&self, name: &str, start_point: Option<&str>) -> Result<(), GitError> {
        let repo = self.repo.to_thread_local();
        let start = match start_point {
            Some(ref_name) => {
                let mut reference = repo
                    .find_reference(ref_name)
                    .map_err(|e| GitError::BranchError(e.to_string()))?;
                reference
                    .peel_to_commit()
                    .map_err(|e| GitError::BranchError(e.to_string()))?
                    .id
            }
            None => {
                repo.head_commit()
                    .map_err(|e| GitError::BranchError(e.to_string()))?
                    .id
            }
        };

        let ref_name = format!("refs/heads/{}", name);
        repo.reference(
            ref_name,
            start,
            gix::refs::transaction::PreviousValue::MustNotExist,
            "branch: Created from komrade".to_string(),
        )
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("reflog could not be created")
                || msg.contains("An IO error occurred while applying an edit")
            {
                GitError::BranchExists(name.to_string())
            } else {
                GitError::BranchError(msg)
            }
        })?;

        Ok(())
    }
```

```rust
    fn branch_exists(&self, name: &str) -> Result<bool, GitError> {
        let repo = self.repo.to_thread_local();
        let ref_name = format!("refs/heads/{}", name);
        match repo.find_reference(&ref_name) {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }
```

```rust
    fn current_branch(&self) -> Result<String, GitError> {
        let repo = self.repo.to_thread_local();
        let head = repo.head().map_err(|e| GitError::OpenError(e.to_string()))?;

        match &head.kind {
            gix::head::Kind::Symbolic(reference) => {
                let name = reference.name.shorten().to_string();
                Ok(name)
            }
            gix::head::Kind::Detached { .. } | gix::head::Kind::Unborn(_) => Err(
                GitError::BranchError("HEAD is detached or unborn".to_string()),
            ),
        }
    }
```

```rust
    fn default_branch(&self) -> Result<String, GitError> {
        let repo = self.repo.to_thread_local();
        if let Some(Ok(remote)) = repo.find_default_remote(gix::remote::Direction::Fetch) {
            if let Some(name) = remote.name() {
                let name_str = name.as_bstr().to_string();
                let ref_name = format!("refs/remotes/{}/HEAD", name_str);
                if let Ok(reference) = repo.find_reference(&ref_name) {
                    if let Some(target) = reference.target().try_name() {
                        let full = target.as_bstr().to_string();
                        if let Some(branch) =
                            full.strip_prefix(&format!("refs/remotes/{}/", name_str))
                        {
                            return Ok(branch.to_string());
                        }
                    }
                }
            }
        }

        for name in ["main", "master"] {
            let ref_name = format!("refs/heads/{}", name);
            if repo.find_reference(&ref_name).is_ok() {
                return Ok(name.to_string());
            }
        }

        Err(GitError::BranchError(
            "Could not determine default branch".to_string(),
        ))
    }
```

```rust
    fn prune_worktrees(&self) -> Result<(), GitError> {
        let repo = self.repo.to_thread_local();
        let worktrees = repo
            .worktrees()
            .map_err(|e| GitError::WorktreeError(e.to_string()))?;

        for proxy in worktrees {
            let base_exists = proxy.base().is_ok_and(|base| base.exists());
            if !base_exists && !proxy.is_locked() {
                std::fs::remove_dir_all(proxy.git_dir())
                    .map_err(|e| GitError::WorktreeError(e.to_string()))?;
            }
        }

        Ok(())
    }
```

- [ ] **Step 5: Add the `GitoxideBackend` leaf guard**

`komrade-git/src/gitoxide.rs` has no `#[cfg(test)]` module yet. Append one at the end of the file:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn gitoxide_backend_is_send_and_sync() {
        assert_send::<GitoxideBackend>();
        assert_sync::<GitoxideBackend>();
    }
}
```

- [ ] **Step 6: Run the tests to verify they pass**

Run: `cargo test -p komrade-git -p komrade-core`
Expected: PASS, including `gitoxide_backend_is_send_and_sync`, `default_context_client_is_send_and_sync`, and `full_tmux_context_client_is_send_and_sync`. No other test regresses.

- [ ] **Step 7: Commit**

```bash
git add komrade-git/src/gitoxide.rs komrade-core/src/client/mod.rs
git commit -m "feat(git): store ThreadSafeRepository so Client is Send + Sync"
```

---

### Task 2: Scaffold the `komrade-api-server` crate

**Files:**
- Create: `komrade-api-server/Cargo.toml`
- Create: `komrade-api-server/src/lib.rs`
- Create: `komrade-api-server/src/ops.rs`
- Create: `komrade-api-server/src/routes/mod.rs`
- Create: `komrade-api-server/src/routes/index.rs`
- Create: `komrade-api-server/src/routes/health.rs`
- Modify: `Cargo.toml` (workspace root)

**Interfaces:**
- Consumes: `komrade_api_spec::HealthResponse` (`{ status: String }`).
- Produces:
  - `komrade_api_server::ServerOps` — `pub trait ServerOps: Send + Sync + 'static {}` (empty).
  - `komrade_api_server::router<S: ServerOps>(ops: Arc<S>) -> axum::Router`.
  - `komrade_api_server::serve<S: ServerOps>(addr: std::net::SocketAddr, ops: Arc<S>) -> std::io::Result<()>`.
  - Routes: `GET /` → `"OK"` (text/plain, 200); `GET /health` → `Json(HealthResponse { status: "ok" })`.

- [ ] **Step 1: Create the crate directories**

```bash
mkdir -p komrade-api-server/src/routes
```

- [ ] **Step 2: Write `Cargo.toml`**

Create `komrade-api-server/Cargo.toml`:

```toml
[package]
name = "komrade-api-server"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "Komrade HTTP API server"

[dependencies]
komrade-api-spec.workspace = true
axum.workspace = true
tokio = { workspace = true, features = ["rt-multi-thread", "macros", "net"] }
tracing.workspace = true

[dev-dependencies]
tower = { version = "0.5", features = ["util"] }
tokio = { workspace = true, features = ["rt-multi-thread", "macros"] }
serde_json.workspace = true
```

- [ ] **Step 3: Add the crate to the workspace**

In the root `Cargo.toml`, add `"komrade-api-server"` to the `members` array, and add to `[workspace.dependencies]`:

```toml
komrade-api-server = { path = "komrade-api-server" }
```

- [ ] **Step 4: Write the `ServerOps` port**

Create `komrade-api-server/src/ops.rs`:

```rust
//! The operations the HTTP API exposes.
//!
//! Implemented by composition adapters in the `komrade` crate.
//! The server stays generic over this port and never depends on `komrade-core`.

/// Port describing the operations the API surface can perform.
///
/// Empty for now: `/` and `/health` need no operations.
/// It grows one method per data endpoint as the API surface lands.
pub trait ServerOps: Send + Sync + 'static {}
```

- [ ] **Step 5: Write the route handlers**

Create `komrade-api-server/src/routes/index.rs`:

```rust
/// Liveness root: returns plain "OK" once the server is serving.
pub async fn index() -> &'static str {
    "OK"
}
```

Create `komrade-api-server/src/routes/health.rs`:

```rust
use axum::Json;
use komrade_api_spec::HealthResponse;

/// Health endpoint: returns the structured health payload.
pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
    })
}
```

Create `komrade-api-server/src/routes/mod.rs`:

```rust
pub mod health;
pub mod index;
```

- [ ] **Step 6: Write `lib.rs` with the router, serve, and a test `ServerOps`**

Create `komrade-api-server/src/lib.rs`:

```rust
pub mod ops;
pub mod routes;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::routing::get;

pub use ops::ServerOps;

/// Build the application router over a `ServerOps` implementation.
pub fn router<S: ServerOps>(ops: Arc<S>) -> Router {
    Router::new()
        .route("/", get(routes::index::index))
        .route("/health", get(routes::health::health))
        .with_state(ops)
}

/// Bind `addr` and serve the router until shutdown.
pub async fn serve<S: ServerOps>(addr: SocketAddr, ops: Arc<S>) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on {addr}");
    axum::serve(listener, router(ops)).await
}

/// Empty `ServerOps` used to exercise the router in tests.
#[cfg(test)]
pub(crate) struct TestOps;

#[cfg(test)]
impl ServerOps for TestOps {}
```

- [ ] **Step 7: Write the failing route tests**

Append to `komrade-api-server/src/routes/index.rs`:

```rust
#[cfg(test)]
mod tests {
    use crate::{TestOps, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use std::sync::Arc;
    use tower::ServiceExt;

    #[tokio::test]
    async fn index_returns_ok() {
        let app = router(Arc::new(TestOps));
        let resp = app
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&body[..], b"OK");
    }
}
```

Append to `komrade-api-server/src/routes/health.rs`:

```rust
#[cfg(test)]
mod tests {
    use crate::{TestOps, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use komrade_api_spec::HealthResponse;
    use std::sync::Arc;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_returns_ok() {
        let app = router(Arc::new(TestOps));
        let resp = app
            .oneshot(Request::get("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let health: HealthResponse = serde_json::from_slice(&body).unwrap();
        assert_eq!(health.status, "ok");
    }
}
```

- [ ] **Step 8: Run the tests to verify they pass**

Run: `cargo test -p komrade-api-server`
Expected: PASS — `index_returns_ok` and `health_returns_ok`.

- [ ] **Step 9: Commit**

```bash
git add komrade-api-server/ Cargo.toml Cargo.lock
git commit -m "feat: add komrade-api-server crate with ServerOps port and health routes"
```

---

### Task 3: Reduce `komrade` to composition roots

**Files:**
- Modify: `komrade/Cargo.toml`
- Replace: `komrade/src/lib.rs`
- Create: `komrade/src/server/mod.rs`
- Create: `komrade/src/server/core.rs`
- Create: `komrade/src/server/dev.rs`
- Replace: `komrade/src/bin/boris.rs`
- Replace: `komrade/src/bin/dimitri.rs`

**Interfaces:**
- Consumes: `komrade_api_server::{ServerOps, serve}`; `komrade_core::{Client, DefaultContext, ConfigResolver}`.
- Produces:
  - `komrade::server::CoreServer` — holds `Client<DefaultContext>`; `CoreServer::new(client) -> Self`; `impl ServerOps`.
  - `komrade::server::DevServer` — unit struct; `impl ServerOps`.

- [ ] **Step 1: Rewrite `komrade/Cargo.toml` dependencies**

Replace the `[dependencies]` and `[dev-dependencies]` sections (the old HTTP/serde/test deps are no longer used — the server moved to `komrade-api-server`):

```toml
[dependencies]
komrade-api-server.workspace = true
komrade-core.workspace = true
tokio = { workspace = true, features = ["rt-multi-thread", "macros"] }
clap.workspace = true
tracing.workspace = true
tracing-subscriber.workspace = true
```

Remove the `[dev-dependencies]` section entirely.

- [ ] **Step 2: Replace `komrade/src/lib.rs`**

Overwrite `komrade/src/lib.rs` with just the composition module:

```rust
pub mod server;
```

- [ ] **Step 3: Write the adapter module**

Create `komrade/src/server/mod.rs`:

```rust
mod core;
mod dev;

pub use core::CoreServer;
pub use dev::DevServer;
```

Create `komrade/src/server/core.rs`:

```rust
use komrade_api_server::ServerOps;
use komrade_core::{Client, DefaultContext};

/// Production `ServerOps` adapter holding a live core client.
///
/// `client` is unused until the first data endpoint lands; it is held here
/// so real `ServerOps` methods can call core's blocking use cases via
/// `tokio::task::spawn_blocking(move || self.client. …)`.
pub struct CoreServer {
    #[allow(dead_code)]
    client: Client<DefaultContext>,
}

impl CoreServer {
    pub fn new(client: Client<DefaultContext>) -> Self {
        Self { client }
    }
}

impl ServerOps for CoreServer {}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn core_server_is_send_and_sync() {
        assert_send::<CoreServer>();
        assert_sync::<CoreServer>();
    }
}
```

Create `komrade/src/server/dev.rs`:

```rust
use komrade_api_server::ServerOps;

/// Dev `ServerOps` stub for `dimitri`; will carry seed data later.
pub struct DevServer;

impl ServerOps for DevServer {}
```

- [ ] **Step 4: Rewrite `boris.rs` (prod composition root)**

Overwrite `komrade/src/bin/boris.rs`:

```rust
use std::net::SocketAddr;
use std::sync::Arc;

use clap::Parser;
use komrade::server::CoreServer;
use komrade_core::{Client, ConfigResolver};

#[derive(Debug, Parser)]
struct Args {
    #[clap(long, env = "KOMRADE_PORT", default_value = "8080")]
    port: u16,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let args = Args::parse();
    let config = ConfigResolver::load(None)?;
    let client = Client::from_config(config)?;
    let ops = Arc::new(CoreServer::new(client));

    let addr = SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("boris reporting for duty!");
    komrade_api_server::serve(addr, ops).await?;
    Ok(())
}
```

- [ ] **Step 5: Rewrite `dimitri.rs` (dev composition root)**

Overwrite `komrade/src/bin/dimitri.rs`:

```rust
use std::net::SocketAddr;
use std::sync::Arc;

use clap::Parser;
use komrade::server::DevServer;

#[derive(Debug, Parser)]
struct Args {
    #[clap(long, env = "KOMRADE_PORT", default_value = "3000")]
    port: u16,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    let ops = Arc::new(DevServer);

    let addr = SocketAddr::from(([0, 0, 0, 0], args.port));
    tracing::info!("dimitri reporting for duty! (dev mode)");
    komrade_api_server::serve(addr, ops).await?;
    Ok(())
}
```

- [ ] **Step 6: Build the binaries and run the crate tests**

Run: `cargo build --bin boris --bin dimitri && cargo test -p komrade`
Expected: both binaries compile; `core_server_is_send_and_sync` passes. If `CoreServer` fails the `Send`/`Sync` bound here, Task 1 regressed — fix git before continuing.

- [ ] **Step 7: Commit**

```bash
git add komrade/ Cargo.lock
git commit -m "refactor: reduce komrade to composition roots over komrade-api-server"
```

---

### Task 4: Workspace verification

**Files:** none (verification only).

- [ ] **Step 1: Build the whole workspace**

Run: `cargo build`
Expected: all crates compile, including `komrade-api-server` and the rewired `komrade`.

- [ ] **Step 2: Run all tests**

Run: `cargo test`
Expected: all tests pass, including every `Send`/`Sync` guard (leaf, composite, and `CoreServer`) and the api-server route tests.

- [ ] **Step 3: Lint and format**

Run: `cargo clippy --all-targets && cargo fmt --check`
Expected: no clippy warnings, no formatting diffs.

- [ ] **Step 4: Smoke-test the dev server (optional, manual)**

Run: `just dimitri &` then `curl -s localhost:3000/ && curl -s localhost:3000/health`
Expected: `OK` then `{"status":"ok"}`. Stop the background server afterward.

- [ ] **Step 5: Commit any fixes**

Only if Steps 1–3 surfaced issues:

```bash
git add -A
git commit -m "fix: resolve workspace build/lint issues for api-server extraction"
```
