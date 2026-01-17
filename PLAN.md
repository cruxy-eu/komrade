# Komrade - Implementation Plan

## Overview
A Rust CLI tool for managing git worktrees with smart branch naming, tmux integration, and later a Dioxus desktop overlay GUI.

## Tech Stack
- **Rust 1.92**, 2024 edition
- **clap** (derive) - CLI parsing
- **tokio** - async runtime
- **reqwest** - HTTP client (for later integrations)
- **gitoxide (gix) 0.49.0** - git operations behind trait facade
- **thiserror + tracing** - errors with context + logging
- **toml + serde** - config parsing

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
│       ├── worktree.rs     # worktree management
│       ├── tmux.rs         # tmux window creation
│       └── git/
│           ├── mod.rs      # Git trait facade
│           ├── gitoxide.rs # gix implementation
│           └── cli.rs      # fallback git CLI implementation
├── komrade-integrations/   # (Phase 2) GitHub, Linear APIs
└── komrade-gui/            # (Phase 3) Dioxus desktop overlay
```

## Config Precedence
1. CLI flags (highest)
2. Repo `.komrade.toml`
3. `~/.config/komrade/config.toml` (user defaults)

## Config Schema (draft)
```toml
# ~/.config/komrade/config.toml or .komrade.toml

[branch]
components = ["api", "operator", "console", "ui"]
default_type = "feat"

[tmux]
# Zellij-style layout config
on_create = ["cd {worktree_path}", "nvim ."]

[github]  # Phase 2
# token from env or keychain

[linear]  # Phase 2
# token config
```

## Branch Naming Logic
Input parsing order:
1. Detect issue reference (`#3`, `CYM-123`) → fetch metadata for type (Phase 2)
2. Parse keywords: `fixing`, `fix` → `fix/`, `adding`, `feat`, `feature` → `feat/`
3. Parse component if matches config list
4. Slugify remaining text

Examples:
- `start fixing api login-bug` → `fix/api/login-bug`
- `start adding console dark-mode` → `feat/console/dark-mode`
- `start foo-bar` → `feat/foo-bar` (default type, no component)

## Phase 1: MVP (This Implementation)

### First Step
Create `PLAN.md` in the repo root with this plan content.

### Scope
- [x] Create PLAN.md in repo
- [ ] Workspace setup with komrade-cli and komrade-core
- [ ] Config loading from both locations with merging
- [ ] Branch name parsing (type keywords, components, slugify)
- [ ] Git trait facade with gitoxide + CLI fallback
- [ ] Worktree creation in parent directory
- [ ] Tmux window creation with configurable commands
- [ ] Basic `komrade start <description>` command

### Commands
```bash
komrade start "fixing api login-bug"
# Creates worktree ../fix-api-login-bug
# Creates branch fix/api/login-bug
# Opens new tmux window named "fix/api/login-bug"
# Runs configured on_create commands
```

### Files to Create
1. `Cargo.toml` - workspace manifest
2. `komrade-cli/Cargo.toml` + `src/main.rs`
3. `komrade-core/Cargo.toml` + `src/lib.rs`
4. `komrade-core/src/config.rs`
5. `komrade-core/src/branch.rs`
6. `komrade-core/src/worktree.rs`
7. `komrade-core/src/tmux.rs`
8. `komrade-core/src/git/mod.rs`
9. `komrade-core/src/git/gitoxide.rs`
10. `komrade-core/src/git/cli.rs`

## Phase 2: Issue Integrations (Future)
- GitHub issues (`start #3`)
- Linear issues (`start CYM-123`)
- Auto-detect branch type from issue labels
- komrade-integrations crate

## Phase 3: Dioxus GUI (Future)
- Desktop overlay with grid of worktree status tiles
- Configurable status checks (like Taskfile conditions)
- Configurable colors, text, sounds
- Click to focus tmux window
- komrade-gui crate

## Verification
1. `cargo build` - ensure it compiles
2. `cargo test` - run unit tests
3. Manual test: run `komrade start fixing api test-feature` from a git repo
4. Verify worktree created in parent directory
5. Verify tmux window opened with correct name
6. Verify branch name follows expected format
