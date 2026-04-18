# Console & API Scaffolding Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Scaffold four new crates (`komrade-api-spec`, `komrade-api-client`, `komrade-console`, `komrade`) to support a Dioxus WASM console with an Axum API backend.

**Architecture:** Shared serde types in `komrade-api-spec`, typed HTTP client in `komrade-api-client`, Dioxus WASM frontend in `komrade-console`, and an Axum server in `komrade` with composition root binaries `boris` (prod) and `dimitri` (dev). The server will integrate with `komrade-core` later; this plan only scaffolds the crate structure with a `/health` endpoint.

**Tech Stack:** Rust 2024 edition, Axum, Dioxus (WASM), Tailwind CSS 4, serde, reqwest, clap, tokio

---

## File Map

### komrade-api-spec (new crate)
- `komrade-api-spec/Cargo.toml`
- `komrade-api-spec/src/lib.rs` — `HealthResponse` struct, `ErrorResponse` struct

### komrade-api-client (new crate)
- `komrade-api-client/Cargo.toml`
- `komrade-api-client/src/lib.rs` — `ApiClient` struct with base URL, `ApiError`, helper methods
- `komrade-api-client/src/error.rs` — `ApiError` enum
- `komrade-api-client/src/health.rs` — `HealthApi` with `check()` method

### komrade (server, new crate)
- `komrade/Cargo.toml`
- `komrade/src/lib.rs` — `router()` function, health handler
- `komrade/src/bin/boris.rs` — production entry point (port 8080)
- `komrade/src/bin/dimitri.rs` — dev entry point (port 3000)

### komrade-console (new crate)
- `komrade-console/Cargo.toml`
- `komrade-console/Dioxus.toml`
- `komrade-console/src/main.rs` — Dioxus app entry point with placeholder page
- `komrade-console/assets/input.css` — Tailwind CSS 4 input file
- `komrade-console/assets/tailwind.config.js` — Tailwind config

### Workspace
- `Cargo.toml` — add four new members and workspace dependencies

---

### Task 1: Create komrade-api-spec crate

**Files:**
- Create: `komrade-api-spec/Cargo.toml`
- Create: `komrade-api-spec/src/lib.rs`
- Modify: `Cargo.toml` (workspace root)

- [ ] **Step 1: Create the crate directory**

```bash
mkdir -p komrade-api-spec/src
```

- [ ] **Step 2: Write Cargo.toml**

Create `komrade-api-spec/Cargo.toml`:

```toml
[package]
name = "komrade-api-spec"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "Shared API types for komrade"

[dependencies]
serde.workspace = true
thiserror.workspace = true

[dev-dependencies]
serde_json = "1"
```

- [ ] **Step 3: Write lib.rs with types and tests**

Create `komrade-api-spec/src/lib.rs`:

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_response_roundtrip() {
        let resp = HealthResponse {
            status: "ok".to_string(),
        };
        let json = serde_json::to_string(&resp).unwrap();
        let back: HealthResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(back, resp);
    }

    #[test]
    fn error_response_roundtrip() {
        let resp = ErrorResponse {
            error: "not_found".to_string(),
            message: "Resource not found".to_string(),
        };
        let json = serde_json::to_string(&resp).unwrap();
        let back: ErrorResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(back, resp);
    }
}
```

- [ ] **Step 4: Add to workspace**

In the root `Cargo.toml`, add `"komrade-api-spec"` to the `members` list and add to `[workspace.dependencies]`:

```toml
komrade-api-spec = { path = "komrade-api-spec" }
```

Also add `serde_json` to workspace dependencies (it's not currently there):

```toml
serde_json = "1"
```

- [ ] **Step 5: Verify it builds and tests pass**

```bash
cargo test -p komrade-api-spec
```

Expected: 2 tests pass.

- [ ] **Step 6: Commit**

```bash
git add komrade-api-spec/ Cargo.toml Cargo.lock
git commit -m "feat: scaffold komrade-api-spec crate with health and error types"
```

---

### Task 2: Create komrade server crate

**Files:**
- Create: `komrade/Cargo.toml`
- Create: `komrade/src/lib.rs`
- Create: `komrade/src/bin/boris.rs`
- Create: `komrade/src/bin/dimitri.rs`
- Modify: `Cargo.toml` (workspace root)

- [ ] **Step 1: Create the crate directories**

```bash
mkdir -p komrade/src/bin
```

- [ ] **Step 2: Write Cargo.toml**

Create `komrade/Cargo.toml`:

```toml
[package]
name = "komrade"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "Komrade API server"

