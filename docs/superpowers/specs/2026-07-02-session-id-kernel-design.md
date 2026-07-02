# SessionId in komrade-kernel, generation via extension trait

Move the `SessionId` primitive into a new leaf crate `komrade-kernel` so it can be shared by both `komrade-core` and `komrade-api-spec`, and use it in the API spec (`id: SessionId` instead of `id: String`).
Keep id generation (`nanoid`) in `komrade-core` via an extension trait, so `nanoid` never reaches the WASM console.

## Motivation

`SessionSummary.id` and `Event::SessionRemoved.id` are plain `String`s on the API surface, losing the type safety of the domain's `SessionId`.
We want the spec to use `SessionId`.

`SessionId` currently lives in `komrade-core/src/session/id.rs` and its `new()` / `Default` generate a random id with `nanoid`.
`nanoid` (via `rand`/`getrandom`) is problematic on `wasm32-unknown-unknown` and, more fundamentally, id *generation* is a server-side concern the console must never perform.
So the shared type must carry no generation code.

## Key insight

The only generation site is the session builder's `self.id.unwrap_or_default()` (`komrade-core/src/session/mod.rs`), where `Default` → `new()` → `nanoid`.
Generation is already core-only.
So the shared `SessionId` can be a **pure serde newtype** with no `new()`, no `Default`, and no `nanoid`; core keeps generation separately.

`SessionId` is `#[serde(transparent)]` over `String`, so on the wire it is a bare string — switching the spec from `String` to `SessionId` is JSON-compatible and changes no payloads.

## komrade-kernel (new crate)

A leaf crate for shared domain primitives. Depends on `serde` only.

```rust
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(String);

impl SessionId {
    pub fn as_str(&self) -> &str { &self.0 }
}

impl std::fmt::Display for SessionId { /* writes self.0 */ }
impl From<String> for SessionId { /* wrap */ }
impl From<&str> for SessionId { /* wrap */ }
impl AsRef<str> for SessionId { /* &self.0 */ }
```

Explicitly **not** present: `new()`, `Default`, `nanoid`, `ID_ALPHABET`.

The inner `String` becomes private (was `pub`); construction is via `From`, reads via `as_str`/`Display`/`AsRef`.

## komrade-core

Keeps the `nanoid` dependency. Owns generation via a small generic `Id` trait in `komrade-core/src/session/id.rs`:

```rust
use komrade_kernel::SessionId;
use nanoid::nanoid;

const ID_ALPHABET: [char; 36] = [ /* 0-9 a-z, moved from kernel */ ];

/// A generatable id. Defined in core (not kernel) because generation pulls in
/// `nanoid`; a local trait can be implemented for kernel's foreign id types.
pub trait Id {
    fn generate() -> Self;
}

impl Id for SessionId {
    fn generate() -> Self {
        SessionId::from(nanoid!(21, &ID_ALPHABET))
    }
}
```

Callers write `SessionId::generate()` with `Id` in scope (or `<SessionId as Id>::generate()`).
Future id types get one more `impl Id for _` in core — no new trait.

- `komrade-core` depends on `komrade-kernel`.
- `SessionId` and the `Id` trait are re-exported from `komrade-core::prelude` so existing `use komrade_core::...::SessionId` paths keep working (adjust the re-export source).
- The session builder changes `self.id.unwrap_or_default()` to `self.id.unwrap_or_else(SessionId::generate)`.
- The random `Default` impl is removed (the builder was its only user).
- `komrade-core/src/session/id.rs` no longer defines `SessionId`; it defines the `Id` trait + the `SessionId` generator impl.

## komrade-api-spec

Depends on `komrade-kernel`. Uses `SessionId` on the wire types:

```rust
use komrade_kernel::SessionId;

pub struct SessionSummary {
    pub id: SessionId,
    // branch, prompt, created_at, is_stale unchanged
}

pub enum Event {
    SessionRemoved { id: SessionId },
}
```

Re-export `SessionId` from `komrade-api-spec` (so it appears in the crate's public API alongside `SessionSummary`).

## komrade-api-client

Re-exports `SessionId` alongside `SessionSummary`/`Event`, so console consumers depend on the client alone:

```rust
pub use komrade_api_spec::{Event, HealthResponse, SessionId, SessionSummary};
```

## komrade-console

Gets `SessionId` transitively via `komrade-api-client`; **no `nanoid`** (not in kernel). Call-site adjustments:

- `Copyable { value: session.id.to_string() }` (was a `String`; `SessionId: Display`).
- `SessionCard { key: "{session.id}", ... }` — unchanged (`Display`).
- The SSE removal `list.retain(|session| session.id != id)` — unchanged (`SessionId: PartialEq`).

## komrade (server) and CoreServer adapter

The `CoreServer` `summary()` projection maps a core `Session` to `SessionSummary`.
`session.id` is already a `SessionId`, so `id: session.id.clone()` replaces `id: session.id.as_str().to_string()`.
`Event::SessionRemoved` is built from a `SessionId` (the id being removed) rather than a `String`.

## Dependency graph

```
komrade-kernel ← komrade-core
komrade-kernel ← komrade-api-spec ← komrade-api-client ← komrade-console
```

Acyclic; `nanoid` is confined to `komrade-core`.

## Workspace integration

- Add `komrade-kernel` to workspace `members` and `[workspace.dependencies]` (`komrade-kernel = { path = "komrade-kernel" }`).
- `komrade-core` and `komrade-api-spec` gain a `komrade-kernel` dependency.
- `nanoid` stays a `komrade-core` dependency only (already the case).

## Testing

- `komrade-kernel`: a serde round-trip test asserting `SessionId` serializes as a bare string (`"abc"`, not `{"0":"abc"}`).
- `komrade-core`: a test that `SessionId::generate()` produces distinct 21-char ids (moved/adapted from the existing id tests).
- Existing `komrade-core` / integration tests continue to pass; any `SessionId::new()` / `Default` usage in tests becomes `SessionId::generate()`.
- `komrade-api-spec`: existing `SessionSummary` round-trip test still passes (wire format unchanged).

## Out of scope

- Moving any other type (`Session`, branch names, etc.) into `komrade-kernel` — the crate starts with `SessionId` only.
- Any change to id format, length, or alphabet.
- Feature flags (generation lives in core, so none are needed).
