# Status Checks Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Add a diff status check to `komrade list` and `komrade tree` showing per-session line diff stats (+N -N) with colored output.

**Architecture:** `StatusCheck` trait and core types live in `komrade-core/src/status/`. A new `komrade-check-git` crate implements the `diff` check using `GitBackend::status()`. The CLI runs checks by default, with `--skip-checks` to opt out.

**Tech Stack:** Rust, thiserror, exn, gix (via git CLI commands for status)

---

### Task 1: Core Status Types

**Files:**
- Create: `komrade-core/src/status/mod.rs`
- Create: `komrade-core/src/status/types.rs`
- Modify: `komrade-core/src/lib.rs:1-10`

**Step 1: Create `komrade-core/src/status/types.rs`**

```rust
use std::collections::HashMap;

/// Overall status of a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckStatus {
    Ok,
    Warning,
    Error,
}

/// Line-level diff statistics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitDiffStats {
    pub lines_added: u32,
    pub lines_removed: u32,
}

/// A typed value in check result data.
#[derive(Debug, Clone, PartialEq)]
pub enum StatusValue {
    Int(i64),
    Text(String),
    Bool(bool),
    DiffStats(GitDiffStats),
}

/// Result of running a single status check against a session.
#[derive(Debug, Clone)]
pub struct CheckResult {
    pub check_id: String,
    pub status: CheckStatus,
    pub data: HashMap<String, StatusValue>,
}
```

**Step 2: Create `komrade-core/src/status/mod.rs`**

```rust
mod types;

pub use types::{CheckResult, CheckStatus, GitDiffStats, StatusValue};
```

**Step 3: Export status module from `komrade-core/src/lib.rs`**

Add `pub mod status;` to the module list.

**Step 4: Verify it compiles**

Run: `cargo build -p komrade-core`
Expected: compiles with no errors

**Step 5: Commit**

```
feat(core): add status check types

CheckResult, CheckStatus, GitDiffStats, and StatusValue types
for the extensible status check system.
```

---

### Task 2: StatusCheck Trait and CheckRegistry

**Files:**
- Create: `komrade-core/src/status/check.rs`
- Modify: `komrade-core/src/status/mod.rs`

**Step 1: Write tests for `CheckRegistry` in `komrade-core/src/status/check.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;
    use std::collections::HashMap;

    struct FakeCheck {
        id: &'static str,
        name: &'static str,
    }

    impl StatusCheck for FakeCheck {
        fn id(&self) -> &str {
            self.id
        }

        fn name(&self) -> &str {
            self.name
        }

        fn check(&self, _session: &Session) -> Result<CheckResult, StatusCheckError> {
            Ok(CheckResult {
                check_id: self.id.to_string(),
                status: CheckStatus::Ok,
                data: HashMap::new(),
            })
        }
    }

    #[test]
    fn empty_registry_returns_no_results() {
        let registry = CheckRegistry::new();
        let session = Session::builder()
            .path("/tmp/test")
            .branch("main")
            .build();
        let results = registry.run_all(&session);
        assert!(results.is_empty());
    }

    #[test]
    fn registry_runs_all_registered_checks() {
        let mut registry = CheckRegistry::new();
        registry.register(FakeCheck {
            id: "check-a",
            name: "Check A",
        });
        registry.register(FakeCheck {
            id: "check-b",
            name: "Check B",
        });

        let session = Session::builder()
            .path("/tmp/test")
            .branch("main")
            .build();
        let results = registry.run_all(&session);

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].check_id, "check-a");
        assert_eq!(results[1].check_id, "check-b");
    }
}
```

**Step 2: Run tests to verify they fail**

Run: `cargo test -p komrade-core status::check`
Expected: FAIL — `StatusCheck`, `CheckRegistry`, `StatusCheckError` not defined

**Step 3: Implement `StatusCheck` trait and `CheckRegistry` in `komrade-core/src/status/check.rs`**

