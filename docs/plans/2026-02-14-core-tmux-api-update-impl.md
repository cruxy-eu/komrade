# Update komrade-core for new komrade-tmux API — Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Fix all 65 compilation errors in komrade-core by updating it to use the new komrade-tmux API (Windows/Window traits instead of old TmuxBackend).

**Architecture:** Drop `type Tmux` from core's `Context` trait. Rewrite `SessionWindows<W: Windows>` to wrap the new `Windows` trait. Client operations use `SessionWindows` for tmux window management. Exclude `client_old.rs` from compilation (kept as reference).

**Tech Stack:** Rust, komrade-tmux (Windows/Window traits, MockWindows/MockWindow), thiserror, exn

---

### Task 1: Exclude client_old.rs and fix lib.rs

**Files:**
- Modify: `komrade-core/src/lib.rs`

**Step 1: Comment out client_old module**

```rust
pub mod branch;
pub mod client;
// pub mod client_old; // kept as reference, will be deleted later
pub mod config;
pub mod config_resolver;
pub mod git;
pub mod prelude;
pub mod session;
pub mod window;
pub mod worktree;

pub use prelude::*;
```

**Step 2: Run cargo check to verify client_old errors are gone**

Run: `cargo check -p komrade-core 2>&1 | grep "error\[" | wc -l`
Expected: Fewer errors (client_old.rs errors eliminated)

**Step 3: Commit**

```bash
git add komrade-core/src/lib.rs
git commit -m "refactor: exclude client_old.rs from compilation"
```

---

### Task 2: Fix prelude.rs

**Files:**
- Modify: `komrade-core/src/prelude.rs`

**Step 1: Remove stale TmuxBackend export**

```rust
//! Convenience re-exports for common types.
//!
//! ```
//! use komrade_core::prelude::*;
//! ```

pub use exn::{Exn, Result, ResultExt, bail};

pub use crate::client::*;
pub use crate::config::Config;
pub use crate::session::{
    ListOpts, Registry, RegistryError, Session, SessionBuilder, SessionId, SessionMatch,
    SessionNode, SessionStore, SessionTree,
};
pub use crate::worktree::{CreateOptions, WorktreeError, WorktreeManager, WorktreeResult};

pub use crate::git::GitBackend;
```

Note: Do NOT re-export komrade_tmux types here. Files that need Windows/Window traits import them directly.

**Step 2: Commit**

```bash
git add komrade-core/src/prelude.rs
git commit -m "refactor: update prelude to export Windows/Window traits"
```

---

### Task 3: Rewrite window.rs — SessionWindows<W: Windows>

This is the core rewrite. `SessionWindows` wraps a `W: Windows` and provides session-aware operations.

**Files:**
- Modify: `komrade-core/src/window.rs`

**Step 1: Write tests first**

The tests use `MockWindows`/`MockWindow` from komrade-tmux. Key behaviors to test:
- `find_by_session` finds window by `@komrade_session` option
- `find_by_session` returns `None` when not found
- `create_for_session` creates window, sets `@komrade_session` option, sends `on_create` commands
- `find_or_create_for_session` returns existing if found, creates if not
- `get_name_source` uses prompt if non-empty, else dir_name, else short_id

**Step 2: Write the full file**

```rust
//! Session-aware tmux window management.

use crate::config::TmuxConfig;
use crate::session::Session;
use komrade_tmux::{TmuxError, Window, Windows};

/// Tmux window option key used to associate a tmux window with a komrade session.
pub const TMUX_SESSION_ID_KEY: &str = "@komrade_session";

/// Session-aware wrapper around tmux Windows.
///
/// Provides higher-level window operations:
/// - Finding windows by session ID
/// - Creating windows for sessions
/// - Generating unique window names
#[derive(Debug)]
pub struct SessionWindows<W: Windows> {
    windows: W,
    config: TmuxConfig,
}

impl<W: Windows> SessionWindows<W> {
    /// Create a new SessionWindows.
    pub fn new(windows: W, config: TmuxConfig) -> Self {
        Self { windows, config }
    }

    /// Find a tmux window associated with a session.
    ///
    /// Looks up the window by the `@komrade_session` option value.
    /// Returns `Ok(None)` if no window is found.
    pub fn find_by_session(&self, session_id: &str) -> Result<Option<W::Window>, TmuxError> {
        self.windows.find_by_option(TMUX_SESSION_ID_KEY, session_id)
    }

