# Komrade - Implementation Plan

## Overview
A Rust CLI tool for managing git worktrees with smart branch naming, tmux integration, session tracking, and later a Dioxus desktop overlay GUI.

## Tech Stack
- **Rust 1.93**, 2024 edition
- **clap** (derive) - CLI parsing
- **tokio** - async runtime
- **reqwest** - HTTP client (for later integrations)
- **gitoxide (gix)** - git operations behind trait facade
- **thiserror + tracing** - errors with context + logging
- **toml + serde** - config parsing
- **dirs** - XDG directory paths
- **nanoid** - session IDs (random 21-char lowercase alphanumeric)

## Project Structure
```
komrade/
├── Cargo.toml                  # workspace manifest
├── SPEC.md                     # style guide
├── PLAN.md                     # this file
├── komrade-cli/                # CLI binary (thin adapter)
│   └── src/
│       ├── main.rs
│       ├── log.rs              # logging setup
│       ├── prompt.rs           # user prompts
│       ├── cmd/                # command handlers
│       │   ├── mod.rs
│       │   ├── global.rs       # global args
│       │   ├── config.rs
│       │   ├── init.rs
│       │   ├── start.rs
│       │   ├── open.rs
│       │   ├── list.rs
│       │   ├── tree.rs
│       │   ├── prune.rs
│       │   └── rm.rs
│       └── fmt/                # output formatting
│           ├── mod.rs
│           ├── list.rs
│           └── table.rs
├── komrade-core/               # core logic
│   ├── src/
│   │   ├── lib.rs
│   │   ├── prelude.rs          # common imports
│   │   ├── client/             # Client API for all operations
│   │   │   ├── mod.rs          # Client struct + Context trait
│   │   │   ├── start.rs        # start session operation
│   │   │   ├── open.rs         # open session operation
│   │   │   ├── list.rs         # list sessions operation
│   │   │   ├── remove.rs       # remove session operation
│   │   │   └── prune.rs        # prune stale sessions operation
│   │   ├── config.rs           # config schema
│   │   ├── config_resolver.rs  # config loading & merging
│   │   ├── branch.rs           # branch name parsing & generation
│   │   ├── window.rs           # Window trait for tmux abstraction
│   │   ├── session/            # session domain
│   │   │   ├── mod.rs          # Session struct
│   │   │   ├── id.rs           # session ID generation
│   │   │   ├── registry.rs     # central registry
│   │   │   ├── matcher.rs      # fuzzy matching
│   │   │   └── tree.rs         # tree visualization
│   │   ├── worktree/           # worktree domain
│   │   │   ├── mod.rs          # WorktreeManager
│   │   │   ├── worktree.rs     # worktree operations
│   │   │   ├── copy.rs         # file copying
│   │   │   └── pattern.rs      # glob patterns
│   │   └── git/                # git abstraction
│   │       ├── mod.rs          # GitBackend trait
│   │       ├── gitoxide.rs     # gix implementation
│   │       ├── command.rs      # git CLI fallback
│   │       └── mock.rs         # testing
│   └── tests/                  # integration tests
│       ├── common/mod.rs
│       ├── start_session.rs
│       ├── open_session.rs
│       ├── remove_session.rs
│       ├── prune_sessions.rs
│       ├── session_lifecycle.rs
│       └── session_registry.rs
├── komrade-tmux/               # tmux integration
│   └── src/
│       ├── lib.rs
│       ├── prelude.rs          # common imports
│       ├── config.rs           # tmux config
│       ├── client/             # tmux command client
│       │   ├── mod.rs
│       │   ├── raw.rs          # raw tmux command execution
│       │   └── cmd/            # individual tmux commands
│       └── window/             # window trait implementations
│           ├── mod.rs           # Window/Windows traits
│           ├── context.rs       # WindowContext
│           ├── mock.rs          # MockWindow/MockWindows for testing
│           ├── tmux_window.rs   # TmuxWindow implementation
│           └── tmux_windows.rs  # TmuxWindows implementation
├── komrade-tmux-layout/        # tmux layout parsing
│   └── src/
│       ├── lib.rs
│       ├── layout.rs           # layout types
│       └── parser.rs           # layout parser
├── komrade-check-git/          # (Phase 1.7) git status plugin
├── komrade-check-shell/        # (Phase 1.7) shell command plugin
├── komrade-check-claude/       # (Phase 1.7) Claude Code session tracking
├── komrade-integrations/       # (Phase 2) GitHub, Linear APIs
└── komrade-gui/                # (Phase 3) desktop overlay
```

