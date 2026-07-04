# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Build & Test

```bash
cargo build                        # debug build
cargo build --release              # optimized release build
cargo test                         # all tests, all crates
cargo test -p komrade-core         # single crate
cargo test -p komrade-core session # tests matching "session" in komrade-core
cargo clippy                       # lint
cargo fmt                          # format
cargo install --path komrade-cli   # install binary
```

Rust 1.96.1 toolchain, 2024 edition. See `rust-toolchain.toml`.

## Architecture

Sixteen-crate workspace. Core logic lives in `komrade-core`; the CLI, the HTTP daemon, and the web console are all thin adapters over it.

**Core & primitives**

- **komrade-core** — All business logic: client API, config, sessions, worktrees, git, branch naming.
- **komrade-kernel** — Shared, dependency-light domain primitives (e.g. `SessionId`). A leaf crate depended on by both core and the API spec.

**CLI**

- **komrade-cli** — Thin CLI layer (`komrade` binary). Parses args with clap derive, calls core, formats output. No business logic here.

**Backends (behind traits, mocked in tests)**

- **komrade-git** — Git backend abstraction: `GitBackend` trait, `GitoxideBackend` (production), `MockGitBackend` (testing).
- **komrade-pty** — PTY backend abstraction: `PtyBackend` trait (factory), `Pty` trait (session handle), `Socket` newtype, mocks for testing.
- **komrade-dtach** — dtach PTY backend: `DtachBackend`/`DtachPty` implementing `PtyBackend`/`Pty` traits.
- **komrade-tmux** — Tmux integration: window traits, tmux command wrappers, session-aware windows.
- **komrade-tmux-layout** — KDL-based tmux layout parsing with template variable substitution.
- **komrade-check-git** — Git status checks used to report session state.

**HTTP daemon & web console**

- **komrade-api-spec** — Shared serde wire types (`SessionSummary`, `Event`, `ErrorResponse`). Depends only on serde and kernel; consumed by both server and client.
- **komrade-api-server** — HTTP layer over a `ServerOps` port trait it owns; core-agnostic (depends on api-spec only). Routes under `/api`, plus an SSE event stream.
- **komrade-api-client** — Typed HTTP client (WASM-compatible) mirroring the server; re-exports the spec types so consumers depend on the client alone.
- **komrade** — Composition roots only: the `boris` (prod, over real `komrade-core`) and `dimitri` (dev, seeded) binaries that bind core to `ServerOps` and serve the console.
- **komrade-console** — Dioxus/WASM web console; talks to the daemon via `komrade-api-client`.

**Other**

- **komrade-agent** — Agent definitions and discovery.
- **komrade-logging** — Shared tracing/logging setup (`komrade_logging::init()`).

### Key design principle

Core is the application layer. The CLI (`komrade-cli`) and the HTTP daemon (`komrade` binaries over `komrade-api-server`) are both thin adapters over `Client` in komrade-core — one in-process, one over HTTP. All orchestration (config loading, git operations, worktree creation, session management) lives in `Client`. See SPEC.md for the full style guide.

### Dependency injection via Context trait

`Client<C: Context>` is generic over a `Context` trait that provides:
- `Git: GitBackend` — git operations (gitoxide in production, mock in tests)
- `Sessions: SessionStore` — session persistence (file registry in production, mock in tests)
- `Windows: Windows` — tmux window management (real tmux in production, mock in tests)

This is the primary testing seam. See `komrade-core/src/client/mod.rs`.

### Client operations pattern

Each operation (start, open, rm, prune) is a separate module under `komrade-core/src/client/` with:
- An `Opts` struct (input options)
- An `Output` struct (return value)
- An `Error` enum (operation-specific errors)
- A method on `Client<C>`

### Session storage

- Central registry: `~/.local/share/komrade/sessions/<id>.toml`
- Local session file: `.komrade.local.toml` in each worktree
- Sessions matched by: ID prefix, directory name, branch, prompt words

### Config precedence

1. CLI flags (highest)
2. Repo `.komrade.toml`
3. Parent repo `.komrade.toml` (if in worktree)
4. `~/.config/komrade/config.toml` (user defaults)

## Conventions

Read SPEC.md for the full style guide. Key points:

### Error handling

Use `thiserror` for error enums + `exn` crate for error chaining. Always use `or_raise()` — never `#[from]` on error variants for cross-module errors.

```rust
use komrade_core::prelude::*;  // re-exports exn::{Exn, Result, ResultExt, OptionExt, bail}

self.git.branch_exists(&name).or_raise(|| StartSessionError::BranchFailed)?;
```

### API design

- Use cases as functions on `Client`, not standalone structs
- Extension traits over static methods (`sessions.find_matches(query)`)
- Domain methods over leaking internals (`session.is_stale()`)
- CLI provides runtime context (cwd), core never reads environment

### Naming

- Error types: `<Domain>Error` (e.g., `GitError`, `RegistryError`)
- Operation types: `<Action><Domain>Opts`, `<Action><Domain>Output`
- Trait names: noun describing capability (e.g., `SessionMatch`, `SessionStore`)
- Domain predicates: `is_stale()`, `is_valid()` (not `check_stale()`)

### Testing

- Unit tests in `#[cfg(test)] mod tests` at bottom of source files
- Integration tests in `komrade-core/tests/` with shared helpers in `tests/common/mod.rs`
- `TestContext` implements `Context` with real git (`GitoxideBackend`) + `MockRegistry` + `MockWindows`
- `TempRepo` creates a real temporary git repo with initial commit (required for worktree tests)
- `TestClientBuilder` (via `repo.client().build()`) wires up `Client<TestContext>` with sensible defaults
- For unit tests in komrade-tmux: `MockWindow`, `MockWindows` with call recording via `MockCall` enum

### Documentation style

One sentence per line in docs and markdown (see SPEC.md § Documentation).