[dependencies]
komrade-api-spec.workspace = true
axum.workspace = true
tokio = { workspace = true, features = ["rt-multi-thread", "macros"] }
clap.workspace = true
serde.workspace = true
serde_json.workspace = true
tracing.workspace = true
tracing-subscriber.workspace = true

[dev-dependencies]
reqwest = { workspace = true, features = ["json"] }
tokio = { workspace = true, features = ["rt-multi-thread", "macros"] }
```

- [ ] **Step 3: Add workspace dependencies**

In root `Cargo.toml`, add to `[workspace.dependencies]`:

```toml
axum = "0.8"
```

And add to `members`:

```toml
"komrade"
```

And add the workspace self-reference:

```toml
komrade = { path = "komrade" }
```

- [ ] **Step 4: Write lib.rs with router and health handler**

Create `komrade/src/lib.rs`:

```rust
use axum::Json;
use axum::routing::get;
use komrade_api_spec::HealthResponse;

pub fn router() -> axum::Router {
    axum::Router::new().route("/health", get(health_handler))
}

async fn health_handler() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
    })
}

pub async fn serve(app: axum::Router, port: u16) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    tracing::info!("listening on port {port}");
    axum::serve(listener, app).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_returns_ok() {
        let app = router();
        let resp = app
            .oneshot(Request::get("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let health: HealthResponse = serde_json::from_slice(&body).unwrap();
        assert_eq!(health.status, "ok");
    }
}
```

- [ ] **Step 5: Write boris.rs (production binary)**

Create `komrade/src/bin/boris.rs`:

```rust
use clap::Parser;

#[derive(Debug, Parser)]
struct Args {
    #[clap(long, env = "KOMRADE_PORT", default_value = "8080")]
    port: u16,
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let args = Args::parse();
    let app = komrade::router();

    tracing::info!("boris reporting for duty!");
    komrade::serve(app, args.port).await
}
```

- [ ] **Step 6: Write dimitri.rs (dev binary)**

Create `komrade/src/bin/dimitri.rs`:

```rust
use clap::Parser;

#[derive(Debug, Parser)]
struct Args {
    #[clap(long, env = "KOMRADE_PORT", default_value = "3000")]
    port: u16,
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    let app = komrade::router();

    tracing::info!("dimitri reporting for duty! (dev mode)");
    komrade::serve(app, args.port).await
}
```

- [ ] **Step 7: Verify build and tests**

```bash
cargo test -p komrade
cargo build --bin boris
cargo build --bin dimitri
```

Expected: 1 test passes, both binaries compile.

- [ ] **Step 8: Commit**

```bash
git add komrade/ Cargo.toml Cargo.lock
git commit -m "feat: scaffold komrade server crate with boris and dimitri binaries"
```

---

### Task 3: Create komrade-api-client crate

**Files:**
- Create: `komrade-api-client/Cargo.toml`
- Create: `komrade-api-client/src/lib.rs`
- Create: `komrade-api-client/src/error.rs`
- Create: `komrade-api-client/src/health.rs`
- Modify: `Cargo.toml` (workspace root)

- [ ] **Step 1: Create the crate directories**

```bash
mkdir -p komrade-api-client/src
```

- [ ] **Step 2: Write Cargo.toml**

Create `komrade-api-client/Cargo.toml`:

```toml
[package]
name = "komrade-api-client"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "HTTP client for the komrade API"

[dependencies]
komrade-api-spec.workspace = true
reqwest = { workspace = true, features = ["json"] }
serde.workspace = true
thiserror.workspace = true
```

- [ ] **Step 3: Add to workspace**

In root `Cargo.toml`, add `"komrade-api-client"` to `members` and:

```toml
komrade-api-client = { path = "komrade-api-client" }
```

- [ ] **Step 4: Write error.rs**

Create `komrade-api-client/src/error.rs`:

```rust
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("API error (HTTP {status}): {message}")]
    Api { status: u16, message: String },

    #[error(transparent)]
    Request(#[from] reqwest::Error),
}
```

- [ ] **Step 5: Write health.rs**

Create `komrade-api-client/src/health.rs`:

```rust
use crate::{ApiClient, ApiError};
use komrade_api_spec::HealthResponse;

pub struct HealthApi<'a>(pub(crate) &'a ApiClient);

impl HealthApi<'_> {
    pub async fn check(&self) -> Result<HealthResponse, ApiError> {
        self.0.get("/health").await
    }
}
```

- [ ] **Step 6: Write lib.rs**

Create `komrade-api-client/src/lib.rs`:

```rust
pub mod error;
pub mod health;

