# Status Checks Design

## Scope

First pass of the status check system.
Git diff stats only — no shell or Claude checks yet.
Separate `komrade-check-git` crate with the `StatusCheck` trait in `komrade-core`.

## Core Status Types (komrade-core/src/status/)

### types.rs

```rust
pub enum SessionState {
    Active,
    Dirty,
    Ahead,
    Stale,
}

pub enum CheckStatus {
    Ok,
    Warning,
    Error,
}

pub struct GitDiffStats {
    pub lines_added: u32,
    pub lines_removed: u32,
}

pub enum StatusValue {
    Int(i64),
    Text(String),
    Bool(bool),
    DiffStats(GitDiffStats),
}

pub struct CheckResult {
    pub check_id: String,
    pub status: CheckStatus,
    pub data: HashMap<String, StatusValue>,
}
```

### check.rs

```rust
pub trait StatusCheck: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn check(&self, session: &Session) -> Result<CheckResult, StatusCheckError>;
}

pub struct CheckRegistry {
    checks: Vec<Box<dyn StatusCheck>>,
}

impl CheckRegistry {
    pub fn new() -> Self;
    pub fn register(&mut self, check: impl StatusCheck + 'static);
    pub fn run_all(&self, session: &Session) -> Vec<CheckResult>;
}
```

## GitBackend Extension

Add a single method to the existing `GitBackend` trait:

```rust
pub struct GitStatus {
    pub uncommitted: u32,
    pub unpushed: u32,
    pub lines_added: u32,
    pub lines_removed: u32,
}

fn status(&self, path: &Path) -> Result<GitStatus, GitError>;
```

One call gathers all git state at once.
Implemented on `GitoxideBackend`, `MockGitBackend`, and the blanket impls.

## komrade-check-git Crate

New workspace member `komrade-check-git` depending on `komrade-core`.
Provides a `diff` check.

```rust
pub struct GitStatusCheck<G: GitBackend> {
    git: G,
}

impl<G: GitBackend> StatusCheck for GitStatusCheck<G> {
    fn id(&self) -> &str { "diff" }
    fn name(&self) -> &str { "Diff" }

    fn check(&self, session: &Session) -> Result<CheckResult, StatusCheckError> {
        let status = self.git.status(&session.path)?;
        let mut data = HashMap::new();
        data.insert("diff".into(), StatusValue::DiffStats(GitDiffStats {
            lines_added: status.lines_added,
            lines_removed: status.lines_removed,
        }));
        Ok(CheckResult {
            check_id: "diff".into(),
            status: CheckStatus::Ok,
            data,
        })
    }
}
```

## CLI Integration

### list command

Checks run by default.
`--skip-checks` disables them.

```
ID        PATH              BRANCH        STATUS  GIT         PROMPT
abc12345  ~/g/t/k/feature   feat/thing    ok      +45 -12     "add status checks"
def67890  ~/g/t/k/fix       fix/bug       stale                "fix login"
```

- Skip checks for stale sessions.
- `+45` in green, `-12` in red.
- Empty if no changes.

### tree command

Checks run by default.
`--skip-checks` disables them.

```
├── ~/g/t/k/feature (feat/thing) +45 -12
│   └── ~/g/t/k/sub (feat/sub) +3 -0
└── ~/g/t/k/fix [stale] (fix/bug)
```

### CLI flags

```
komrade list                    # runs all checks
komrade list --skip-checks      # no checks, fast
komrade tree                    # runs all checks
komrade tree --skip-checks      # no checks, fast
```

## Files

### New crate

| File | Purpose |
|------|---------|
| `komrade-check-git/Cargo.toml` | Crate manifest, depends on `komrade-core` |
| `komrade-check-git/src/lib.rs` | `GitStatusCheck` implementing `StatusCheck` |

### New files in komrade-core

| File | Purpose |
|------|---------|
| `komrade-core/src/status/mod.rs` | Module exports |
| `komrade-core/src/status/types.rs` | `SessionState`, `CheckResult`, `StatusValue`, `GitDiffStats`, `CheckStatus` |
| `komrade-core/src/status/check.rs` | `StatusCheck` trait, `CheckRegistry` |

### Modified files

| File | Change |
|------|--------|
| `Cargo.toml` | Add `komrade-check-git` to workspace members |
| `komrade-core/src/git/mod.rs` | Add `GitStatus` struct and `status()` to `GitBackend` trait |
| `komrade-core/src/git/gitoxide.rs` | Implement `status()` on `GitoxideBackend` |
| `komrade-core/src/git/mock.rs` | Implement `status()` on `MockGitBackend` |
| `komrade-core/src/lib.rs` | Export `status` module |
| `komrade-cli/Cargo.toml` | Add `komrade-check-git` dependency |
| `komrade-cli/src/cmd/list.rs` | Run checks, show GIT column with colored diff stats |
| `komrade-cli/src/cmd/tree.rs` | Run checks, show diff stats inline |
