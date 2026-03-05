use crate::client::{Context, SessionConfirmFn};
use crate::prelude::*;
use komrade_pty::PtyBackend;
use komrade_tmux::Window;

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

/// Plain data about a tmux window.
pub struct WindowInfo {
    pub name: String,
    pub index: usize,
}

impl<W: Window> From<&W> for WindowInfo {
    fn from(window: &W) -> Self {
        Self {
            name: window.name().to_string(),
            index: window.index(),
        }
    }
}

/// Plain data about a session.
pub struct SessionInfo {
    pub short_id: String,
    pub dir_name: Option<String>,
    pub branch: String,
    pub path: String,
}

impl From<&Session> for SessionInfo {
    fn from(session: &Session) -> Self {
        Self {
            short_id: session.short_id().to_string(),
            dir_name: session.dir_name().map(|s| s.to_string()),
            branch: session.branch.clone(),
            path: session.path.display().to_string(),
        }
    }
}

/// Information about a session being removed, passed to the confirmation callback.
pub struct RemoveSessionInfo {
    pub session: SessionInfo,
    /// Associated tmux window, if any.
    pub window: Option<WindowInfo>,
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

    pub fn confirm<F: FnOnce(&RemoveSessionInfo) -> bool + 'static>(mut self, f: F) -> Self {
        self.confirm = Some(Box::new(f));
        self
    }
}

#[derive(Debug)]
pub struct RemoveSessionOutput {
    pub session: Session,
}

#[tracing::instrument(skip_all, fields(query))]
pub fn remove_session<C: Context>(
    ctx: &C,
    query: &str,
    opts: RemoveSessionOpts,
) -> Result<RemoveSessionOutput, RemoveSessionError> {
    // Find session
    let session = match ctx.sessions().find_one(query) {
        Ok(s) => s,
        Err(e) => match e.as_error() {
            RegistryError::NotFound(q) => bail!(RemoveSessionError::NotFound(q.clone())),
            RegistryError::Ambiguous(q, sessions) => {
                bail!(RemoveSessionError::Ambiguous(q.clone(), sessions.clone()))
            }
            _ => bail!(RemoveSessionError::WorktreeFailed),
        },
    };

    // Look up associated tmux window (before confirmation so we can show it)
    let window = ctx
        .windows()
        .and_then(|sw| sw.find_by_session(session.id.as_str()).ok().flatten());

    // Confirmation
    if let Some(confirm) = opts.confirm {
        let info = RemoveSessionInfo {
            session: (&session).into(),
            window: window.as_ref().map(|w| w.into()),
        };
        if !confirm(&info) {
            bail!(RemoveSessionError::Cancelled);
        }
    }

    // Kill PTY process if backend available
    if let Some(pty_backend) = ctx.pty() {
        let socket = session.pty_socket();
        if let Ok(pty) = pty_backend.connect(&socket)
            && let Err(e) = pty.kill()
        {
            tracing::debug!(
                session_id = %session.id,
                error = %e,
                "Failed to kill PTY process"
            );
        }
    }

    // Check worktree status and remove (skip for stale sessions)
    if !session.is_stale() {
        let git = ctx.git().or_raise(|| RemoveSessionError::GitRequired)?;

        if !opts.force {
            let has_uncommitted = git
                .has_uncommitted_changes(&session.path)
                .or_raise(|| RemoveSessionError::WorktreeFailed)?;
            if has_uncommitted {
                bail!(RemoveSessionError::UncommittedChanges);
            }

            let has_unpushed = git
                .has_unpushed_commits(&session.path)
                .or_raise(|| RemoveSessionError::WorktreeFailed)?;
            if has_unpushed {
                bail!(RemoveSessionError::UnpushedCommits);
            }
        }

        if let Err(e) = git.remove_worktree(&session.path, opts.force) {
            if !opts.force {
                return Err(e).or_raise(|| RemoveSessionError::WorktreeFailed);
            }
            // Worktree broken — remove directory and prune stale metadata
            if session.path.exists() {
                std::fs::remove_dir_all(&session.path)
                    .or_raise(|| RemoveSessionError::WorktreeFailed)?;
            }
            git.prune_worktrees()
                .or_raise(|| RemoveSessionError::WorktreeFailed)?;
        }
    }

    // Remove from registry
    ctx.sessions()
        .remove(&session.id)
        .or_raise(|| RemoveSessionError::WorktreeFailed)?;

    // Kill window if it exists
    if let Some(window) = window
        && let Err(e) = window.kill()
    {
        tracing::debug!(session_id = %session.id, error = %e, "Failed to kill window");
    }

    Ok(RemoveSessionOutput { session })
}
