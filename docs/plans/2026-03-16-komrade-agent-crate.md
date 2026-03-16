# komrade-agent Crate Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Create the `komrade-agent` crate with agent data model, markdown parsing, in-memory registry, and filesystem loader.

**Architecture:** Standalone crate, no integration with komrade-core/CLI. Agent definitions parsed from markdown files with YAML frontmatter. `AgentRegistry` is a concrete in-memory store. `AgentLoader` trait with `FsAgentLoader` implementation scans directories for `.md` files.

**Tech Stack:** `serde`, `serde_yaml`, `thiserror`, `exn`

---

### Task 1: Scaffold the crate

**Files:**
- Create: `komrade-agent/Cargo.toml`
- Create: `komrade-agent/src/lib.rs`
- Modify: `Cargo.toml` (workspace root)

**Step 1: Create `komrade-agent/Cargo.toml`**

```toml
[package]
name = "komrade-agent"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "Agent definitions and discovery for komrade"

[features]
test-support = []

[dependencies]
exn.workspace = true
serde.workspace = true
serde_yaml.workspace = true
thiserror.workspace = true

[dev-dependencies]
tempfile.workspace = true
```

**Step 2: Create `komrade-agent/src/lib.rs`**

```rust
pub mod agent;
```

Empty module to start. We'll add re-exports as we build.

**Step 3: Add `serde_yaml` to workspace dependencies and `komrade-agent` to workspace members**

In root `Cargo.toml`, add to `[workspace.dependencies]`:

```toml
serde_yaml = "0.9"
```

Add `"komrade-agent"` to the `members` list.

Also add the workspace dep:

```toml
komrade-agent = { path = "komrade-agent" }
```

**Step 4: Verify it compiles**

Run: `cargo build -p komrade-agent`
Expected: success (empty crate)

**Step 5: Commit**

```
feat(agent): scaffold komrade-agent crate
```

---

### Task 2: Newtypes

**Files:**
- Create: `komrade-agent/src/agent.rs`

All newtypes follow the `SessionId` pattern: `Debug, Clone, PartialEq, Eq, Hash`, `Display`, `From<&str>`, `From<String>`, `AsRef<str>`, `as_str()`.

**Step 1: Write tests for newtypes**

At the bottom of `komrade-agent/src/agent.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_id_from_str() {
        let id = AgentId::from("architect");
        assert_eq!(id.as_str(), "architect");
    }

    #[test]
    fn agent_id_display() {
        let id = AgentId::from("architect");
        assert_eq!(id.to_string(), "architect");
    }

    #[test]
    fn agent_name_from_str() {
        let name = AgentName::from("Bob");
        assert_eq!(name.as_str(), "Bob");
    }

    #[test]
    fn emoji_from_str() {
        let emoji = Emoji::from("🏗️");
        assert_eq!(emoji.as_str(), "🏗️");
    }

    #[test]
    fn agent_id_equality() {
        let a = AgentId::from("architect");
        let b = AgentId::from("architect");
        let c = AgentId::from("reviewer");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
```

**Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-agent`
Expected: FAIL — types don't exist yet

**Step 3: Implement newtypes**

In `komrade-agent/src/agent.rs`, above the tests:

```rust
use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! newtype_string {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }

        impl From<String> for $name {
            fn from(s: String) -> Self {
                Self(s)
            }
        }

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                Self(s.to_string())
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
    };
}

