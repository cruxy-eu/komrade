# Agents Design

## Summary

New `komrade-agent` crate providing agent definitions, markdown parsing, and discovery.
No integration with komrade-core, CLI, or sessions in this scope.

## Data Model

### Newtypes

- `AgentId(String)` — derived from filename (e.g. `architect.md` → `"architect"`)
- `AgentName(String)` — persona name (e.g. `"Bob"`)
- `Emoji(String)` — generic emoji newtype (e.g. `"🏗️"`)
- `AgentRole(String)` — human-readable role (e.g. `"Software Architect"`)
- `AgentModel(String)` — AI model identifier (e.g. `"opus"`, `"sonnet"`)
- `AgentTool(String)` — tool allowlist entry
- `AgentTag(String)` — user-defined tag for filtering/grouping
- `AgentPrompt(String)` — system prompt (markdown body)

`From<&str>` (panicking) on `AgentId` for test ergonomics.

### Agent

```rust
pub struct Agent {
    pub id: AgentId,
    pub identity: AgentIdentity,
    pub description: String,
    pub model: Option<AgentModel>,
    pub tools: Vec<AgentTool>,
    pub tags: Vec<AgentTag>,
    pub prompt: AgentPrompt,
}
```

### AgentIdentity

```rust
pub struct AgentIdentity {
    pub name: AgentName,
    pub emoji: Emoji,
    pub role: AgentRole,
}
```

## Markdown Format

Agent files live in `.komrade/agents/` (project) or `~/.config/komrade/agents/` (user).

Example (`.komrade/agents/architect.md`):

```markdown
---
identity:
  name: Bob
  emoji: "🏗️"
  role: Software Architect
description: Designs system architecture and reviews structural decisions
model: opus
tags: [design, review]
---

You are a senior software architect. Focus on...
```

- `id` is derived from the filename, not from frontmatter.
- YAML frontmatter parsed with `serde_yaml`.
- Body after frontmatter becomes the `AgentPrompt`.
- All fields except identity are optional.

## Registry

`AgentRegistry` is a concrete in-memory store, not a trait:

```rust
pub struct AgentRegistry {
    agents: HashMap<AgentId, Agent>,
}

impl AgentRegistry {
    pub fn new() -> Self;
    pub fn register(&mut self, agent: Agent);
    pub fn get(&self, id: &AgentId) -> Option<&Agent>;
    pub fn list(&self) -> Vec<&Agent>;
    pub fn find_by_tag(&self, tag: &AgentTag) -> Vec<&Agent>;
}
```

## Loader

`AgentLoader` is a trait for loading agents from a source into a registry:

```rust
pub trait AgentLoader {
    fn load(&self, registry: &mut AgentRegistry) -> Result<(), AgentLoadError>;
}
```

### FsAgentLoader

Production implementation that scans a directory of `.md` files:

```rust
pub struct FsAgentLoader {
    dir: PathBuf,
}
```

- Scans the given directory for `*.md` files.
- Parses each file into an `Agent`.
- Registers each agent into the provided registry.
- Later loaders win on `AgentId` collision (allows user config to override project agents).

Discovery order:
1. Project: `.komrade/agents/`
2. User: `~/.config/komrade/agents/`

## Crate Structure

`komrade-agent/src/`:

- `lib.rs` — re-exports
- `agent.rs` — `Agent`, `AgentIdentity`, newtypes
- `registry.rs` — `AgentRegistry`
- `loader.rs` — `AgentLoader` trait
- `fs.rs` — `FsAgentLoader`
- `error.rs` — error types

## Error Handling

`thiserror` + `exn` crate.
Per-function error types, `or_raise()` pattern.
Never `#[from]` on cross-module errors.

## Testing

- Unit tests for markdown parsing (valid, missing fields, malformed YAML).
- Unit tests for registry (register, get, list, find_by_tag, collision).
- `FsAgentLoader` tested against temp directories with real `.md` files.
- `From<&str>` on `AgentId` for test ergonomics.

## Out of Scope

- Session integration (`Session.agent` field).
- CLI commands (`komrade agents list`).
- Context trait changes.
- Pipeline stages / crew orchestration.
