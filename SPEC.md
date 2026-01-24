# Komrade Style Guide

## Architecture

### Crate Structure

- `komrade-core` - Business logic, use cases, domain types
- `komrade-cli` - Thin CLI layer, just parses args and calls core
- `komrade-tmux` - Tmux integration

### Client operations

```

The CLI should just pass simple inputs.
The core handles all orchestration (loading config, opening git, creating worktrees, etc.).

```rust
// Good: CLI is thin
let client = Client::new()?;
let result = client.start_session(&prompt, opts)?;
```

```rust
// Bad: CLI does setup
let config = ConfigResolver::load(args.config_path)?;
let git = GitoxideBackend::open(Some(&repo_path), config.git)?;
let worktree_manager = WorktreeManager::new(git);
let registry = Registry::new()?;
let start = StartSession::new(&worktree_manager, &registry);
```

### No Unnecessary Wrappers

Don't create "service" classes that just wrap another type.

```rust
// Bad: pointless wrapper
pub struct SessionService {
    registry: Registry,
}
impl SessionService {
    pub fn create(&self, ...) { self.registry.save(...) }
    pub fn delete(&self, id: &str) { self.registry.remove(id) }
    pub fn list(&self, opts: ListOpts) { self.registry.list(opts) }
}

// Good: use Registry directly
registry.save(&session)?;
registry.remove(&session.id)?;
registry.list(ListOpts::new())?;
```

## API Design

### Extension Traits Over Static Methods

Use extension traits for operations on collections.

```rust
// Bad: static method with awkward call site
SessionMatcher::find_matches(&sessions, query)

// Good: extension trait
pub trait SessionMatch {
    fn find_matches(&self, query: &str) -> Vec<&Session>;
}
impl SessionMatch for [Session] { ... }

// Clean call site
sessions.find_matches(query)
```

### Domain Methods Over Leaking Internals

Add methods to domain types instead of exposing implementation details.

```rust
// Bad: leaking internals
if !session.path.exists() { ... }
let status = if session.path.exists() { "ok" } else { "stale" };

// Good: domain method
if session.is_stale() { ... }
let status = if session.is_stale() { "stale" } else { "ok" };
```

### CLI Provides Context

The CLI knows the runtime context.
Don't have core assume it.

```rust
// Bad: core reads environment
let current_dir = std::env::current_dir().ok();

// Good: CLI provides it
pub struct StartSessionInput {
    pub cwd: Option<PathBuf>,
}
// CLI:
cwd: std::env::current_dir().ok(),
```

## Naming

- Use cases: `start_session`, `open_session` (functions, not structs)
- Input structs: `StartSessionInput`, `OpenSessionInput`
- Result structs: `StartSessionResult` (only if returning multiple values)
- Traits for slice operations: `SessionMatch` (noun describing capability)
- Domain predicates: `is_stale()`, `is_valid()` (not `check_stale()`)

## Error Handling

Public error types describe what the user was trying to do, not internal implementation details.
Internal errors are preserved in the exn chain for debugging.

Use `thiserror` for defining error enums and `exn` for error chaining with `or_raise()`.

```rust
use komrade_core::prelude::*;

#[derive(Error, Debug)]
pub enum StartSessionError {
    #[error("Failed to create branch")]
    BranchFailed,
    #[error("Failed to create worktree")]
    WorktreeFailed,
    #[error("Failed to create session")]
    SessionFailed,
}

// Wrap internal errors with user-facing messages
self.git.branch_exists(&name).or_raise(|| StartSessionError::BranchFailed)?;
self.registry.save(&session).or_raise(|| StartSessionError::SessionFailed)?;
```

## Testing

Tests live in the same file as the code they test,
in a `#[cfg(test)]` module.

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_something() { ... }
}
```

## Examples

Example configurations live in `examples/`.
Each example gets its own directory and should be fully working.
Prefix directory names with the feature they demonstrate (e.g., `layout-`, `worktree-`).

```
examples/
├── layout-dev/          # Editor + test watcher + shell
│   ├── .komrade.toml
│   └── layout.kdl
├── layout-split/        # Simple two-pane split
│   ├── .komrade.toml
│   └── layout.kdl
└── layout-inline/       # Inline KDL in TOML
    └── .komrade.toml
```

To use an example,
copy its `.komrade.toml` (and any referenced files) to your project root.

## Documentation

### One Sentence Per Line

Write documentation as if you were writing code.
Start a new line at the end of each sentence,
and split sentences at natural breaks between clauses.

This allows commenting on specific sentences in a pull request.
If a change is made to a sentence,
the diff will only show the difference between the old and new sentence,
not the complete paragraph.

### Guides vs Reference

Guides are written in the second person (you),
and are intended to be read from start to finish.

Reference material is written in the third person (it),
and is intended to be used as a reference in non-linear fashion.

### Active Voice

Use the active voice.
It is more direct, easier to read, and more concise.

- "The item is created" (active)
- "You can configure the item" (active)
