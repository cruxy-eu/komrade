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
- **ulid** - session IDs (lowercase, e.g., `01aryz6s41tsp7tt7k0k5ks1ks`)

## Project Structure
```
komrade/
├── Cargo.toml              # workspace manifest
├── .komrade.toml.example   # example repo config
├── komrade-cli/            # CLI binary
│   ├── Cargo.toml
│   └── src/
│       └── main.rs
├── komrade-core/           # core logic
│   ├── Cargo.toml
│   └── src/
│       ├── lib.rs
│       ├── config.rs       # config loading & merging
│       ├── branch.rs       # branch name parsing & generation
│       ├── session/        # session management
│       │   ├── mod.rs      # SessionManager
│       │   ├── registry.rs # central registry (~/.local/share/komrade/)
│       │   └── matcher.rs  # fuzzy session matching
│       ├── worktree/       # worktree operations
│       │   ├── mod.rs      # worktree creation
│       │   └── origin.rs   # .komrade.local.toml
│       └── git/
│           ├── mod.rs      # Git trait facade
│           ├── gitoxide.rs # gix implementation
│           ├── cli.rs      # fallback git CLI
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

### `komrade open [session]`
Opens/focuses tmux window for a session.

```bash
komrade open           # current directory
komrade open stupid    # match by prompt word
komrade open a1b2      # match by short ID
```

Behavior:
- Creates tmux window if session exists but no window
- Focuses existing tmux window
- On first create: cd into session directory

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
- **Long ID**: ULID stored in `.komrade.local.toml` (e.g., `01aryz6s41tsp7tt7k0k5ks1ks`)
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
- [ ] `komrade rm` command
- [ ] `komrade open` command
- [ ] `--open`/`--no-open` flags for start
- [ ] Make branch type prefix in dir/window name configurable (e.g., only add `fix-` for bugfix branches, skip prefix for feat/chore/etc)

## Phase 1.6: Architecture Refactoring

### Problem
1. `SessionManager` is really a `WorktreeManager` - takes GitBackend, creates worktrees
2. Session creation and Registry registration are split - caller must remember to register
3. Business logic in `main.rs::start_worktree()` should be in a command module

### Target Architecture
```
CLI (commands/start.rs) - thin adapter
         │
         ▼
StartSession (application service)
   - Orchestrates the full "start" use case
   - Coordinates WorktreeManager + SessionService
         │
    ┌────┴────┐
    ▼         ▼
WorktreeManager    SessionService
(worktree domain)  (session domain)
- Takes GitBackend - Owns Registry
- Creates worktree  - Creates Session
- Copies files      - Returns Session
- Returns path only
```

### New Files
- `komrade-core/src/session/service.rs` - `SessionService`
- `komrade-core/src/application/mod.rs` - Application services
- `komrade-core/src/application/start_session.rs` - `StartSession`
- `komrade-cli/src/commands/start.rs` - Thin CLI adapter

### Migration Steps
- [x] Create `SessionService` in session domain (owns Registry)
- [x] Rename `SessionManager` → `WorktreeManager`, return `WorktreeResult { path, branch }`
- [x] Create `StartSession` application service
- [x] Extract CLI to `commands/start.rs`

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