```rust
use crate::session::Session;
use crate::status::types::{CheckResult, CheckStatus};
use std::collections::HashMap;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum StatusCheckError {
    #[error("Check failed: {0}")]
    Failed(String),
}

/// A status check that can be run against a session.
pub trait StatusCheck: Send + Sync {
    /// Unique identifier for this check.
    fn id(&self) -> &str;

    /// Human-readable name.
    fn name(&self) -> &str;

    /// Run the check against a session.
    fn check(&self, session: &Session) -> Result<CheckResult, StatusCheckError>;
}

/// Registry of status checks.
pub struct CheckRegistry {
    checks: Vec<Box<dyn StatusCheck>>,
}

impl CheckRegistry {
    pub fn new() -> Self {
        Self { checks: Vec::new() }
    }

    pub fn register(&mut self, check: impl StatusCheck + 'static) {
        self.checks.push(Box::new(check));
    }

    /// Run all registered checks against a session.
    ///
    /// Checks that fail are included as error results rather than propagated.
    pub fn run_all(&self, session: &Session) -> Vec<CheckResult> {
        self.checks
            .iter()
            .map(|check| {
                check.check(session).unwrap_or_else(|e| CheckResult {
                    check_id: check.id().to_string(),
                    status: CheckStatus::Error,
                    data: {
                        let mut data = HashMap::new();
                        data.insert(
                            "error".to_string(),
                            crate::status::types::StatusValue::Text(e.to_string()),
                        );
                        data
                    },
                })
            })
            .collect()
    }
}
```

**Step 4: Update `komrade-core/src/status/mod.rs`**

```rust
mod check;
mod types;

pub use check::{CheckRegistry, StatusCheck, StatusCheckError};
pub use types::{CheckResult, CheckStatus, GitDiffStats, StatusValue};
```

**Step 5: Run tests to verify they pass**

Run: `cargo test -p komrade-core status::check`
Expected: PASS

**Step 6: Commit**

```
feat(core): add StatusCheck trait and CheckRegistry

Extensible check system: trait for implementing checks,
registry for collecting and running them against sessions.
```

---

### Task 3: Add `status()` to GitBackend

**Files:**
- Modify: `komrade-core/src/git/mod.rs:15-53`
- Modify: `komrade-core/src/git/command.rs`
- Modify: `komrade-core/src/git/gitoxide.rs:68-197`
- Modify: `komrade-core/src/git/mock.rs`

**Step 1: Add `GitStatus` struct and `status()` to `GitBackend` trait in `komrade-core/src/git/mod.rs`**

Add the struct after `GitError`:

```rust
/// Aggregated git status for a working directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStatus {
    pub uncommitted: u32,
    pub unpushed: u32,
    pub lines_added: u32,
    pub lines_removed: u32,
}
```

Add to `GitBackend` trait:

```rust
fn status(&self, path: &Path) -> Result<GitStatus, GitError>;
```

Add to both blanket impls (`Box<dyn GitBackend>` and `&T`):

```rust
fn status(&self, path: &Path) -> Result<GitStatus, GitError> {
    (**self).status(path)
}
```

**Step 2: Add `status` command function in `komrade-core/src/git/command.rs`**

```rust
/// Gather aggregated git status for a working directory.
pub fn status(path: &Path) -> Result<super::GitStatus, GitError> {
    // Uncommitted: count lines from git status --porcelain
    let porcelain = run_git_at(path, &["status", "--porcelain"])?;
    let uncommitted = porcelain.lines().filter(|l| !l.is_empty()).count() as u32;

    // Unpushed: count commits ahead of upstream
    let unpushed = if run_git_at(path, &["rev-parse", "--abbrev-ref", "@{u}"]).is_ok() {
        let log = run_git_at(path, &["log", "@{u}..", "--oneline"])?;
        log.lines().filter(|l| !l.is_empty()).count() as u32
    } else {
        0
    };

    // Diff stats: lines added/removed vs default branch merge-base
    let (lines_added, lines_removed) =
        if let Ok(upstream) = run_git_at(path, &["rev-parse", "--abbrev-ref", "@{u}"]) {
            match run_git_at(path, &["diff", "--numstat", &upstream]) {
                Ok(numstat) => parse_numstat(&numstat),
                Err(_) => (0, 0),
            }
        } else {
            (0, 0)
        };

    Ok(super::GitStatus {
        uncommitted,
        unpushed,
        lines_added,
        lines_removed,
    })
}

/// Parse `git diff --numstat` output into (added, removed) totals.
fn parse_numstat(output: &str) -> (u32, u32) {
    let mut added = 0u32;
    let mut removed = 0u32;
    for line in output.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 2 {
            // Binary files show "-" instead of numbers
            if let Ok(a) = parts[0].parse::<u32>() {
                added += a;
            }
            if let Ok(r) = parts[1].parse::<u32>() {
                removed += r;
            }
        }
    }
    (added, removed)
}
```