use serde::de::DeserializeOwned;

pub use error::ApiError;
pub use health::HealthApi;

#[derive(Clone)]
pub struct ApiClient {
    client: reqwest::Client,
    api_url: String,
}

impl ApiClient {
    pub fn new(api_url: impl Into<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            api_url: api_url.into().trim_end_matches('/').to_string(),
        }
    }

    pub fn health(&self) -> HealthApi<'_> {
        HealthApi(self)
    }

    pub(crate) async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let path = path.strip_prefix('/').unwrap_or(path);
        let resp = self
            .client
            .get(format!("{}/{path}", self.api_url))
            .send()
            .await?;
        if resp.status().is_success() {
            Ok(resp.json::<T>().await?)
        } else {
            let status = resp.status().as_u16();
            let message = resp
                .json::<komrade_api_spec::ErrorResponse>()
                .await
                .map(|e| e.message)
                .unwrap_or_else(|_| "unknown error".to_string());
            Err(ApiError::Api { status, message })
        }
    }
}
```

- [ ] **Step 7: Verify it builds**

```bash
cargo build -p komrade-api-client
```

Expected: compiles without errors.

- [ ] **Step 8: Commit**

```bash
git add komrade-api-client/ Cargo.toml Cargo.lock
git commit -m "feat: scaffold komrade-api-client crate with health check"
```

---

### Task 4: Create komrade-console crate (Dioxus WASM)

**Files:**
- Create: `komrade-console/Cargo.toml`
- Create: `komrade-console/Dioxus.toml`
- Create: `komrade-console/src/main.rs`
- Create: `komrade-console/assets/input.css`
- Modify: `Cargo.toml` (workspace root)

- [ ] **Step 1: Check dx is installed**

```bash
dx --version
```

If not installed, install with:

```bash
cargo install dioxus-cli
```

- [ ] **Step 2: Create the crate directories**

```bash
mkdir -p komrade-console/src
mkdir -p komrade-console/assets
```

- [ ] **Step 3: Write Cargo.toml**

Create `komrade-console/Cargo.toml`:

```toml
[package]
name = "komrade-console"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "Komrade web console"

[dependencies]
komrade-api-spec.workspace = true
dioxus = { version = "0.6", features = ["web"] }
```

- [ ] **Step 4: Write Dioxus.toml**

Create `komrade-console/Dioxus.toml`:

```toml
[application]
name = "komrade-console"

[web.app]
title = "Komrade Console"

[web.resource]
style = ["assets/tailwind.css"]

[web.watcher]
watch_path = ["src", "assets"]
```

- [ ] **Step 5: Write the Tailwind CSS input file**

Create `komrade-console/assets/input.css`:

```css
@import "tailwindcss";
```

- [ ] **Step 6: Write the main.rs with placeholder page**

Create `komrade-console/src/main.rs`:

```rust
use dioxus::prelude::*;

fn main() {
    dioxus::launch(app);
}

fn app() -> Element {
    rsx! {
        div { class: "min-h-screen bg-gray-950 text-gray-100 flex items-center justify-center",
            div { class: "text-center",
                h1 { class: "text-4xl font-bold mb-4", "Komrade Console" }
                p { class: "text-gray-400", "Coming soon, comrade." }
            }
        }
    }
}
```

- [ ] **Step 7: Add to workspace**

In root `Cargo.toml`, add `"komrade-console"` to `members` and add workspace dependency:

```toml
dioxus = { version = "0.6", features = ["web"] }
```

And:

```toml
komrade-console = { path = "komrade-console" }
```

- [ ] **Step 8: Verify it builds**

```bash
cargo build -p komrade-console
```

Expected: compiles without errors. (WASM build via `dx serve` tested manually.)

- [ ] **Step 9: Commit**

```bash
git add komrade-console/ Cargo.toml Cargo.lock
git commit -m "feat: scaffold komrade-console crate with Dioxus and Tailwind 4"
```

---

### Task 5: Verify full workspace builds

- [ ] **Step 1: Build entire workspace**

```bash
cargo build
```

Expected: all crates compile, including the four new ones.

- [ ] **Step 2: Run all tests**

```bash
cargo test
```

Expected: all existing tests still pass, new tests in `komrade-api-spec` and `komrade` pass.

- [ ] **Step 3: Run clippy**

```bash
cargo clippy
```

Expected: no new warnings.

- [ ] **Step 4: Run fmt**

```bash
cargo fmt
```

Expected: no formatting changes needed.

- [ ] **Step 5: Commit any fixes if needed**

Only if previous steps revealed issues.
