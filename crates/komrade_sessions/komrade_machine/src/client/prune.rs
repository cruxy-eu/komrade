use komrade_session::{Answer, AskedBy, Request, Session, SessionId};

use crate::client::Context;
use crate::client::run::{NotAnswered, Run};

#[derive(thiserror::Error, Debug)]
pub enum PruneSessionsError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the sessions were not pruned: {error}")]
    Refused {
        error: komrade_session::ForgetSessionsError,
    },
    #[error("the sessions were not pruned: {reason}")]
    NotAnswered { reason: String },
}

async fn load<C: Context>(context: &C) -> Result<Run<'_, C>, PruneSessionsError> {
    Run::load(context)
        .await
        .map_err(|error| PruneSessionsError::NotLoaded {
            reason: error.reason,
        })
}

/// Forgets those of `seen` whose directory is gone still, and ends their terminals.
///
/// A session may have been renamed, have ended or be back since whoever asks saw it.
#[tracing::instrument(skip_all)]
pub(in crate::client) async fn forget_gone<C: Context>(
    context: &C,
    seen: &[SessionId],
    asked_by: AskedBy,
) -> Result<Vec<Session>, PruneSessionsError> {
    let mut run = load(context).await?;
    let ids = run
        .sessions
        .gone()
        .into_iter()
        .map(|session| session.id.clone())
        .filter(|id| seen.contains(id))
        .collect();
    match run.ask(Request::Forget { ids, asked_by }).await {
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