## Commands

### `komrade start <description>`
Creates a new session (worktree + optional tmux).

```bash
komrade start "fix this stupid thing"
# Creates worktree at configured target
# Creates branch fix/stupid-thing
# Generates session ID, stores in .komrade.local.toml
# Registers in central registry
# Tmux: based on config + flags
```

Flags:
- `--open` - also open tmux window
- `--no-open` - don't open tmux (overrides config)
- `--branch <name>` - override branch name

### `komrade open <session>`
Opens/focuses tmux window for a session.

```bash
komrade open stupid    # match by prompt word
komrade open a1b2      # match by short ID
komrade open fix-bug   # match by dir name
```

Behavior:
- If tmux window exists for session path: switch to it
- If no window: create new tmux window at session path
- Fails if session is stale (worktree doesn't exist)

### `komrade list`
Lists all sessions.

```bash
komrade list
# a1b2c3  fix-bug      fix/stupid-thing   "fix this stupid thing"
# e5f6g7  new-feature  feat/login         "adding login page"
```

### `komrade tree`
Shows ALL sessions (multi-repo) as tree based on origin relationships.

```bash
komrade tree
# myproject/
# ├── 0.13/main (release/0.13)
# │   ├── fix-bug (from 0.13/main)
# │   └── hotfix (from 0.13/main)
# └── 0.14/main (release/0.14)
#     └── new-feature (from 0.14/main)
# other-repo/
# └── main
#     └── experiment (from main)
```

Behavior:
- Shows all sessions from `~/.local/share/komrade/sessions/`
- Groups by repo/project
- Tree structure based on `origin.worktree` relationships
- Current session context affects ordering (relevant first)

### `komrade prune`
Removes stale session entries whose worktrees no longer exist.

```bash
komrade prune           # Remove stale sessions
komrade prune --dry-run # Show what would be pruned without removing
```

Behavior:
- Lists all sessions with `include_stale: true`
- Filters for sessions where `path` doesn't exist
- Shows table of stale sessions (ID, DIR, BRANCH)
- With `--dry-run`: shows count and exits
- Without: removes stale session entries from registry

### `komrade rm <session>`
Removes a session.

```bash
komrade rm stupid      # match by prompt word
komrade rm fix-bug     # match by dir name
komrade rm a1b2        # match by short ID
```

Behavior:
- Matches session by: id prefix, dir name, branch, tmux window, prompt words
- If multiple matches: show disambiguation list
- Removes worktree (`git worktree remove`)
- Closes tmux window if exists
- Removes from registry
- Children: orphan them (origin points to nothing)

## Session Identification

Multiple ways to match a session:
- **Long ID**: ID stored in `.komrade.local.toml` (e.g., `01aryz6s41tsp7tt7k0k5ks1ks`)
- **Short ID**: prefix of long ID (like git/docker, e.g., `01ary`)
- **Directory name**: the worktree folder name
- **Tmux window name**: if tmux window exists
- **Branch name**: the git branch
- **Prompt words**: partial match on original description

Example: `komrade start fix this stupid thing` can be matched with:
- `stupid`, `thing`, `"this stupid"`

## Storage

### Central Registry
Location: `~/.local/share/komrade/sessions/` (via `dirs` crate)

```
~/.local/share/komrade/
└── sessions/
    ├── 01aryz6s41tsp7tt7k0k5ks1ks.toml
    └── 01aryz6s42abc8tt9k1k6ks2lt.toml
```

Session registry file:
```toml
id = "01aryz6s41tsp7tt7k0k5ks1ks"
path = "/home/tom/git/myproject/0.13/fix-bug"
branch = "fix/stupid-thing"
prompt = "fix this stupid thing"
created_at = "2026-01-18T10:30:00Z"
```

### Local Session File
Each session directory contains `.komrade.local.toml`:
```toml
id = "01aryz6s41tsp7tt7k0k5ks1ks"

[origin]
branch = "release/0.13"
worktree = "../main"
```

### Discovery
- Scan `~/.local/share/komrade/sessions/`
- Verify paths exist, remove stale entries
- ~10 sessions max, all ops done in memory

## Config

### Precedence
1. CLI flags (highest)
2. Repo `.komrade.toml`
3. Main repo `.komrade.toml` (if in worktree)
4. `~/.config/komrade/config.toml` (user defaults)

### Schema
```toml
[branch]
components = ["api", "operator", "console", "ui"]
default_type = "feat"
on_conflict = "suffix"  # error | suffix

[tmux]
auto_open = false  # --open/--no-open override
on_create = ["nvim ."]

# Layout with template variables
# Available: {{prompt}}, {{branch}}, {{dir}}
layout = """
layout {
    pane command="claude" {
        args "{{prompt}}"
    }
}
"""

[worktree]
repo = "./main"  # optional, for gitless dirs
default_target = "."

[[worktree.rules]]
pattern = "feat/*"
target = "."

[[worktree.rules]]
pattern = "release/*"
target = "./releases"
```

## Phase 1: MVP
- [x] Workspace setup
- [x] Config loading with merging
- [x] Branch name parsing
- [x] Git trait facade with gitoxide + CLI + mock
- [x] Worktree creation with configurable targets
- [x] Session origin tracking (.komrade.local.toml)
- [x] Tmux window creation
- [x] Basic `komrade start` command

## Phase 1.5: Session Management
- [x] Add `id` and `prompt` fields to session
- [x] Central registry module (`~/.local/share/komrade/sessions/`)
- [x] Session matching logic (fuzzy, partial)
- [x] `komrade list` command
- [x] `komrade tree` command
- [x] `komrade prune` command
- [x] `komrade rm` command
- [x] `komrade open` command
- [ ] `--open`/`--no-open` flags for start
- [ ] Make branch type prefix in dir/window name configurable (e.g., only add `fix-` for bugfix branches, skip prefix for feat/chore/etc)
- [x] Layout template variables (`{{prompt}}`, `{{branch}}`, `{{dir}}`) for passing session context to commands
- [x] Branch conflict handling (`on_conflict: error | suffix`)

## Phase 1.6: Architecture Refactoring

Done. See SPEC.md for style guide.

### Architecture
```
CLI (cmd/start.rs) - thin adapter
         │
         ▼
Client.start_session()
   - Loads config
   - Opens git repo
   - Creates worktree
   - Saves session to registry
         │
    ┌────┴────┐
    ▼         ▼
WorktreeManager    Registry
- Creates worktree  - Saves/loads sessions
- Copies files
```

### Key Decisions
- Use case as function, not struct (no unnecessary DI)
- No SessionService wrapper (use Registry directly)
- CLI provides context (cwd), core doesn't assume environment
- Extension traits for clean APIs (`sessions.find_matches(query)`)
- Domain methods over leaking internals (`session.is_stale()`)

### Completed
- [x] Rename `SessionManager` → `WorktreeManager`
- [x] Create `start_session` use case function
- [x] Thin CLI adapter in `commands/start.rs`
- [x] Remove unnecessary `SessionService` wrapper
- [x] Rename `application` → `usecase` module
- [x] Add `Session::is_stale()` method
- [x] Add `SessionMatch` trait for `sessions.find_matches(query)`

## Phase 1.7: Status Check System

An extensible status check system that tracks session health, Claude agent status, git changes, and custom checks. Uses a **plugin architecture** for extensibility.

**Initial Scope**: Core status system + CLI integration (list, tree commands)
**Future**: TUI grid, Tmux integration, desktop overlay

### Session States
| State | Description | Visual |
|-------|-------------|--------|
| `active` | Worktree exists, ready to use | Green |
| `working` | Claude agent currently running | Green + spinner |
| `replied` | Agent finished, awaiting review | Yellow |
| `stale` | Worktree path no longer exists | Dim gray |
| `dirty` | Has uncommitted changes | Orange |
| `ahead` | Has unpushed commits | Blue |

### Status Dimensions
```
Session     State              Git        Agent      Activity
fix/auth    ● active           +45 -12    🤖 working  3m ago
add/tests   ○ stale            -          -          2d ago
refactor    ● dirty            +120 -0    ✓ replied   5m ago
```

### Architecture

Status core lives in `komrade-core`, each check plugin is a separate crate:

```
komrade/
├── komrade-core/               # Core status system
│   └── src/status/
│       ├── mod.rs              # Module exports
│       ├── types.rs            # SessionState, StatusValue, CheckResult
│       ├── check.rs            # StatusCheck trait + CheckRegistry
│       ├── config.rs           # StatusConfig (TOML)
│       ├── runner.rs           # StatusRunner (orchestration)
│       └── output.rs           # StatusOutput trait + adapters
│
├── komrade-check-git/          # Git status plugin
│   └── src/
│       ├── lib.rs              # Plugin registration
│       ├── changes.rs          # Uncommitted + unpushed counts
│       └── stats.rs            # Line count diffs (+/-)
│
├── komrade-check-shell/        # Shell command plugin
│   └── src/
│       └── lib.rs              # Custom command checks
│
└── komrade-check-claude/       # Claude Code session tracking plugin
    └── src/
        └── lib.rs              # Claude session state, session IDs
```

Benefits:
- Independent versioning per plugin
- Optional dependencies (e.g., skip Claude tracking if not needed)
- Clean plugin API for third-party checks
- Plugins enabled via cargo features in `komrade-cli`

### Key Data Structures

```rust
pub struct SessionStatus {
    pub session_id: String,
    pub state: SessionState,
    pub git: GitStatus,
    pub agent: Option<AgentStatus>,
    pub checks: HashMap<String, CheckResult>,
    pub last_activity: DateTime<Utc>,
}

pub struct GitStatus {
    pub uncommitted: u32,
    pub unpushed: u32,
    pub lines_added: u32,
    pub lines_removed: u32,
}

pub struct AgentStatus {
    pub session_id: String,       // Claude session ID for --resume
    pub state: AgentState,        // idle, working, replied, error
    pub pid: Option<u32>,         // If currently running
    pub tool_calls: u32,          // Progress counter
    pub last_active: DateTime<Utc>,
}
```

### StatusCheck Trait
```rust
pub trait StatusCheck: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn check(&self, session: &Session) -> Result<CheckResult, StatusCheckError>;
    fn requires_worktree(&self) -> bool { true }
}
```

### StatusOutput Trait
```rust
pub trait StatusOutput {
    fn format_state(&self, state: &SessionState) -> String;
    fn format_git(&self, git: &GitStatus) -> String;
    fn format_agent(&self, agent: &Option<AgentStatus>) -> String;
    fn format_activity(&self, last: DateTime<Utc>) -> String;
    fn format_row(&self, status: &SessionStatus) -> Vec<String>;
}
```

### Plugin System

Checks are registered via a plugin-style registry pattern:

```rust
pub struct CheckRegistry {
    checks: HashMap<String, BoxedStatusCheck>,
}

impl CheckRegistry {
    pub fn register(&mut self, check: impl StatusCheck + 'static) { ... }
    pub fn from_config(config: &StatusConfig) -> Self { ... }
    pub fn run_all(&self, session: &Session) -> Vec<CheckResult> { ... }
}
```

### Custom Checks via Config
```toml
[[status.custom]]
id = "build"
name = "Build Check"
command = "cargo"
args = ["check", "--quiet"]
success_pattern = ""           # Optional regex for output parsing
failure_severity = "warning"   # info, warning, error
```

### Configuration
```toml
[status]
enabled = true

[status.git]
enabled = true
show_line_counts = true    # +45 -12 style

[status.agent]
enabled = true
track_sessions = true      # Store Claude session IDs

[status.cache]
enabled = true
ttl_seconds = 30

[[status.custom]]
id = "build"
name = "Build"
command = "cargo"
args = ["check", "--quiet"]
```

### Agent Session Tracking

Store Claude session info alongside komrade sessions:
```toml
# ~/.local/share/komrade/sessions/<id>.toml
[session]
id = "abc123"
path = "/path/to/worktree"
branch = "feat/thing"

[agent]
claude_session_id = "session-xyz"  # For --resume
state = "replied"                   # idle, working, replied, error
tool_calls = 42
last_active = "2024-01-20T10:30:00Z"
```

### Implementation Checklist

#### Sub-phase 1: Core Types & Traits
- [ ] Create `komrade-core/src/status/mod.rs` - module exports
- [ ] Create `komrade-core/src/status/types.rs` - SessionState, CheckResult, StatusValue
- [ ] Create `komrade-core/src/status/check.rs` - StatusCheck trait + CheckRegistry

#### Sub-phase 2: Configuration
- [ ] Create `komrade-core/src/status/config.rs` - StatusConfig, CustomCheckConfig
- [ ] Update `komrade-core/src/config.rs` - add `status: StatusConfig` field, update merge logic

#### Sub-phase 3: Runner & Output
- [ ] Create `komrade-core/src/status/runner.rs` - StatusRunner orchestration with caching
- [ ] Create `komrade-core/src/status/output.rs` - StatusOutput trait + CliTableOutput

#### Sub-phase 4: Git Check Plugin (`komrade-check-git`)
- [ ] Create `komrade-check-git/Cargo.toml` - depends on `komrade-core`
- [ ] Create `komrade-check-git/src/lib.rs` - plugin registration, re-exports
- [ ] Create `komrade-check-git/src/changes.rs` - uncommitted/unpushed counts
- [ ] Create `komrade-check-git/src/stats.rs` - line count diffs (+/-)

#### Sub-phase 5: Shell Check Plugin (`komrade-check-shell`)
- [ ] Create `komrade-check-shell/Cargo.toml` - depends on `komrade-core`
- [ ] Create `komrade-check-shell/src/lib.rs` - custom command checks from config

#### Sub-phase 6: Claude Check Plugin (`komrade-check-claude`)
- [ ] Create `komrade-check-claude/Cargo.toml` - depends on `komrade-core`
- [ ] Create `komrade-check-claude/src/lib.rs` - ClaudeStatus, session state tracking
- [ ] Update `komrade-core/src/session/mod.rs` - add optional ClaudeInfo to Session
- [ ] Update session serialization for Claude tracking

#### Sub-phase 7: CLI Integration
- [ ] Update `komrade-cli/Cargo.toml` - add plugin crates as optional features
- [ ] Update `komrade-cli/src/commands/list.rs` - use StatusRunner, show status columns
- [ ] Update `komrade-cli/src/commands/tree.rs` - show status indicators in tree view
- [ ] Add `komrade-cli/src/commands/status.rs` - dedicated `komrade status [session]` command
- [ ] Update `komrade-cli/src/commands/mod.rs` - add status command

### Files to Modify

| File | Change |
|------|--------|
| `Cargo.toml` | Add new plugin crates to workspace members |
| `komrade-core/src/lib.rs` | Export status module |
| `komrade-core/src/config.rs` | Add StatusConfig field, update merge logic |
| `komrade-core/src/session/mod.rs` | Add optional ClaudeInfo to Session struct |
| `komrade-cli/Cargo.toml` | Add plugin dependencies as features |
| `komrade-cli/src/commands/mod.rs` | Add status command |
| `komrade-cli/src/commands/list.rs` | Integrate StatusRunner for status columns |
| `komrade-cli/src/commands/tree.rs` | Show status indicators in tree |

### New Crates

| Crate | Purpose |
|-------|---------|
| `komrade-check-git` | Git status checks (uncommitted, unpushed, line diffs) |
| `komrade-check-shell` | Custom shell command checks |
| `komrade-check-claude` | Claude Code session tracking |

### New Files in `komrade-core`

| File | Purpose |
|------|---------|
| `komrade-core/src/status/mod.rs` | Module exports |
| `komrade-core/src/status/types.rs` | SessionState, CheckResult, StatusValue |
| `komrade-core/src/status/check.rs` | StatusCheck trait + CheckRegistry |
| `komrade-core/src/status/config.rs` | StatusConfig, CustomCheckConfig |
| `komrade-core/src/status/runner.rs` | StatusRunner with caching |
| `komrade-core/src/status/output.rs` | StatusOutput trait + CliTableOutput |

### New Files in CLI

| File | Purpose |
|------|---------|
| `komrade-cli/src/commands/status.rs` | Dedicated status command |

## Phase 2: Issue Integrations
- GitHub issues (`start #3`)
- Linear issues (`start CYM-123`)
- Auto-detect branch type from issue labels

## Phase 3: Desktop GUI

Desktop overlay with grid of session status tiles. Two framework options:

### Framework Options

| Framework | Pros | Cons |
|-----------|------|------|
| **gpui** (Zed's framework) | Fast, Rust-native, GPU-accelerated, excellent for grids | macOS-only currently, less documentation |
| **Dioxus** | Cross-platform, React-like, good docs | Heavier, web-oriented abstractions |

**Recommendation**: Start with gpui for macOS-first approach (matches Zed's architecture), consider Dioxus if cross-platform is critical.

### Features
- Desktop overlay with grid of session status tiles
- Integrates with Status Check System from Phase 1.7
- Click to focus tmux window
- Add EventBus for event-driven architecture (SessionCreated, SessionDeleted)
- Make tmux window creation event-driven (optional)

### Grid Overlay Concept
```
┌─────────────────────────────────┐
│  ■ ■ ■ ■ ■ ■ ■ ■               │
│  fix/auth  feat/ui  refactor   │
│  🟢        🟡       🟠         │
└─────────────────────────────────┘
```

### Color Scheme
- 🟢 Green: Active, clean
- 🟡 Yellow: Agent replied, needs review
- 🟠 Orange: Dirty (uncommitted changes)
- 🔴 Red: Error or stale
- 🔵 Blue: Ahead (unpushed commits)
- ⬜ Gray: Inactive/idle
- 🟣 Purple: Agent working (pulsing)

### Architecture (gpui)
```
komrade-gui/
├── Cargo.toml
├── src/
│   ├── main.rs           # Entry point, window setup
│   ├── app.rs            # App state, event loop
│   ├── grid.rs           # Grid view component
│   ├── cell.rs           # Individual session cell
│   └── theme.rs          # Colors, styling
```

## Verification
1. `cargo build` - compiles
2. `cargo test` - unit tests pass
3. Manual test: `komrade start fixing api test-feature`
4. Verify worktree created at configured target
5. Verify session registered in `~/.local/share/komrade/sessions/`
6. Verify `komrade list` shows session
7. Verify `komrade rm test` removes it