**Step 3: Implement `status()` on `GitoxideBackend` in `komrade-core/src/git/gitoxide.rs`**

Add inside `impl GitBackend for GitoxideBackend`:

```rust
fn status(&self, path: &Path) -> Result<GitStatus, GitError> {
    command::status(path)
}
```

Add `use super::GitStatus;` to the imports (or use the full path).

**Step 4: Implement `status()` on `MockGitBackend` in `komrade-core/src/git/mock.rs`**

Add a field to `MockGitBackend`:

```rust
status_map: RefCell<HashMap<PathBuf, GitStatus>>,
```

Initialize in `new()`:

```rust
status_map: RefCell::new(HashMap::new()),
```

Add a builder method:

```rust
pub fn with_status(self, path: impl Into<PathBuf>, status: GitStatus) -> Self {
    self.status_map.borrow_mut().insert(path.into(), status);
    self
}
```

Implement the trait method:

```rust
fn status(&self, path: &Path) -> Result<GitStatus, GitError> {
    Ok(self.status_map.borrow().get(path).cloned().unwrap_or(GitStatus {
        uncommitted: 0,
        unpushed: 0,
        lines_added: 0,
        lines_removed: 0,
    }))
}
```

**Step 5: Add unit test for `parse_numstat` in `komrade-core/src/git/command.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_numstat_counts_lines() {
        let input = "10\t5\tsrc/main.rs\n3\t0\tsrc/lib.rs";
        assert_eq!(parse_numstat(input), (13, 5));
    }

    #[test]
    fn parse_numstat_skips_binary_files() {
        let input = "-\t-\timage.png\n10\t2\tsrc/main.rs";
        assert_eq!(parse_numstat(input), (10, 2));
    }

    #[test]
    fn parse_numstat_empty_input() {
        assert_eq!(parse_numstat(""), (0, 0));
    }
}
```

**Step 6: Run tests**

Run: `cargo test -p komrade-core`
Expected: PASS (new tests pass, existing tests still pass with the new trait method)

**Step 7: Commit**

```
feat(git): add GitBackend::status() for aggregated git state

Returns uncommitted count, unpushed count, and line diff stats
in a single call. Implemented on GitoxideBackend (via git CLI)
and MockGitBackend.
```

---

### Task 4: komrade-check-git Crate

**Files:**
- Create: `komrade-check-git/Cargo.toml`
- Create: `komrade-check-git/src/lib.rs`
- Modify: `Cargo.toml:2` (workspace members)
- Modify: `Cargo.toml:28` (workspace dependencies)

**Step 1: Create `komrade-check-git/Cargo.toml`**

```toml
[package]
name = "komrade-check-git"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
rust-version.workspace = true
description = "Git status checks for komrade"

[dependencies]
komrade-core.workspace = true
thiserror.workspace = true

[dev-dependencies]
tempfile.workspace = true
```

