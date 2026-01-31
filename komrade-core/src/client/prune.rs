#[derive(Error, Debug)]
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

/// Prune stale sessions (sessions whose worktree path no longer exists).
/// TODO Add predicate to filter sessions
#[tracing::instrument(skip_all)]
pub fn prune_sessions<C: Context>(
    context: &C,
    opts: PruneSessionsOpts,
) -> Result<PruneSessionsOutput, PruneSessionsError> {
    let sessions = context.sessions();

    // Get all sessions including stale ones
    let all_sessions = sessions
        .list(ListOpts::new().include_stale(true))
        .or_raise(|| PruneSessionsError::PruneFailed)?;

    // Filter for stale sessions (worktree path doesn't exist)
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

    // Confirmation
    if let Some(confirm) = opts.confirm {
        if !confirm(&stale) {
            bail!(PruneSessionsError::Cancelled);
        }
    }

    if opts.dry_run {
        return Ok(PruneSessionsOutput {
            sessions: stale,
            dry_run: true,
        });
    }

    // Remove stale sessions from registry and kill tmux windows
    for session in &stale {
        self.registry
            .remove(&session.id)
            .or_raise(|| PruneSessionsError::PruneFailed)?;

        // Kill tmux window if it exists
        if let Some(ref tmux) = self.tmux {
            if let Ok(Some(window)) = tmux.find_by_session(session.id.as_str()) {
                if let Err(e) = window.kill() {
                    tracing::debug!(session_id = %session.id, error = %e, "Failed to kill tmux window");
                }
            }
        } else {
            // Fallback to legacy Window for backward compatibility
            if let Ok(Some(window)) = Window::find_by(TMUX_SESSION_ID_KEY, session.id.as_str()) {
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