    /// Create a new tmux window for a session.
    ///
    /// The window name is derived from the session prompt or directory name.
    /// The session ID is stored in the `@komrade_session` window option.
    /// Configured `on_create` commands are executed.
    pub fn create_for_session(&self, session: &Session) -> Result<W::Window, TmuxError> {
        let name = self.get_name_source(session);
        let window = self.windows.create_new(&name, &session.path)?;

        // Store session ID in window option
        if let Err(e) = window.set_option(TMUX_SESSION_ID_KEY, session.id.as_str()) {
            tracing::debug!(
                session_id = %session.id,
                error = %e,
                "Failed to set tmux window option"
            );
        }

        // Execute configured on_create commands
        for cmd in &self.config.on_create {
            let expanded = cmd.replace("{worktree_path}", &session.path.display().to_string());
            if let Err(e) = window.send_keys(&expanded) {
                tracing::debug!(
                    session_id = %session.id,
                    command = %cmd,
                    error = %e,
                    "Failed to execute on_create command"
                );
            }
        }

        Ok(window)
    }

    /// Find or create a tmux window for a session.
    ///
    /// Returns `(window, created)` — `created` is true if a new window was made.
    pub fn find_or_create_for_session(
        &self,
        session: &Session,
    ) -> Result<(W::Window, bool), TmuxError> {
        if let Some(window) = self.find_by_session(session.id.as_str())? {
            Ok((window, false))
        } else {
            let window = self.create_for_session(session)?;
            Ok((window, true))
        }
    }