**Step 2: Write tests in `komrade-check-git/src/lib.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use komrade_core::git::{GitStatus, MockGitBackend};
    use komrade_core::session::Session;
    use std::path::PathBuf;

    #[test]
    fn diff_check_returns_diff_stats() {
        let path = PathBuf::from("/tmp/test-worktree");
        let git = MockGitBackend::new(PathBuf::from("/tmp/repo")).with_status(
            &path,
            GitStatus {
                uncommitted: 0,
                unpushed: 0,
                lines_added: 45,
                lines_removed: 12,
            },
        );
        let check = DiffCheck::new(git);
        let session = Session::builder()
            .path(&path)
            .branch("feat/thing")
            .build();

        let result = check.check(&session).unwrap();

        assert_eq!(result.check_id, "diff");
        assert_eq!(
            result.data.get("diff"),
            Some(&StatusValue::DiffStats(GitDiffStats {
                lines_added: 45,
                lines_removed: 12,
            }))
        );
    }

    #[test]
    fn diff_check_with_no_changes() {
        let path = PathBuf::from("/tmp/test-worktree");
        let git = MockGitBackend::new(PathBuf::from("/tmp/repo"));
        let check = DiffCheck::new(git);
        let session = Session::builder()
            .path(&path)
            .branch("feat/thing")
            .build();

        let result = check.check(&session).unwrap();

        assert_eq!(
            result.data.get("diff"),
            Some(&StatusValue::DiffStats(GitDiffStats {
                lines_added: 0,
                lines_removed: 0,
            }))
        );
    }
}
```

**Step 3: Run tests to verify they fail**

Run: `cargo test -p komrade-check-git`
Expected: FAIL — `DiffCheck` not defined

**Step 4: Implement `DiffCheck` in `komrade-check-git/src/lib.rs`**

```rust
use std::collections::HashMap;

use komrade_core::git::GitBackend;
use komrade_core::session::Session;
use komrade_core::status::{
    CheckResult, CheckStatus, GitDiffStats, StatusCheck, StatusCheckError, StatusValue,
};

/// Git diff status check.
///
/// Reports line-level diff statistics for a session's worktree.
pub struct DiffCheck<G: GitBackend> {
    git: G,
}

impl<G: GitBackend> DiffCheck<G> {
    pub fn new(git: G) -> Self {
        Self { git }
    }
}

impl<G: GitBackend + Send + Sync> StatusCheck for DiffCheck<G> {
    fn id(&self) -> &str {
        "diff"
    }

    fn name(&self) -> &str {
        "Diff"
    }

    fn check(&self, session: &Session) -> Result<CheckResult, StatusCheckError> {
        let status = self
            .git
            .status(&session.path)
            .map_err(|e| StatusCheckError::Failed(e.to_string()))?;

        let mut data = HashMap::new();
        data.insert(
            "diff".to_string(),
            StatusValue::DiffStats(GitDiffStats {
                lines_added: status.lines_added,
                lines_removed: status.lines_removed,
            }),
        );

        Ok(CheckResult {
            check_id: "diff".to_string(),
            status: CheckStatus::Ok,
            data,
        })
    }
}
```

**Step 5: Update workspace `Cargo.toml`**

Add `"komrade-check-git"` to `workspace.members`.
Add `komrade-check-git = { path = "komrade-check-git" }` to `workspace.dependencies`.

**Step 6: Run tests to verify they pass**

Run: `cargo test -p komrade-check-git`
Expected: PASS

**Step 7: Commit**

```
feat: add komrade-check-git crate with DiffCheck

Implements StatusCheck trait to report line diff stats
(+added -removed) for a session's worktree path.
```

---

### Task 5: CLI Integration — list command

**Files:**
- Modify: `komrade-cli/Cargo.toml`
- Modify: `komrade-cli/src/cmd/list.rs`

**Step 1: Add `komrade-check-git` dependency to `komrade-cli/Cargo.toml`**

```toml
komrade-check-git.workspace = true
```

**Step 2: Update `ListArgs` in `komrade-cli/src/cmd/list.rs`**

Add `--skip-checks` flag:

```rust
#[derive(Args)]
pub struct ListArgs {
    /// Skip running status checks
    #[arg(long)]
    pub skip_checks: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}
```

**Step 3: Update `list` function to run checks and display GIT column**

