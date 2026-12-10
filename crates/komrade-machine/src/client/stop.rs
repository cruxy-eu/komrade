use crate::client::remove::remove_session;
use crate::client::{Caller, Context, RemoveSessionError, RemoveSessionOpts};
use crate::prelude::*;
use komrade_pty::PtyName;

#[derive(thiserror::Error, Debug)]
pub enum StopSessionError {
    #[error("Not in a tmux session")]
    OutsideAnySession,
    #[error("The tmux session '{0}' is no komrade session")]
    NotAKomradeSession(PtyName),
    #[error("Stopping cancelled")]
    Cancelled,
    #[error("Failed to read the sessions")]
    SessionsFailed,
    #[error("This operation requires a git repository")]
    GitRequired,
    #[error("Failed to remove the session")]
    RemoveFailed,
}

/// The work that removing a session's worktree would lose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtRisk {
    pub uncommitted_changes: bool,
    pub unpushed_commits: bool,
}

impl AtRisk {
    pub fn is_nothing(&self) -> bool {
        !self.uncommitted_changes && !self.unpushed_commits
    }
}

/// Asks whether to stop `Session` although `AtRisk` would be lost: yes or no.
pub type AskToLoseWork = Box<dyn FnOnce(&Session, &AtRisk) -> bool>;

/// What to do when stopping a session would lose work.
pub enum WhenWorkWouldBeLost {
    /// Ask, with what would be lost; stop only on a yes.
    Ask(AskToLoseWork),
    /// Stop anyway.
    Force,
}

pub struct StopSessionOpts {
    /// Who stops: the session stopped is the one they are in.
    pub caller: Caller,
    pub when_work_would_be_lost: WhenWorkWouldBeLost,
}

#[derive(Debug)]
pub struct StopSessionOutput {
    pub session: Session,
}

/// Remove the session the caller is in. Nothing is asked when no work would
/// be lost: stopping a session from inside it is the intent.
#[tracing::instrument(skip_all)]
pub fn stop_session<C: Context>(
    ctx: &C,
    opts: StopSessionOpts,
) -> Result<StopSessionOutput, StopSessionError> {
    let session = session_of(ctx, &opts.caller)?;
    let at_risk = at_risk(ctx, &session)?;
    if !at_risk.is_nothing()
        && let WhenWorkWouldBeLost::Ask(ask) = opts.when_work_would_be_lost
        && !ask(&session, &at_risk)
    {
        bail!(StopSessionError::Cancelled);
    }

    // What was at risk is given up by now, so the removal checks nothing
    // again.
    let removed = remove_session(
        ctx,
        session.id.as_str(),
        RemoveSessionOpts::default()
            .force(!at_risk.is_nothing())
            .caller(opts.caller),
    );
    match removed {
        Ok(output) => Ok(StopSessionOutput {
            session: output.session,
        }),
        Err(e) => match &*e {
            RemoveSessionError::GitRequired => Err(e).or_raise(|| StopSessionError::GitRequired),
            _ => Err(e).or_raise(|| StopSessionError::RemoveFailed),
        },
    }
}

/// The komrade session the caller is in.
pub fn session_of<C: Context>(ctx: &C, caller: &Caller) -> Result<Session, StopSessionError> {
    let Caller::InSession { session: here, .. } = caller else {
        bail!(StopSessionError::OutsideAnySession);
    };
    let found = ctx
        .sessions()
        .list(ListOpts::new())
        .or_raise(|| StopSessionError::SessionsFailed)?
        .into_iter()
        .find(|session| &session.pty_name() == here);
    match found {
        Some(session) => Ok(session),
        None => bail!(StopSessionError::NotAKomradeSession(here.clone())),
    }
}

fn at_risk<C: Context>(ctx: &C, session: &Session) -> Result<AtRisk, StopSessionError> {
    if session.is_stale() {
        return Ok(AtRisk {
            uncommitted_changes: false,
            unpushed_commits: false,
        });
    }
    let git = ctx.git().or_raise(|| StopSessionError::GitRequired)?;
    Ok(AtRisk {
        uncommitted_changes: git
            .has_uncommitted_changes(&session.path)
            .or_raise(|| StopSessionError::RemoveFailed)?,
        unpushed_commits: git
            .has_unpushed_commits(&session.path)
            .or_raise(|| StopSessionError::RemoveFailed)?,
    })
}