newtype_string!(
    /// Unique identifier for an agent, derived from filename.
    AgentId
);
newtype_string!(
    /// Persona name of an agent.
    AgentName
);
newtype_string!(
    /// Emoji identifier.
    Emoji
);
newtype_string!(
    /// Human-readable role.
    AgentRole
);
newtype_string!(
    /// AI model identifier.
    AgentModel
);
newtype_string!(
    /// Tool allowlist entry.
    AgentTool
);
newtype_string!(
    /// User-defined tag for filtering.
    AgentTag
);
newtype_string!(
    /// System prompt content.
    AgentPrompt
);
```

**Step 4: Run tests to verify they pass**

Run: `cargo test -p komrade-agent`
Expected: PASS

**Step 5: Commit**

```
feat(agent): add newtypes for agent domain types
```

---

### Task 3: Agent and AgentIdentity structs

**Files:**
- Modify: `komrade-agent/src/agent.rs`

**Step 1: Write tests for Agent construction**

Add to the `tests` module:

```rust
#[test]
fn agent_identity_fields() {
    let identity = AgentIdentity {
        name: AgentName::from("Bob"),
        emoji: Emoji::from("🏗️"),
        role: AgentRole::from("Software Architect"),
    };
    assert_eq!(identity.name.as_str(), "Bob");
    assert_eq!(identity.emoji.as_str(), "🏗️");
    assert_eq!(identity.role.as_str(), "Software Architect");
}

#[test]
fn agent_construction() {
    let agent = Agent {
        id: AgentId::from("architect"),
        identity: AgentIdentity {
            name: AgentName::from("Bob"),
            emoji: Emoji::from("🏗️"),
            role: AgentRole::from("Software Architect"),
        },
        description: "Designs system architecture".to_string(),
        model: Some(AgentModel::from("opus")),
        tools: vec![AgentTool::from("Read"), AgentTool::from("Grep")],
        tags: vec![AgentTag::from("design"), AgentTag::from("review")],
        prompt: AgentPrompt::from("You are a senior software architect."),
    };
    assert_eq!(agent.id.as_str(), "architect");
    assert_eq!(agent.identity.name.as_str(), "Bob");
    assert_eq!(agent.description, "Designs system architecture");
    assert!(agent.model.is_some());
    assert_eq!(agent.tools.len(), 2);
    assert_eq!(agent.tags.len(), 2);
}

#[test]
fn agent_optional_fields_default_to_none_and_empty() {
    let agent = Agent {
        id: AgentId::from("minimal"),
        identity: AgentIdentity {
            name: AgentName::from("Eve"),
            emoji: Emoji::from("✨"),
            role: AgentRole::from("Assistant"),
        },
        description: String::new(),
        model: None,
        tools: vec![],
        tags: vec![],
        prompt: AgentPrompt::from("You help."),
    };
    assert!(agent.model.is_none());
    assert!(agent.tools.is_empty());
    assert!(agent.tags.is_empty());
}
```

**Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-agent`
Expected: FAIL — `Agent` and `AgentIdentity` don't exist

**Step 3: Implement structs**

Add to `komrade-agent/src/agent.rs`, after the newtype declarations:

```rust
/// The agent's persona identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentIdentity {
    pub name: AgentName,
    pub emoji: Emoji,
    pub role: AgentRole,
}

/// An agent definition loaded from a markdown file.
#[derive(Debug, Clone, PartialEq, Eq)]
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

**Step 4: Run tests to verify they pass**

Run: `cargo test -p komrade-agent`
Expected: PASS

**Step 5: Commit**

```
feat(agent): add Agent and AgentIdentity structs
```

---

### Task 4: Markdown parsing

**Files:**
- Create: `komrade-agent/src/parse.rs`
- Modify: `komrade-agent/src/lib.rs`

Parses a markdown file with YAML frontmatter into an `Agent`.
The file is split on `---` delimiters. Frontmatter is deserialized with `serde_yaml`.
The body after the second `---` becomes the `AgentPrompt`.
`AgentId` is passed in by the caller (derived from filename).

**Step 1: Write tests for parsing**

Create `komrade-agent/src/parse.rs`:

```rust
use crate::agent::*;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum AgentParseError {
    #[error("missing frontmatter delimiters")]
    MissingFrontmatter,

    #[error("invalid frontmatter YAML")]
    InvalidYaml(#[from] serde_yaml::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_full_agent() {
        let content = "\
---
identity:
  name: Bob
  emoji: \"🏗️\"
  role: Software Architect
description: Designs system architecture
model: opus
tags: [design, review]
tools: [Read, Grep]
---

You are a senior software architect.";

        let agent = parse_agent_markdown(AgentId::from("architect"), content).unwrap();
        assert_eq!(agent.id.as_str(), "architect");
        assert_eq!(agent.identity.name.as_str(), "Bob");
        assert_eq!(agent.identity.emoji.as_str(), "🏗️");
        assert_eq!(agent.identity.role.as_str(), "Software Architect");
        assert_eq!(agent.description, "Designs system architecture");
        assert_eq!(agent.model.unwrap().as_str(), "opus");
        assert_eq!(agent.tags.len(), 2);
        assert_eq!(agent.tools.len(), 2);
        assert_eq!(agent.prompt.as_str(), "You are a senior software architect.");
    }

    #[test]
    fn parse_minimal_agent() {
        let content = "\
---
identity:
  name: Eve
  emoji: \"✨\"
  role: Helper
---

Help the user.";

        let agent = parse_agent_markdown(AgentId::from("helper"), content).unwrap();
        assert_eq!(agent.id.as_str(), "helper");
        assert_eq!(agent.identity.name.as_str(), "Eve");
        assert!(agent.model.is_none());
        assert!(agent.tags.is_empty());
        assert!(agent.tools.is_empty());
        assert_eq!(agent.description, "");
        assert_eq!(agent.prompt.as_str(), "Help the user.");
    }

    #[test]
    fn parse_empty_body() {
        let content = "\
---
identity:
  name: Eve
  emoji: \"✨\"
  role: Helper
---
";
        let agent = parse_agent_markdown(AgentId::from("helper"), content).unwrap();
        assert_eq!(agent.prompt.as_str(), "");
    }

    #[test]
    fn parse_missing_frontmatter() {
        let content = "Just some text without frontmatter.";
        let result = parse_agent_markdown(AgentId::from("bad"), content);
        assert!(result.is_err());
    }

    #[test]
    fn parse_invalid_yaml() {
        let content = "\
---
identity: [[[invalid
---

Body.";
        let result = parse_agent_markdown(AgentId::from("bad"), content);
        assert!(result.is_err());
    }

    #[test]
    fn parse_body_preserves_whitespace() {
        let content = "\
---
identity:
  name: Bob
  emoji: \"🏗️\"
  role: Architect
---

Line one.

Line two.

  Indented line.";

        let agent = parse_agent_markdown(AgentId::from("architect"), content).unwrap();
        assert!(agent.prompt.as_str().contains("Line one."));
        assert!(agent.prompt.as_str().contains("  Indented line."));
    }
}
```

**Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-agent`
Expected: FAIL — `parse_agent_markdown` doesn't exist

**Step 3: Implement parsing**

Add to `komrade-agent/src/parse.rs`, above the tests:

```rust
use serde::Deserialize;

/// Intermediate struct for deserializing YAML frontmatter.
#[derive(Deserialize)]
struct AgentFrontmatter {
    identity: AgentIdentity,
    #[serde(default)]
    description: String,
    #[serde(default)]
    model: Option<AgentModel>,
    #[serde(default)]
    tools: Vec<AgentTool>,
    #[serde(default)]
    tags: Vec<AgentTag>,
}

/// Parse an agent markdown file into an `Agent`.
///
/// The `id` is provided by the caller (derived from the filename).
/// The file must have YAML frontmatter delimited by `---`.
/// The body after the second `---` becomes the prompt.
pub fn parse_agent_markdown(id: AgentId, content: &str) -> Result<Agent, AgentParseError> {
    let (frontmatter_str, body) = split_frontmatter(content)?;
    let frontmatter: AgentFrontmatter = serde_yaml::from_str(frontmatter_str)?;

    Ok(Agent {
        id,
        identity: frontmatter.identity,
        description: frontmatter.description,
        model: frontmatter.model,
        tools: frontmatter.tools,
        tags: frontmatter.tags,
        prompt: AgentPrompt::from(body),
    })
}

/// Split content into frontmatter and body.
/// Expects the content to start with `---` and have a closing `---`.
fn split_frontmatter(content: &str) -> Result<(&str, &str), AgentParseError> {
    let content = content.strip_prefix("---").ok_or(AgentParseError::MissingFrontmatter)?;
    let (frontmatter, body) = content
        .split_once("---")
        .ok_or(AgentParseError::MissingFrontmatter)?;
    Ok((frontmatter.trim(), body.trim()))
}
```

Update `lib.rs` to add `pub mod parse;`.

**Step 4: Run tests to verify they pass**

Run: `cargo test -p komrade-agent`
Expected: PASS

**Step 5: Commit**

```
feat(agent): add markdown parsing with YAML frontmatter
```

---

### Task 5: AgentRegistry

**Files:**
- Create: `komrade-agent/src/registry.rs`
- Modify: `komrade-agent/src/lib.rs`

**Step 1: Write tests for registry**

Create `komrade-agent/src/registry.rs`:

```rust
use crate::agent::*;
use std::collections::HashMap;

#[cfg(test)]
mod tests {
    use super::*;

    fn make_agent(id: &str, tags: &[&str]) -> Agent {
        Agent {
            id: AgentId::from(id),
            identity: AgentIdentity {
                name: AgentName::from("Test"),
                emoji: Emoji::from("🤖"),
                role: AgentRole::from("Tester"),
            },
            description: String::new(),
            model: None,
            tools: vec![],
            tags: tags.iter().map(|t| AgentTag::from(*t)).collect(),
            prompt: AgentPrompt::from("test prompt"),
        }
    }

    #[test]
    fn register_and_get() {
        let mut registry = AgentRegistry::new();
        registry.register(make_agent("architect", &[]));
        assert!(registry.get(&AgentId::from("architect")).is_some());
        assert!(registry.get(&AgentId::from("unknown")).is_none());
    }

    #[test]
    fn register_overwrites_on_collision() {
        let mut registry = AgentRegistry::new();
        let first = Agent {
            description: "first".to_string(),
            ..make_agent("architect", &[])
        };
        let second = Agent {
            description: "second".to_string(),
            ..make_agent("architect", &[])
        };
        registry.register(first);
        registry.register(second);
        let agent = registry.get(&AgentId::from("architect")).unwrap();
        assert_eq!(agent.description, "second");
    }

    #[test]
    fn list_returns_all_agents() {
        let mut registry = AgentRegistry::new();
        registry.register(make_agent("a", &[]));
        registry.register(make_agent("b", &[]));
        registry.register(make_agent("c", &[]));
        assert_eq!(registry.list().len(), 3);
    }

    #[test]
    fn find_by_tag() {
        let mut registry = AgentRegistry::new();
        registry.register(make_agent("architect", &["design", "review"]));
        registry.register(make_agent("reviewer", &["review"]));
        registry.register(make_agent("coder", &["implement"]));

        let reviewers = registry.find_by_tag(&AgentTag::from("review"));
        assert_eq!(reviewers.len(), 2);

        let designers = registry.find_by_tag(&AgentTag::from("design"));
        assert_eq!(designers.len(), 1);

        let empty = registry.find_by_tag(&AgentTag::from("nonexistent"));
        assert!(empty.is_empty());
    }

    #[test]
    fn empty_registry() {
        let registry = AgentRegistry::new();
        assert!(registry.list().is_empty());
        assert!(registry.get(&AgentId::from("anything")).is_none());
    }
}
```

**Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-agent`
Expected: FAIL — `AgentRegistry` doesn't exist

**Step 3: Implement AgentRegistry**

Add to `komrade-agent/src/registry.rs`, above the tests:

```rust
/// In-memory store for agent definitions.
pub struct AgentRegistry {
    agents: HashMap<AgentId, Agent>,
}

impl AgentRegistry {
    pub fn new() -> Self {
        Self {
            agents: HashMap::new(),
        }
    }

    /// Register an agent. Overwrites any existing agent with the same id.
    pub fn register(&mut self, agent: Agent) {
        self.agents.insert(agent.id.clone(), agent);
    }

    /// Look up an agent by id.
    pub fn get(&self, id: &AgentId) -> Option<&Agent> {
        self.agents.get(id)
    }

    /// Return all registered agents.
    pub fn list(&self) -> Vec<&Agent> {
        self.agents.values().collect()
    }

    /// Return all agents that have the given tag.
    pub fn find_by_tag(&self, tag: &AgentTag) -> Vec<&Agent> {
        self.agents
            .values()
            .filter(|a| a.tags.contains(tag))
            .collect()
    }
}
```

Update `lib.rs` to add `pub mod registry;`.

**Step 4: Run tests to verify they pass**

Run: `cargo test -p komrade-agent`
Expected: PASS

**Step 5: Commit**

```
feat(agent): add AgentRegistry in-memory store
```

---

### Task 6: AgentLoader trait and FsAgentLoader

**Files:**
- Create: `komrade-agent/src/loader.rs`
- Create: `komrade-agent/src/fs.rs`
- Modify: `komrade-agent/src/lib.rs`

**Step 1: Define the AgentLoader trait**

Create `komrade-agent/src/loader.rs`:

```rust
use crate::registry::AgentRegistry;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum AgentLoadError {
    #[error("failed to read agent directory")]
    ReadDir(#[from] std::io::Error),

    #[error("failed to parse agent file '{path}'")]
    Parse {
        path: String,
        source: crate::parse::AgentParseError,
    },
}

/// Loads agent definitions from a source into a registry.
pub trait AgentLoader {
    fn load(&self, registry: &mut AgentRegistry) -> Result<(), AgentLoadError>;
}
```

Update `lib.rs` to add `pub mod loader;`.

**Step 2: Write tests for FsAgentLoader**

Create `komrade-agent/src/fs.rs`:

```rust
use crate::agent::*;
use crate::loader::{AgentLoadError, AgentLoader};
use crate::parse::parse_agent_markdown;
use crate::registry::AgentRegistry;
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use std::fs;

    fn write_agent_file(dir: &Path, filename: &str, content: &str) {
        fs::write(dir.join(filename), content).unwrap();
    }

    fn full_agent_content() -> &'static str {
        "\
---
identity:
  name: Bob
  emoji: \"🏗️\"
  role: Software Architect
description: Designs systems
model: opus
tags: [design]
---

You are an architect."
    }

    #[test]
    fn loads_agents_from_directory() {
        let dir = TempDir::new().unwrap();
        write_agent_file(dir.path(), "architect.md", full_agent_content());

        let loader = FsAgentLoader::new(dir.path());
        let mut registry = AgentRegistry::new();
        loader.load(&mut registry).unwrap();

        let agent = registry.get(&AgentId::from("architect")).unwrap();
        assert_eq!(agent.identity.name.as_str(), "Bob");
    }

    #[test]
    fn derives_id_from_filename_stem() {
        let dir = TempDir::new().unwrap();
        write_agent_file(dir.path(), "my-reviewer.md", full_agent_content());

        let loader = FsAgentLoader::new(dir.path());
        let mut registry = AgentRegistry::new();
        loader.load(&mut registry).unwrap();

        assert!(registry.get(&AgentId::from("my-reviewer")).is_some());
    }

    #[test]
    fn skips_non_md_files() {
        let dir = TempDir::new().unwrap();
        write_agent_file(dir.path(), "notes.txt", "not an agent");
        write_agent_file(dir.path(), "architect.md", full_agent_content());

        let loader = FsAgentLoader::new(dir.path());
        let mut registry = AgentRegistry::new();
        loader.load(&mut registry).unwrap();

        assert_eq!(registry.list().len(), 1);
    }

    #[test]
    fn empty_directory() {
        let dir = TempDir::new().unwrap();
        let loader = FsAgentLoader::new(dir.path());
        let mut registry = AgentRegistry::new();
        loader.load(&mut registry).unwrap();
        assert!(registry.list().is_empty());
    }

    #[test]
    fn nonexistent_directory_returns_error() {
        let loader = FsAgentLoader::new(Path::new("/nonexistent/path"));
        let mut registry = AgentRegistry::new();
        assert!(loader.load(&mut registry).is_err());
    }

    #[test]
    fn multiple_agents_loaded() {
        let dir = TempDir::new().unwrap();
        write_agent_file(dir.path(), "architect.md", full_agent_content());
        write_agent_file(
            dir.path(),
            "reviewer.md",
            "\
---
identity:
  name: Alice
  emoji: \"🔍\"
  role: Code Reviewer
---

You review code.",
        );

        let loader = FsAgentLoader::new(dir.path());
        let mut registry = AgentRegistry::new();
        loader.load(&mut registry).unwrap();

        assert_eq!(registry.list().len(), 2);
    }

    #[test]
    fn later_loader_overwrites_earlier() {
        let dir1 = TempDir::new().unwrap();
        let dir2 = TempDir::new().unwrap();
        write_agent_file(
            dir1.path(),
            "architect.md",
            "\
---
identity:
  name: Bob
  emoji: \"🏗️\"
  role: Architect
description: first
---

First.",
        );
        write_agent_file(
            dir2.path(),
            "architect.md",
            "\
---
identity:
  name: Bob
  emoji: \"🏗️\"
  role: Architect
description: second
---

Second.",
        );

        let mut registry = AgentRegistry::new();
        FsAgentLoader::new(dir1.path()).load(&mut registry).unwrap();
        FsAgentLoader::new(dir2.path()).load(&mut registry).unwrap();

        let agent = registry.get(&AgentId::from("architect")).unwrap();
        assert_eq!(agent.description, "second");
    }

    #[test]
    fn invalid_agent_file_returns_parse_error() {
        let dir = TempDir::new().unwrap();
        write_agent_file(dir.path(), "bad.md", "no frontmatter here");

        let loader = FsAgentLoader::new(dir.path());
        let mut registry = AgentRegistry::new();
        let result = loader.load(&mut registry);
        assert!(result.is_err());
    }
}
```

**Step 3: Run tests to verify they fail**

Run: `cargo test -p komrade-agent`
Expected: FAIL — `FsAgentLoader` doesn't exist

**Step 4: Implement FsAgentLoader**

Add to `komrade-agent/src/fs.rs`, above the tests:

```rust
/// Loads agents from markdown files in a directory.
pub struct FsAgentLoader {
    dir: PathBuf,
}

impl FsAgentLoader {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }
}

impl AgentLoader for FsAgentLoader {
    fn load(&self, registry: &mut AgentRegistry) -> Result<(), AgentLoadError> {
        let entries = std::fs::read_dir(&self.dir)?;
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "md") {
                let id = path
                    .file_stem()
                    .expect("file has extension so it has a stem")
                    .to_string_lossy();
                let content = std::fs::read_to_string(&path)?;
                let agent =
                    parse_agent_markdown(AgentId::from(id.as_ref()), &content).map_err(|e| {
                        AgentLoadError::Parse {
                            path: path.display().to_string(),
                            source: e,
                        }
                    })?;
                registry.register(agent);
            }
        }
        Ok(())
    }
}
```

Update `lib.rs` to add `pub mod fs;`.

**Step 5: Run tests to verify they pass**

Run: `cargo test -p komrade-agent`
Expected: PASS

**Step 6: Commit**

```
feat(agent): add AgentLoader trait and FsAgentLoader
```

---

### Task 7: Public API and re-exports

**Files:**
- Modify: `komrade-agent/src/lib.rs`

**Step 1: Set up re-exports in lib.rs**

```rust
pub mod agent;
pub mod fs;
pub mod loader;
pub mod parse;
pub mod registry;

pub use agent::{Agent, AgentId, AgentIdentity, AgentModel, AgentName, AgentPrompt, AgentRole, AgentTag, AgentTool, Emoji};
pub use fs::FsAgentLoader;
pub use loader::{AgentLoadError, AgentLoader};
pub use parse::{parse_agent_markdown, AgentParseError};
pub use registry::AgentRegistry;
```

**Step 2: Run full test suite and clippy**

Run: `cargo test -p komrade-agent && cargo clippy -p komrade-agent`
Expected: PASS, no warnings

**Step 3: Commit**

```
feat(agent): add public API re-exports
```

---

### Task 8: Final validation

**Step 1: Run workspace-wide checks**

Run: `cargo clippy && cargo test && cargo fmt --check`
Expected: all pass, no regressions

**Step 2: Commit any fixes if needed**