    /// Derive a window name from session prompt, directory name, or short ID.
    fn get_name_source(&self, session: &Session) -> String {
        if !session.prompt.is_empty() {
            session.prompt.clone()
        } else if let Some(dir) = session.dir_name() {
            dir.to_string()
        } else {
            session.short_id().to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Session, SessionId};
    use komrade_tmux::{MockCall, MockWindow, MockWindows, TmuxConfig, WindowId};
    use std::path::PathBuf;

    fn test_session() -> Session {
        Session {
            id: SessionId::from("test-session-id-12345"),
            path: PathBuf::from("/tmp/worktree"),
            branch: "feature/test".to_string(),
            prompt: "test prompt".to_string(),
            created_at: chrono::Utc::now(),
            source_path: None,
            parent: None,
        }
    }

    #[test]
    fn test_find_by_session_not_found() {
        let ws = MockWindows::new();
        let sw = SessionWindows::new(ws, TmuxConfig::default());
        let result = sw.find_by_session("nonexistent").unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_find_by_session_found() {
        let w = MockWindow::new(WindowId::new("@1").unwrap(), "dev")
            .with_option(TMUX_SESSION_ID_KEY, "session-123");
        let ws = MockWindows::new().with_window(w);
        let sw = SessionWindows::new(ws, TmuxConfig::default());

        let result = sw.find_by_session("session-123").unwrap();
        assert!(result.is_some());
        assert_eq!(result.unwrap().id().to_string(), "@1");
    }

    #[test]
    fn test_create_for_session_sets_option() {
        let ws = MockWindows::new();
        let sw = SessionWindows::new(ws, TmuxConfig::default());
        let session = test_session();

        let window = sw.create_for_session(&session).unwrap();
        // MockWindow.set_option records the call and stores the value
        let opt = window.get_option(TMUX_SESSION_ID_KEY).unwrap();
        assert_eq!(opt, Some(session.id.as_str().to_string()));
    }

    #[test]
    fn test_create_for_session_sends_on_create_commands() {
        let ws = MockWindows::new();
        let config = TmuxConfig {
            on_create: vec![
                "cd {worktree_path}".to_string(),
                "git status".to_string(),
            ],
            ..Default::default()
        };
        let sw = SessionWindows::new(ws, config);
        let session = test_session();

        let window = sw.create_for_session(&session).unwrap();
        let calls = window.calls();
        // set_option + 2 send_keys + get_option (from our assert above... skip that)
        // Just check that SendKeys calls are present
        let send_keys: Vec<_> = calls
            .iter()
            .filter_map(|c| match c {
                MockCall::SendKeys(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(send_keys.len(), 2);
        assert_eq!(send_keys[0], "cd /tmp/worktree");
        assert_eq!(send_keys[1], "git status");
    }

    #[test]
    fn test_find_or_create_creates_new() {
        let ws = MockWindows::new();
        let sw = SessionWindows::new(ws, TmuxConfig::default());
        let session = test_session();

        let (_, created) = sw.find_or_create_for_session(&session).unwrap();
        assert!(created);
    }

    #[test]
    fn test_find_or_create_finds_existing() {
        let session = test_session();
        let w = MockWindow::new(WindowId::new("@1").unwrap(), "dev")
            .with_option(TMUX_SESSION_ID_KEY, session.id.as_str());
        let ws = MockWindows::new().with_window(w);
        let sw = SessionWindows::new(ws, TmuxConfig::default());

        let (window, created) = sw.find_or_create_for_session(&session).unwrap();
        assert!(!created);
        assert_eq!(window.id().to_string(), "@1");
    }

    #[test]
    fn test_name_from_prompt() {
        let ws = MockWindows::new();
        let sw = SessionWindows::new(ws, TmuxConfig::default());
        let session = test_session();
        let window = sw.create_for_session(&session).unwrap();
        assert_eq!(window.name(), "test prompt");
    }

    #[test]
    fn test_name_from_dir_when_no_prompt() {
        let ws = MockWindows::new();
        let sw = SessionWindows::new(ws, TmuxConfig::default());
        let mut session = test_session();
        session.prompt = String::new();
        let window = sw.create_for_session(&session).unwrap();
        assert_eq!(window.name(), "worktree");
    }
}
```

**Step 3: Run tests**

Run: `cargo test -p komrade-core -- window`
Expected: All tests pass

**Step 4: Commit**

```bash
git add komrade-core/src/window.rs
git commit -m "refactor: rewrite SessionWindows to use Windows trait"
```

---

### Task 4: Rewrite client/mod.rs — Context trait and DefaultContext

**Files:**
- Modify: `komrade-core/src/client/mod.rs`

**Step 1: Rewrite the file**

Key changes:
- Remove `type Tmux` from `Context` trait
- Remove `fn tmux()` from `Context` trait
- Add `fn windows()` that returns `Option<&SessionWindows<W>>` — but this is tricky with generics. Instead, keep the Context simple and let the `KomradeClient` manage `SessionWindows` directly.
- Fix `DefaultContext` to not hold `Tmux` — it's no longer generic over tmux
- Fix field name `cfg` vs `config`
- Fix `Client` trait impl for `KomradeClient`
- Fix all return type issues

The Context trait provides: config, git, sessions, worktrees.
SessionWindows is constructed separately and passed to operations that need it.

```rust
use std::path::Path;

use crate::config::Config;
use crate::git::{GitBackend, GitoxideBackend};
use crate::prelude::*;
use crate::window::SessionWindows;

mod remove;
pub use remove::{RemoveSessionError, RemoveSessionOpts, RemoveSessionOutput};

mod prune;
pub use prune::{PruneSessionsError, PruneSessionsOpts, PruneSessionsOutput};

mod start;
pub use start::{StartSessionError, StartSessionOpts, StartSessionOutput};

mod open;
pub use open::{OpenSessionError, OpenSessionOpts, OpenSessionOutput};

mod list;
pub use list::{ListSessionsError, ListSessionsOpts, ListSessionsOutput};

use komrade_tmux::{TmuxContext, TmuxWindows, Windows};

/// Type alias for session confirmation callback.
type SessionConfirmFn = Box<dyn FnOnce(&Session) -> bool>;
/// Type alias for sessions list confirmation callback.
type SessionsConfirmFn = Box<dyn FnOnce(&[Session]) -> bool>;

#[derive(thiserror::Error, Debug)]
pub enum ClientError {
    #[error("Failed to load configuration")]
    ConfigFailed,
    #[error("Failed to open git repository")]
    GitFailed,
    #[error("Failed to initialize session store")]
    SessionStoreFailed,
}

/// Core context providing access to config, git, and sessions.
pub trait Context {
    type Git: GitBackend;
    type Sessions: SessionStore;

    fn config(&self) -> &Config;
    fn git(&self) -> Result<&Self::Git, GitUnavailable>;
    fn sessions(&self) -> &Self::Sessions;
}

#[derive(thiserror::Error, Debug)]
#[error("Git repository not available")]
pub struct GitUnavailable;
#[derive(thiserror::Error, Debug)]
#[error("tmux not available")]
pub struct TmuxUnavailable;
#[derive(thiserror::Error, Debug)]
#[error("sessions not available")]
pub struct SessionsUnavailable;
#[derive(thiserror::Error, Debug)]
#[error("worktrees not available")]
pub struct WorktreesUnavailable;

/// Default context using real implementations.
pub struct DefaultContext {
    config: Config,
    git: Option<GitoxideBackend>,
    sessions: Registry,
}

impl DefaultContext {
    pub fn new(config: Config) -> Result<Self, ClientError> {
        let git = GitoxideBackend::open(None, config.git.clone()).ok();
        let sessions = Registry::new().or_raise(|| ClientError::SessionStoreFailed)?;

        Ok(DefaultContext {
            config,
            git,
            sessions,
        })
    }
}

impl Context for DefaultContext {
    type Git = GitoxideBackend;
    type Sessions = Registry;

    fn config(&self) -> &Config {
        &self.config
    }

    fn git(&self) -> Result<&GitoxideBackend, GitUnavailable> {
        self.git.as_ref().ok_or(GitUnavailable)
    }

    fn sessions(&self) -> &Registry {
        &self.sessions
    }
}

/// The komrade client.
pub struct KomradeClient<C: Context, W: Windows> {
    context: C,
    windows: Option<SessionWindows<W>>,
}

impl KomradeClient<DefaultContext, TmuxWindows<TmuxContext>> {
    /// Create a client from config.
    pub fn from_config(config: Config) -> Result<Self, ClientError> {
        let tmux_config = config.tmux.clone();
        let context = DefaultContext::new(config)?;

        // Try to open tmux windows (will be None if not inside tmux)
        let windows = TmuxWindows::open()
            .ok()
            .map(|w| SessionWindows::new(w, tmux_config));

        Ok(KomradeClient { context, windows })
    }
}

impl<C: Context, W: Windows> KomradeClient<C, W> {
    /// Create a client with explicit context and windows.
    pub fn new(context: C, windows: Option<SessionWindows<W>>) -> Self {
        KomradeClient { context, windows }
    }

    pub fn start_session(
        &self,
        prompt: &str,
        opts: StartSessionOpts,
    ) -> Result<StartSessionOutput, StartSessionError> {
        start::start_session(&self.context, &self.windows, prompt, opts)
    }

    pub fn list_sessions(
        &self,
        opts: ListSessionsOpts,
    ) -> Result<Vec<Session>, ListSessionsError> {
        list::list_sessions(&self.context, opts)
    }

    pub fn open_session(
        &self,
        query: &str,
        opts: OpenSessionOpts,
    ) -> Result<OpenSessionOutput, OpenSessionError> {
        open::open_session(&self.context, &self.windows, query, opts)
    }

    pub fn prune_sessions(
        &self,
        opts: PruneSessionsOpts,
    ) -> Result<PruneSessionsOutput, PruneSessionsError> {
        prune::prune_sessions(&self.context, &self.windows, opts)
    }

    pub fn remove_session(
        &self,
        query: &str,
        opts: RemoveSessionOpts,
    ) -> Result<RemoveSessionOutput, RemoveSessionError> {
        remove::remove_session(&self.context, &self.windows, query, opts)
    }
}
```

Note: `TmuxWindows::open()` needs to be a constructor on `TmuxWindows<TmuxContext>` that creates a real tmux context and checks availability. If this doesn't exist yet, we'll add a convenience constructor. Check `TmuxWindows` for available constructors.

**Step 2: Run cargo check**

Run: `cargo check -p komrade-core 2>&1 | head -40`
Expected: client/mod.rs errors resolved; remaining errors in operation files

**Step 3: Commit**

```bash
git add komrade-core/src/client/mod.rs
git commit -m "refactor: rewrite client Context trait and KomradeClient"
```

---

### Task 5: Fix client/list.rs

**Files:**
- Modify: `komrade-core/src/client/list.rs`

**Step 1: Fix the file**

```rust
//! List sessions.
use crate::client::Context;
use crate::prelude::*;

/// Options for listing sessions.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ListSessionsOpts {
    pub include_stale: bool,
}

impl Default for ListSessionsOpts {
    fn default() -> Self {
        Self {
            include_stale: true,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Hash)]
pub struct ListSessionsOutput {
    pub sessions: Vec<Session>,
}

#[derive(thiserror::Error, Debug, Clone, PartialEq, Eq, Hash)]
#[error("Failed to list sessions")]
pub struct ListSessionsError;

/// List sessions.
pub(in crate::client) fn list_sessions<C: Context>(
    context: &C,
    opts: ListSessionsOpts,
) -> Result<Vec<Session>, ListSessionsError> {
    let list_opts = ListOpts::new().include_stale(opts.include_stale);
    context
        .sessions()
        .list(list_opts)
        .or_raise(|| ListSessionsError)
}
```

**Step 2: Commit**

```bash
git add komrade-core/src/client/list.rs
git commit -m "fix: update list.rs to use new Context trait"
```

---

### Task 6: Fix client/open.rs

**Files:**
- Modify: `komrade-core/src/client/open.rs`

**Step 1: Rewrite to accept optional SessionWindows**

```rust
//! Open an existing session.

use crate::client::Context;
use crate::prelude::*;
use crate::window::SessionWindows;

#[derive(Debug, Default)]
pub struct OpenSessionOpts {}

#[derive(thiserror::Error, Debug)]
pub enum OpenSessionError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Multiple sessions match '{0}'")]
    Ambiguous(String, Vec<Session>),
    #[error("Session is stale (worktree no longer exists)")]
    Stale(Session),
    #[error("Not inside a tmux session")]
    TmuxUnavailable,
    #[error("Failed to interact with tmux")]
    TmuxFailed(#[from] TmuxError),
}

#[derive(Debug)]
pub struct OpenSessionOutput {
    pub session: Session,
    pub action: OpenSessionAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenSessionAction {
    Switched,
    Created,
}

pub(in crate::client) fn open_session<C: Context, W: Windows>(
    ctx: &C,
    windows: &Option<SessionWindows<W>>,
    query: &str,
    _opts: OpenSessionOpts,
) -> Result<OpenSessionOutput, OpenSessionError> {
    let windows = windows.as_ref().ok_or(OpenSessionError::TmuxUnavailable)?;

    // Find session
    let session = match ctx.sessions().find_one(query) {
        Ok(s) => s,
        Err(RegistryError::NotFound(q)) => return Err(OpenSessionError::NotFound(q)),
        Err(RegistryError::Ambiguous(q, sessions)) => {
            return Err(OpenSessionError::Ambiguous(q, sessions))
        }
        Err(_) => return Err(OpenSessionError::NotFound(query.to_string())),
    };

    // Check if stale
    if session.is_stale() {
        return Err(OpenSessionError::Stale(session));
    }

    // Find or create tmux window
    let (window, created) = windows.find_or_create_for_session(&session)?;

    // If window already existed, switch to it
    if !created {
        window.select()?;
    }

    let action = if created {
        OpenSessionAction::Created
    } else {
        OpenSessionAction::Switched
    };

    Ok(OpenSessionOutput { session, action })
}
```

**Step 2: Commit**

```bash
git add komrade-core/src/client/open.rs
git commit -m "fix: update open.rs to use SessionWindows"
```

---

### Task 7: Fix client/start.rs

**Files:**
- Modify: `komrade-core/src/client/start.rs`

**Step 1: Rewrite — fix self→ctx, add SessionWindows param, fix worktree construction**

```rust
use std::path::PathBuf;

use crate::client::Context;
use crate::config::OnConflict;
use crate::git::GitError;
use crate::prelude::*;
use crate::window::SessionWindows;

#[derive(thiserror::Error, Debug)]
pub enum StartSessionError {
    #[error("Failed to create branch")]
    BranchFailed,
    #[error("Failed to create worktree")]
    WorktreeFailed,
    #[error("Failed to create session")]
    SessionFailed,
    #[error("This operation requires a git repository")]
    GitRequired,
    #[error("Failed to open window")]
    OpenWindowFailed,
}

pub struct StartSessionOpts {
    pub branch: Option<String>,
    pub cwd: Option<PathBuf>,
    pub open: bool,
}

impl Default for StartSessionOpts {
    fn default() -> Self {
        Self {
            branch: None,
            cwd: None,
            open: true,
        }
    }
}

impl StartSessionOpts {
    pub fn branch(mut self, branch: impl Into<String>) -> Self {
        self.branch = Some(branch.into());
        self
    }

    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
}

#[derive(Debug)]
pub struct StartSessionOutput {
    pub session: Session,
    pub opened: bool,
}

#[tracing::instrument(skip_all, fields(prompt))]
pub fn start_session<C: Context, W: Windows>(
    ctx: &C,
    windows: &Option<SessionWindows<W>>,
    prompt: &str,
    opts: StartSessionOpts,
) -> Result<StartSessionOutput, StartSessionError> {
    let git = ctx.git().or_raise(|| StartSessionError::GitRequired)?;

    let explicit_branch = opts.branch.is_some();
    let (mut branch_name, mut dir_name) = if let Some(branch) = opts.branch.clone() {
        let dir = branch.replace('/', "-");
        (branch, dir)
    } else {
        let mut builder = crate::branch::BranchNameBuilder::new(&ctx.config().branch);
        builder.parse_input(prompt);
        (builder.build(), builder.worktree_dir_name())
    };

    let current_branch = git.current_branch().ok();

    // Handle branch conflicts
    let branch_exists = git
        .branch_exists(&branch_name)
        .or_raise(|| StartSessionError::BranchFailed)?;

    if branch_exists {
        let conflict_strategy = if explicit_branch {
            ctx.config().branch.on_conflict
        } else {
            OnConflict::Suffix
        };

        match conflict_strategy {
            OnConflict::Error => {
                return Err(GitError::BranchExists(branch_name.clone()))
                    .or_raise(|| StartSessionError::BranchFailed);
            }
            OnConflict::Reuse => {
                let sessions = ctx
                    .sessions()
                    .list(ListOpts::new())
                    .or_raise(|| StartSessionError::SessionFailed)?;
                if let Some(existing) = sessions.iter().find(|s| s.branch == branch_name) {
                    return Ok(StartSessionOutput {
                        session: existing.clone(),
                        opened: false,
                    });
                }
            }
            OnConflict::Suffix => {
                let base_branch = branch_name.clone();
                let base_dir = dir_name.clone();
                let mut suffix = 2;
                loop {
                    let exists = git
                        .branch_exists(&branch_name)
                        .or_raise(|| StartSessionError::BranchFailed)?;
                    if !exists {
                        break;
                    }
                    branch_name = format!("{}-{}", base_branch, suffix);
                    dir_name = format!("{}-{}", base_dir, suffix);
                    suffix += 1;
                    if suffix > 100 {
                        return Err(GitError::BranchExists(format!(
                            "{} (too many conflicts)",
                            base_branch
                        )))
                        .or_raise(|| StartSessionError::BranchFailed);
                    }
                }
            }
        }
    }

    // Create worktree
    let config = ctx.config();
    let worktree_manager = WorktreeManager::new(
        git,
        &config.worktree,
        config.config_dir.as_deref(),
    );
    let worktree_result = worktree_manager
        .create(
            &branch_name,
            &dir_name,
            CreateOptions {
                current_worktree: opts.cwd.as_deref(),
                source_branch: current_branch.as_deref(),
            },
        )
        .or_raise(|| StartSessionError::WorktreeFailed)?;

    // Save session
    let mut builder = Session::builder()
        .path(worktree_result.path.clone())
        .branch(worktree_result.branch.clone())
        .prompt(prompt);
    if let Some(cwd) = &opts.cwd {
        builder = builder.source_path(cwd.clone());
    }
    let session = builder.build();
    ctx.sessions()
        .save(&session)
        .or_raise(|| StartSessionError::SessionFailed)?;

    // Open tmux window if requested
    let opened = if opts.open {
        if let Some(ref sw) = windows {
            match sw.find_or_create_for_session(&session) {
                Ok((window, created)) => {
                    if !created {
                        let _ = window.select();
                    }
                    true
                }
                Err(e) => {
                    tracing::debug!(
                        session_id = %session.id,
                        error = %e,
                        "Failed to open tmux window for session"
                    );
                    false
                }
            }
        } else {
            false
        }
    } else {
        false
    };

    Ok(StartSessionOutput { session, opened })
}
```

**Step 2: Commit**

```bash
git add komrade-core/src/client/start.rs
git commit -m "fix: update start.rs to use Context and SessionWindows"
```

---

### Task 8: Fix client/prune.rs

**Files:**
- Modify: `komrade-core/src/client/prune.rs`

**Step 1: Rewrite — fix self→context, add SessionWindows, add thiserror import**

```rust
use crate::client::{Context, SessionsConfirmFn};
use crate::prelude::*;
use crate::window::SessionWindows;

#[derive(thiserror::Error, Debug)]
pub enum PruneSessionsError {
    #[error("Pruning cancelled")]
    Cancelled,
    #[error("Failed to prune sessions")]
    PruneFailed,
}

#[derive(Default)]
pub struct PruneSessionsOpts {
    pub dry_run: bool,
    pub confirm: Option<SessionsConfirmFn>,
}

impl PruneSessionsOpts {
    pub fn dry_run(mut self, dry_run: bool) -> Self {
        self.dry_run = dry_run;
        self
    }

    pub fn confirm<F: FnOnce(&[Session]) -> bool + 'static>(mut self, f: F) -> Self {
        self.confirm = Some(Box::new(f));
        self
    }
}

#[derive(Debug)]
pub struct PruneSessionsOutput {
    pub sessions: Vec<Session>,
    pub dry_run: bool,
}

#[tracing::instrument(skip_all)]
pub fn prune_sessions<C: Context, W: Windows>(
    context: &C,
    windows: &Option<SessionWindows<W>>,
    opts: PruneSessionsOpts,
) -> Result<PruneSessionsOutput, PruneSessionsError> {
    let sessions = context.sessions();

    let all_sessions = sessions
        .list(ListOpts::new().include_stale(true))
        .or_raise(|| PruneSessionsError::PruneFailed)?;

    let stale: Vec<_> = all_sessions
        .into_iter()
        .filter(|s| !s.path.exists())
        .collect();

    if stale.is_empty() {
        return Ok(PruneSessionsOutput {
            sessions: vec![],
            dry_run: opts.dry_run,
        });
    }

    if let Some(confirm) = opts.confirm {
        if !confirm(&stale) {
            return Err(PruneSessionsError::Cancelled);
        }
    }

    if opts.dry_run {
        return Ok(PruneSessionsOutput {
            sessions: stale,
            dry_run: true,
        });
    }

    for session in &stale {
        sessions
            .remove(&session.id)
            .or_raise(|| PruneSessionsError::PruneFailed)?;

        // Kill tmux window if it exists
        if let Some(ref sw) = windows {
            if let Ok(Some(window)) = sw.find_by_session(session.id.as_str()) {
                if let Err(e) = window.kill() {
                    tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
                }
            }
        }
    }

    Ok(PruneSessionsOutput {
        sessions: stale,
        dry_run: false,
    })
}
```

**Step 2: Commit**

```bash
git add komrade-core/src/client/prune.rs
git commit -m "fix: update prune.rs to use Context and SessionWindows"
```

---

### Task 9: Fix client/remove.rs

**Files:**
- Modify: `komrade-core/src/client/remove.rs`

**Step 1: Rewrite — fix context→ctx, add SessionWindows, uncomment kill logic**

```rust
use crate::client::{Context, SessionConfirmFn};
use crate::prelude::*;
use crate::window::SessionWindows;

#[derive(thiserror::Error, Debug)]
pub enum RemoveSessionError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Multiple sessions match '{0}'")]
    Ambiguous(String, Vec<Session>),
    #[error("Removal cancelled")]
    Cancelled,
    #[error("Session has uncommitted changes. Use --force to remove anyway.")]
    UncommittedChanges,
    #[error("Session has unpushed commits. Use --force to remove anyway.")]
    UnpushedCommits,
    #[error("Failed to remove worktree")]
    WorktreeFailed,
    #[error("This operation requires a git repository")]
    GitRequired,
}

#[derive(Default)]
pub struct RemoveSessionOpts {
    pub force: bool,
    pub confirm: Option<SessionConfirmFn>,
}

impl RemoveSessionOpts {
    pub fn force(mut self, force: bool) -> Self {
        self.force = force;
        self
    }

    pub fn confirm<F: FnOnce(&Session) -> bool + 'static>(mut self, f: F) -> Self {
        self.confirm = Some(Box::new(f));
        self
    }
}

#[derive(Debug)]
pub struct RemoveSessionOutput {
    pub session: Session,
}

#[tracing::instrument(skip_all, fields(query))]
pub fn remove_session<C: Context, W: Windows>(
    ctx: &C,
    windows: &Option<SessionWindows<W>>,
    query: &str,
    opts: RemoveSessionOpts,
) -> Result<RemoveSessionOutput, RemoveSessionError> {
    // Find session
    let session = match ctx.sessions().find_one(query) {
        Ok(s) => s,
        Err(RegistryError::NotFound(q)) => return Err(RemoveSessionError::NotFound(q)),
        Err(RegistryError::Ambiguous(q, sessions)) => {
            return Err(RemoveSessionError::Ambiguous(q, sessions))
        }
        Err(e) => return Err(e).or_raise(|| RemoveSessionError::WorktreeFailed),
    };

    // Confirmation
    if let Some(confirm) = opts.confirm {
        if !confirm(&session) {
            return Err(RemoveSessionError::Cancelled);
        }
    }

    // Check worktree status and remove (skip for stale sessions)
    if !session.is_stale() {
        let git = ctx.git().or_raise(|| RemoveSessionError::GitRequired)?;

        let has_uncommitted = git
            .has_uncommitted_changes(&session.path)
            .or_raise(|| RemoveSessionError::WorktreeFailed)?;
        if !opts.force && has_uncommitted {
            return Err(RemoveSessionError::UncommittedChanges);
        }

        let has_unpushed = git
            .has_unpushed_commits(&session.path)
            .or_raise(|| RemoveSessionError::WorktreeFailed)?;
        if !opts.force && has_unpushed {
            return Err(RemoveSessionError::UnpushedCommits);
        }

        git.remove_worktree(&session.path, opts.force)
            .or_raise(|| RemoveSessionError::WorktreeFailed)?;
    }

    // Remove from registry
    ctx.sessions()
        .remove(&session.id)
        .or_raise(|| RemoveSessionError::WorktreeFailed)?;

    // Kill tmux window if it exists
    if let Some(ref sw) = windows {
        if let Ok(Some(window)) = sw.find_by_session(session.id.as_str()) {
            if let Err(e) = window.kill() {
                tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
            }
        }
    }

    Ok(RemoveSessionOutput { session })
}
```

**Step 2: Commit**

```bash
git add komrade-core/src/client/remove.rs
git commit -m "fix: update remove.rs to use Context and SessionWindows"
```

---

### Task 10: Add TmuxWindows::open() convenience constructor

The `KomradeClient::from_config` calls `TmuxWindows::open()` which may not exist. We need a way to create `TmuxWindows<TmuxContext>` that checks tmux availability.

**Files:**
- Modify: `komrade-tmux/src/window/tmux_windows.rs`

**Step 1: Check if TmuxWindows has a constructor**

Read the file to see existing constructors. If there's already a `new(ctx)` pattern, use that instead. The key requirement: create a `TmuxWindows<TmuxContext>` that verifies we're inside tmux.

Based on current code, `TmuxWindows` takes an `Arc<C>` context. We need:

```rust
impl TmuxWindows<TmuxContext> {
    /// Create TmuxWindows with a real tmux backend.
    /// Returns Err if not inside tmux or tmux is not available.
    pub fn open() -> Result<Self, TmuxError> {
        if std::env::var("TMUX").is_err() {
            return Err(TmuxError::NotInsideTmux);
        }
        let ctx = Arc::new(TmuxContext::new());
        Ok(Self { ctx })
    }
}
```

**Step 2: Run cargo check**

Run: `cargo check -p komrade-tmux`
Expected: PASS

**Step 3: Commit**

```bash
git add komrade-tmux/src/window/tmux_windows.rs
git commit -m "feat: add TmuxWindows::open() convenience constructor"
```

---

### Task 11: Fix CLI — update global.rs for new client API

**Files:**
- Modify: `komrade-cli/src/cmd/global.rs`

**Step 1: Update Client references**

The CLI uses `Client::from_config(config)` which now is `KomradeClient::from_config(config)`.
Update the import and type references.

```rust
use clap::Args;
use komrade_core::prelude::*;
use komrade_core::config_resolver::ConfigResolver;
use komrade_core::client::{KomradeClient, ClientError};
use std::path::PathBuf;

// ... parse_git_config stays the same ...

impl GlobalArgs {
    pub fn client(&self) -> Result<KomradeClient<DefaultContext, TmuxWindows<TmuxContext>>, ClientError> {
        let mut config = ConfigResolver::load(self.config.clone())
            .or_raise(|| ClientError::ConfigFailed)?;
        if !self.git_config.is_empty() {
            config.git = config.git.merge(&self.git_config);
        }
        KomradeClient::from_config(config)
    }
}
```

Note: The exact types depend on what's re-exported from prelude. We may need to add type aliases to simplify this.

**Step 2: Run cargo check on CLI**

Run: `cargo check -p komrade-cli 2>&1 | head -30`
Expected: May need further CLI fixes

**Step 3: Commit**

```bash
git add komrade-cli/src/cmd/global.rs
git commit -m "fix: update CLI to use new KomradeClient API"
```

---

### Task 12: Fix remaining CLI command files

**Files:**
- Modify: `komrade-cli/src/cmd/start.rs` (if needed)
- Modify: `komrade-cli/src/cmd/open.rs` (if needed)
- Modify: `komrade-cli/src/cmd/prune.rs` (if needed)
- Modify: `komrade-cli/src/cmd/rm.rs` (if needed)

The CLI command files call methods like `client.start_session()`, `client.open_session()`, etc. These signatures may have changed (e.g., `remove_session` now takes `query: &str` instead of `id: SessionId`).

**Step 1: Run cargo check and fix any remaining errors**

Run: `cargo check 2>&1`
Expected: Identify any remaining compilation errors

**Step 2: Fix each file as needed**

**Step 3: Commit**

```bash
git add komrade-cli/
git commit -m "fix: update CLI commands for new client API"
```

---

### Task 13: Run full test suite

**Step 1: Run all tests**

Run: `cargo test --workspace 2>&1`
Expected: All tests pass

**Step 2: Fix any test failures**

**Step 3: Final commit if any fixes needed**

```bash
git add -A
git commit -m "fix: resolve test failures after core API update"
```
