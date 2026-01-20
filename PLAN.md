# Komrade - Implementation Plan

## Overview
A Rust CLI tool for managing git worktrees with smart branch naming, tmux integration, session tracking, and later a Dioxus desktop overlay GUI.

## Tech Stack
- **Rust 1.92**, 2024 edition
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
├── Cargo.toml              # workspace manifest
├── SPEC.md                 # style guide
├── PLAN.md                 # this file
├── komrade-cli/            # CLI binary (thin adapter)
│   └── src/
│       ├── main.rs
│       └── commands/       # command handlers
│           ├── start.rs
│           ├── open.rs
│           ├── list.rs
│           ├── rm.rs
│           └── ...
├── komrade-core/           # core logic
│   └── src/
│       ├── lib.rs
│       ├── config.rs       # config loading & merging
│       ├── branch.rs       # branch name parsing & generation
│       ├── usecase/        # use case functions
│       │   └── start_session.rs
│       ├── session/        # session domain
│       │   ├── mod.rs      # Session struct
│       │   ├── registry.rs # central registry
│       │   ├── matcher.rs  # SessionMatch trait
│       │   └── tree.rs     # tree visualization
│       ├── worktree/       # worktree domain
│       │   ├── mod.rs      # WorktreeManager
│       │   └── origin.rs   # .komrade.local.toml
│       └── git/            # git abstraction
│           ├── mod.rs      # GitBackend trait
│           ├── gitoxide.rs # gix implementation
│           └── mock.rs     # testing
├── komrade-tmux/           # tmux integration
├── komrade-integrations/   # (Phase 2) GitHub, Linear APIs
└── komrade-gui/            # (Phase 3) Dioxus desktop overlay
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

[tmux]
auto_open = false  # --open/--no-open override
on_create = ["nvim ."]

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

## Phase 1.6: Architecture Refactoring

Done. See SPEC.md for style guide.

### Architecture
```
CLI (commands/start.rs) - thin adapter
         │
         ▼
start_session() (use case function)
   - Loads config
   - Opens git repo
   - Creates worktree
   - Saves session to registry
   - Writes origin file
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

## Phase 2: Issue Integrations
- GitHub issues (`start #3`)
- Linear issues (`start CYM-123`)
- Auto-detect branch type from issue labels

## Phase 3: Dioxus GUI
- Desktop overlay with grid of session status tiles
- Configurable status checks
- Click to focus tmux window
- Add EventBus for event-driven architecture (SessionCreated, SessionDeleted)
- Make tmux window creation event-driven (optional)

## Verification
1. `cargo build` - compiles
2. `cargo test` - unit tests pass
3. Manual test: `komrade start fixing api test-feature`
4. Verify worktree created at configured target
5. Verify session registered in `~/.local/share/komrade/sessions/`
6. Verify `komrade list` shows session
7. Verify `komrade rm test` removes it
