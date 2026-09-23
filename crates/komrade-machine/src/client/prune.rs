use crate::client::{Context, SessionsConfirmFn};
use crate::prelude::*;
use komrade_pty::PtyBackend;
use komrade_tmux::Window;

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
pub fn prune_sessions<C: Context>(
    context: &C,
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

    if let Some(confirm) = opts.confirm
        && !confirm(&stale)
    {
        bail!(PruneSessionsError::Cancelled);
    }

    if opts.dry_run {
        return Ok(PruneSessionsOutput {
            sessions: stale,
            dry_run: true,
        });
    }

    for session in &stale {
        // Kill PTY process if still running
        if let Some(pty_backend) = context.pty() {
            let socket = session.resolve_pty_socket();
            if let Ok(pty) = pty_backend.connect(&socket)
                && let Err(e) = pty.kill()
            {
                tracing::debug!(
                    session_id = %session.id,
                    error = %e,
                    "Failed to kill PTY process during prune"
                );
            }
        }

        sessions
            .remove(&session.id)
            .or_raise(|| PruneSessionsError::PruneFailed)?;

        // Kill window if it exists
        if let Some(sw) = context.windows()
            && let Ok(Some(window)) = sw.find_by_session(session.id.as_str())
            && let Err(e) = window.kill()
        {
            tracing::debug!(session_id = %session.id, error = %e, "Failed to kill window");
        }
    }

    Ok(PruneSessionsOutput {
        sessions: stale,
        dry_run: false,
    })
}
