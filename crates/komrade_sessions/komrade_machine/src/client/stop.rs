use komrade_git::GitBackend;
use komrade_session::{Caller, Session, TerminalName, TerminalState};

use crate::client::Context;
use crate::client::handed::Places;
use crate::client::remove::{
    IfWorkIsLost, RemoveSessionError, read_again, refuse_with_guests, remove,
};
use crate::client::run::Run;

#[derive(thiserror::Error, Debug)]
pub enum StopSessionError {
    #[error("not in a tmux session")]
    OutsideAnySession,
    #[error("the tmux session `{name}` is no komrade session")]
    NotAKomradeSession { name: TerminalName },
    #[error("stopping cancelled")]
    Cancelled,
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("this operation requires a git repository")]
    GitRequired,
    #[error("the session was not removed: {error}")]
    RemoveFailed { error: RemoveSessionError },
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
pub type AskToLoseWork = Box<dyn FnOnce(&Session, &AtRisk) -> bool + Send>;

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
pub(in crate::client) async fn stop_session<C: Context>(
    ctx: &C,
    places: Places,
    opts: StopSessionOpts,
) -> Result<StopSessionOutput, StopSessionError> {
    let mut run = load(ctx, places.clone()).await?;
    let mut session = in_session(&run, &opts.caller)?;
    let mut caller = opts.caller;
    refuse_with_guests(&run, &session).map_err(|error| StopSessionError::RemoveFailed { error })?;
    let at_risk = at_risk(ctx, &run, &session)?;
    if !at_risk.is_nothing()
        && let WhenWorkWouldBeLost::Ask(ask) = opts.when_work_would_be_lost
    {
        if !ask(&session, &at_risk) {
            return Err(StopSessionError::Cancelled);
        }
        (run, session, caller) = read_again(ctx, places, &session, caller)
            .await
            .map_err(|error| StopSessionError::RemoveFailed { error })?;
    }

    // What was at risk is given up by now, so the removal checks nothing
    // again.
    let if_work_is_lost = if at_risk.is_nothing() {
        IfWorkIsLost::Refuse
    } else {
        IfWorkIsLost::LoseIt
    };
    match remove(ctx, &mut run, session, if_work_is_lost, caller).await {
        Ok(output) => Ok(StopSessionOutput {
            session: output.session,
        }),
        Err(RemoveSessionError::GitRequired) => Err(StopSessionError::GitRequired),
        Err(error) => Err(StopSessionError::RemoveFailed { error }),
    }
}

/// The komrade session the caller is in.
pub(in crate::client) async fn session_of<C: Context>(
    ctx: &C,
    places: Places,
    caller: &Caller,
) -> Result<Session, StopSessionError> {
    let run = load(ctx, places).await?;
    in_session(&run, caller)
}

async fn load<C: Context>(ctx: &C, places: Places) -> Result<Run<'_, C>, StopSessionError> {
    Run::load_in(ctx, places)
        .await
        .map_err(|error| StopSessionError::NotLoaded {
            reason: error.reason,
        })
}

fn in_session<C: Context>(run: &Run<'_, C>, caller: &Caller) -> Result<Session, StopSessionError> {
    let Caller::InSession { terminal, .. } = caller else {
        return Err(StopSessionError::OutsideAnySession);
    };
    run.sessions.of_terminal(terminal).cloned().ok_or_else(|| {
        StopSessionError::NotAKomradeSession {
            name: terminal.clone(),
        }
    })
}

/// Git's part, which the workspaces replace in step A6.
fn at_risk<C: Context>(
    ctx: &C,
    run: &Run<'_, C>,
    session: &Session,
) -> Result<AtRisk, StopSessionError> {
    if !run.sessions.takes_worktree_along(session)
        || run.sessions.state_of(session) == TerminalState::Gone
    {
        return Ok(AtRisk {
            uncommitted_changes: false,
            unpushed_commits: false,
        });
    }
    let git = ctx.git().map_err(|_| StopSessionError::GitRequired)?;
    let failed = |reason: String| StopSessionError::RemoveFailed {
        error: RemoveSessionError::WorktreeFailed { reason },
    };
    Ok(AtRisk {
        uncommitted_changes: git
            .has_uncommitted_changes(&session.path)
            .map_err(|error| failed(error.to_string()))?,
        unpushed_commits: git
            .has_unpushed_commits(&session.path)
            .map_err(|error| failed(error.to_string()))?,
    })
}