```rust
use komrade_core::status::{CheckRegistry, GitDiffStats, StatusValue};
use komrade_check_git::DiffCheck;

pub fn list(args: ListArgs) -> Result<(), CmdError> {
    let client = args.client().or_raise(|| CmdError::failed("Failed to create client"))?;
    let sessions = client
        .list_sessions(ListSessionsOpts::default())
        .or_raise(|| CmdError::failed("Failed to list sessions"))?;

    if sessions.is_empty() {
        println!("No sessions found");
        return Ok(());
    }

    // Build check registry if checks enabled
    let registry = if !args.skip_checks {
        if let Ok(git) = client.git() {
            let mut reg = CheckRegistry::new();
            reg.register(DiffCheck::new(git));
            Some(reg)
        } else {
            None
        }
    } else {
        None
    };

    let mut table = Table::new().headers(vec!["ID", "PATH", "BRANCH", "STATUS", "GIT", "PROMPT"]);
    for session in sessions {
        let status = if session.is_stale() { "stale" } else { "ok" };

        let git_col = if !session.is_stale() {
            if let Some(ref reg) = registry {
                let results = reg.run_all(&session);
                format_diff_stats(&results)
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        table = table.row(vec![
            session.short_id().to_string(),
            session.short_path(),
            session.branch.clone(),
            status.to_string(),
            git_col,
            format!("\"{}\"", session.prompt),
        ]);
    }
    table.print();

    Ok(())
}

/// Extract diff stats from check results and format as "+N -N".
fn format_diff_stats(results: &[komrade_core::status::CheckResult]) -> String {
    for result in results {
        if let Some(StatusValue::DiffStats(diff)) = result.data.get("diff") {
            if diff.lines_added == 0 && diff.lines_removed == 0 {
                return String::new();
            }
            return format!(
                "\x1b[32m+{}\x1b[0m \x1b[31m-{}\x1b[0m",
                diff.lines_added, diff.lines_removed
            );
        }
    }
    String::new()
}
```

Note: The `client.git()` call requires exposing git access from `Client`.
Add a method to `Client` in `komrade-core/src/client/mod.rs`:

```rust
impl<C: Context> Client<C> {
    /// Access the git backend, if available.
    pub fn git(&self) -> Result<&C::Git, GitUnavailable> {
        self.context.git()
    }
}
```

**Step 4: Verify it compiles and runs**

Run: `cargo build -p komrade-cli`
Expected: compiles

**Step 5: Commit**

```
feat(cli): show git diff stats in list command

Runs diff check by default, showing +N -N with green/red ANSI
colors. Use --skip-checks to disable.
```

---

### Task 6: CLI Integration — tree command

**Files:**
- Modify: `komrade-cli/src/cmd/tree.rs`

**Step 1: Update `TreeArgs` with `--skip-checks`**

```rust
#[derive(Args)]
pub struct TreeArgs {
    /// Skip running status checks
    #[arg(long)]
    pub skip_checks: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}
```

**Step 2: Update `tree` function to build check registry**

The tree command currently uses `Registry` directly instead of `Client`.
It needs access to git for checks.
Build a `CheckRegistry` similarly to list, but using `GitoxideBackend::open()` directly since tree doesn't go through `Client`.

Alternatively, refactor tree to use `Client` (preferred, matches list pattern).
Check `tree.rs` — it currently constructs `Registry::new()` directly.
Update it to use `args.client()` like the list command does.

