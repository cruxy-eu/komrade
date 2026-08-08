//! Resolve the worktree directory of a session by query.
//!
//! Used by `komrade cd`, which prints the resolved directory so a shell wrapper
//! can change into it (a child process cannot change its parent shell's cwd).

use crate::client::Context;
use crate::prelude::*;

#[derive(Debug, Default)]
pub struct CdSessionOpts {}

#[derive(thiserror::Error, Debug)]
pub enum CdSessionError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Session is stale (worktree no longer exists)")]
    Stale(Session),
}

#[derive(Debug)]
pub struct CdSessionOutput {
    pub session: Session,
}

pub(in crate::client) fn cd_session<C: Context>(
    ctx: &C,
    query: &str,
    _opts: CdSessionOpts,
) -> Result<CdSessionOutput, CdSessionError> {
    // Take the first matching session. Unlike `open`/`rm`, `cd` does not treat
    // multiple matches as an error — it navigates to the first one found.
    let session = ctx
        .sessions()
        .find(query)
        .or_raise(|| CdSessionError::NotFound(query.to_string()))?
        .into_iter()
        .next()
        .ok_or_raise(|| CdSessionError::NotFound(query.to_string()))?;

    if session.is_stale() {
        bail!(CdSessionError::Stale(session));
    }

    Ok(CdSessionOutput { session })
}
