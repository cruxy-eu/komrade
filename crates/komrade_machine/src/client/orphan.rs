//! Orphaning a session: its owner lets go of it, and it lives on as a plain
//! session.

use crate::client::Context;
use crate::prelude::*;

#[derive(thiserror::Error, Debug)]
pub enum OrphanSessionError {
    #[error("Failed to save the session")]
    SaveFailed,
}

/// Clear the session's owner; everything else stays as it is.
pub(in crate::client) fn orphan<C: Context>(
    ctx: &C,
    session: &Session,
) -> Result<Session, OrphanSessionError> {
    let mut orphaned = session.clone();
    orphaned.owner = None;
    ctx.sessions()
        .save(&orphaned)
        .or_raise(|| OrphanSessionError::SaveFailed)?;
    Ok(orphaned)
}