```rust
use komrade_core::status::{CheckRegistry, GitDiffStats, StatusValue};
use komrade_check_git::DiffCheck;

pub fn tree(args: TreeArgs) -> Result<(), CmdError> {
    let client = args.client().or_raise(|| CmdError::failed("Failed to create client"))?;
    let sessions = client
        .list_sessions(ListSessionsOpts::default())
        .or_raise(|| CmdError::failed("Failed to list sessions"))?;

    // Build session tree from sessions
    let registry = Registry::new().or_raise(|| CmdError::failed("Failed to construct registry"))?;
    let tree = registry
        .tree()
        .or_raise(|| CmdError::failed("Failed to get tree"))?;

    if tree.is_empty() {
        println!("No sessions found");
        return Ok(());
    }

    // Build check registry if checks enabled
    let checks = if !args.skip_checks {
        if let Ok(git) = client.git() {
            let mut reg = CheckRegistry::new();
            reg.register(DiffCheck::new(git));
            Some(reg)
        } else {
            None
        }
    } else {
        None
    };

    // Separate orphans from true roots
    let (orphans, roots): (Vec<_>, Vec<_>) =
        tree.roots.iter().partition(|n| n.session.parent.is_some());

    if !roots.is_empty() {
        print_nodes(&roots, "", false, checks.as_ref());
    }

    if !orphans.is_empty() {
        if !roots.is_empty() {
            println!();
        }
        println!("(orphans)");
        print_nodes(&orphans, "", true, checks.as_ref());
    }

    Ok(())
}
```

**Step 3: Update `print_nodes` to accept and use checks**

```rust
fn print_nodes(
    nodes: &[&SessionNode],
    prefix: &str,
    is_orphan: bool,
    checks: Option<&CheckRegistry>,
) {
    for (i, node) in nodes.iter().enumerate() {
        let is_last = i == nodes.len() - 1;
        let connector = if is_last { "└── " } else { "├── " };

        let path = node.session.short_path();
        let branch_info = format!("({})", node.session.branch);
        let orphan_info = if is_orphan {
            node.session
                .parent
                .as_ref()
                .map(|p| format!(" (parent: {})", &p.as_str()[..8.min(p.as_str().len())]))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let stale_indicator = if !node.session.path.exists() {
            " [stale]"
        } else {
            ""
        };

        // Run checks for non-stale sessions
        let diff_info = if node.session.path.exists() {
            if let Some(reg) = checks {
                let results = reg.run_all(&node.session);
                let formatted = format_diff_inline(&results);
                if formatted.is_empty() {
                    String::new()
                } else {
                    format!(" {}", formatted)
                }
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        println!(
            "{}{}{}{} {}{}{}",
            prefix, connector, path, stale_indicator, branch_info, orphan_info, diff_info
        );

        if !node.children.is_empty() {
            let child_prefix = if is_last {
                format!("{}    ", prefix)
            } else {
                format!("{}│   ", prefix)
            };
            let children_refs: Vec<_> = node.children.iter().collect();
            print_nodes(&children_refs, &child_prefix, false, checks);
        }
    }
}

/// Format diff stats for inline display in tree.
fn format_diff_inline(results: &[komrade_core::status::CheckResult]) -> String {
    for result in results {
        if let Some(StatusValue::DiffStats(diff)) = result.data.get("diff") {
            if diff.lines_added == 0 && diff.lines_removed == 0 {
                return String::new();
            }
            return format!(
                "\x1b[32m+{}\x1b[0m \x1b[31m-{}\x1b[0m",
                diff.lines_added, diff.lines_removed
            );
        }
    }
    String::new()
}
```

**Step 4: Verify it compiles**

Run: `cargo build -p komrade-cli`
Expected: compiles

**Step 5: Commit**

```
feat(cli): show git diff stats in tree command

Runs diff check by default, showing +N -N inline with
green/red ANSI colors. Use --skip-checks to disable.
```

---

### Task 7: Final Verification

**Step 1: Run full test suite**

Run: `cargo test`
Expected: all tests pass

**Step 2: Run clippy**

Run: `cargo clippy`
Expected: no warnings

**Step 3: Run fmt**

Run: `cargo fmt`
Expected: no changes needed

**Step 4: Manual smoke test**

Run: `cargo install --path komrade-cli && komrade list`
Expected: shows GIT column with diff stats for non-stale sessions

Run: `komrade list --skip-checks`
Expected: no GIT column data, faster execution

Run: `komrade tree`
Expected: shows diff stats inline after branch name

**Step 5: Commit any final fixes, then done**
