//! Orphaning a session: its owner lets go of it, and it lives on as a plain
//! session.

use komrade_session::{Answer, Request, Session};

use crate::client::Context;
use crate::client::run::{NotAnswered, Run};

#[derive(thiserror::Error, Debug)]
pub enum OrphanSessionError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("the session was not orphaned: {error}")]
    Refused {
        error: komrade_session::OrphanSessionError,
    },
    #[error("the session was not orphaned: {reason}")]
    NotAnswered { reason: String },
}

/// Clear the session's owner; everything else stays as it is.
pub(in crate::client) async fn orphan<C: Context>(
    ctx: &C,
    session: &Session,
) -> Result<Session, OrphanSessionError> {
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| OrphanSessionError::NotLoaded {
            reason: error.reason,
        })?;
    let request = Request::Orphan {
        id: session.id.clone(),
    };
    match run.ask(request).await {
        Ok(Answer::Orphaned(result)) => {
            result.map_err(|error| OrphanSessionError::Refused { error })
        }
        Ok(answer) => Err(OrphanSessionError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(OrphanSessionError::NotAnswered {
            reason: error.reason,
        }),
    }
}
