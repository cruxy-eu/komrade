use komrade_session::{Answer, Request, Session, SessionId};

use crate::client::run::{NotAnswered, Run};
use crate::client::{Context, SessionsConfirmFn};

#[derive(thiserror::Error, Debug)]
pub enum PruneSessionsError {
    #[error("pruning cancelled")]
    Cancelled,
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the sessions were not pruned: {error}")]
    Refused {
        error: komrade_session::ForgetSessionsError,
    },
    #[error("the sessions were not pruned: {reason}")]
    NotAnswered { reason: String },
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

    pub fn confirm<F: FnOnce(&[Session]) -> bool + Send + 'static>(mut self, f: F) -> Self {
        self.confirm = Some(Box::new(f));
        self
    }
}

#[derive(Debug)]
pub struct PruneSessionsOutput {
    pub sessions: Vec<Session>,
    pub dry_run: bool,
}

async fn load<C: Context>(context: &C) -> Result<Run<'_, C>, PruneSessionsError> {
    Run::load(context)
        .await
        .map_err(|error| PruneSessionsError::NotLoaded {
            reason: error.reason,
        })
}

#[tracing::instrument(skip_all)]
pub(in crate::client) async fn prune_sessions<C: Context>(
    context: &C,
    opts: PruneSessionsOpts,
) -> Result<PruneSessionsOutput, PruneSessionsError> {
    let run = load(context).await?;
    let stale: Vec<Session> = run.sessions.gone().into_iter().cloned().collect();
    if stale.is_empty() {
        return Ok(PruneSessionsOutput {
            sessions: Vec::new(),
            dry_run: opts.dry_run,
        });
    }

    if let Some(confirm) = opts.confirm
        && !confirm(&stale)
    {
        return Err(PruneSessionsError::Cancelled);
    }

    if opts.dry_run {
        return Ok(PruneSessionsOutput {
            sessions: stale,
            dry_run: true,
        });
    }

    let seen: Vec<SessionId> = stale.into_iter().map(|session| session.id).collect();
    Ok(PruneSessionsOutput {
        sessions: forget_gone(context, &seen).await?,
        dry_run: false,
    })
}

/// Forgets those of `seen` whose directory is gone still, and ends their terminals.
///
/// A session may have been renamed, have ended or be back since whoever asks saw it.
#[tracing::instrument(skip_all)]
pub(in crate::client) async fn forget_gone<C: Context>(
    context: &C,
    seen: &[SessionId],
) -> Result<Vec<Session>, PruneSessionsError> {
    let mut run = load(context).await?;
    let ids = run
        .sessions
        .gone()
        .into_iter()
        .map(|session| session.id.clone())
        .filter(|id| seen.contains(id))
        .collect();
    match run.ask(Request::Forget { ids }).await {
        Ok(Answer::Forgotten(Ok(sessions))) => Ok(sessions),
        Ok(Answer::Forgotten(Err(error))) => Err(PruneSessionsError::Refused { error }),
        Ok(answer) => Err(PruneSessionsError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(PruneSessionsError::NotAnswered {
            reason: error.reason,
        }),
    }
}
