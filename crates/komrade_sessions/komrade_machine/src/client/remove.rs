use komrade_git::GitBackend;
use komrade_session::{Answer, Caller, FindSessionError, Request, Session, TerminalState};

use crate::client::run::{NotAnswered, Run};
use crate::client::{Context, SessionConfirmFn};

#[derive(thiserror::Error, Debug)]
pub enum RemoveSessionError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("no session found matching `{query}`")]
    NotFound { query: String },
    #[error("{} sessions match `{query}`", sessions.len())]
    Ambiguous {
        query: String,
        sessions: Vec<Session>,
    },
    #[error("removal cancelled")]
    Cancelled,
    #[error("the session has uncommitted changes; use --force to remove it anyway")]
    UncommittedChanges,
    #[error("the session has unpushed commits; use --force to remove it anyway")]
    UnpushedCommits,
    #[error("the worktree could not be removed: {reason}")]
    WorktreeFailed { reason: String },
    #[error("this operation requires a git repository")]
    GitRequired,
    #[error("the session was not removed: {error}")]
    Refused {
        error: komrade_session::EndSessionError,
    },
    #[error("the session was not removed: {reason}")]
    NotAnswered { reason: String },
}

/// What to do when removing a session's worktree would lose work: uncommitted changes, or commits pushed nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::client) enum IfWorkIsLost {
    /// Refuse, and remove nothing.
    Refuse,
    /// Remove it, and the work with it.
    LoseIt,
}

impl IfWorkIsLost {
    /// What `--force` says.
    fn forced(force: bool) -> Self {
        if force { Self::LoseIt } else { Self::Refuse }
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
}

#[derive(Default)]
pub struct RemoveSessionOpts {
    pub force: bool,
    pub confirm: Option<SessionConfirmFn>,
    pub caller: Caller,
}

impl RemoveSessionOpts {
    pub fn force(mut self, force: bool) -> Self {
        self.force = force;
        self
    }

    pub fn caller(mut self, caller: Caller) -> Self {
        self.caller = caller;
        self
    }

    pub fn confirm<F: FnOnce(&RemoveSessionInfo) -> bool + Send + 'static>(mut self, f: F) -> Self {
        self.confirm = Some(Box::new(f));
        self
    }
}

#[derive(Debug)]
pub struct RemoveSessionOutput {
    pub session: Session,
}

#[tracing::instrument(skip_all, fields(query))]
pub(in crate::client) async fn remove_session<C: Context>(
    ctx: &C,
    query: &str,
    opts: RemoveSessionOpts,
) -> Result<RemoveSessionOutput, RemoveSessionError> {
    let mut run = load(ctx).await?;
    let session = found(&run, query)?;

    if let Some(confirm) = opts.confirm {
        let info = RemoveSessionInfo {
            session: (&session).into(),
        };
        if !confirm(&info) {
            return Err(RemoveSessionError::Cancelled);
        }
    }

    remove(
        ctx,
        &mut run,
        session,
        IfWorkIsLost::forced(opts.force),
        opts.caller,
    )
    .await
}

/// The one session that `query` matches.
pub(in crate::client) async fn find_session<C: Context>(
    ctx: &C,
    query: &str,
) -> Result<Session, RemoveSessionError> {
    found(&load(ctx).await?, query)
}

async fn load<C: Context>(ctx: &C) -> Result<Run<'_, C>, RemoveSessionError> {
    Run::load(ctx)
        .await
        .map_err(|error| RemoveSessionError::NotLoaded {
            reason: error.reason,
        })
}

fn found<C: Context>(run: &Run<'_, C>, query: &str) -> Result<Session, RemoveSessionError> {
    match run.sessions.find(query) {
        Ok(session) => Ok(session.clone()),
        Err(FindSessionError::NotFound { query }) => Err(RemoveSessionError::NotFound { query }),
        Err(FindSessionError::Ambiguous { query, sessions }) => {
            Err(RemoveSessionError::Ambiguous { query, sessions })
        }
    }
}

/// Removes the worktree of `session`, unless its directory is gone, and then
/// the session.
pub(in crate::client) async fn remove<C: Context>(
    ctx: &C,
    run: &mut Run<'_, C>,
    session: Session,
    if_work_is_lost: IfWorkIsLost,
    caller: Caller,
) -> Result<RemoveSessionOutput, RemoveSessionError> {
    if session.made_worktree() && run.sessions.state_of(&session) != TerminalState::Gone {
        remove_worktree(ctx, &session, if_work_is_lost)?;
    }

    let request = Request::End {
        id: session.id.clone(),
        caller,
    };
    match run.ask(request).await {
        Ok(Answer::Ended(Ok(session))) => Ok(RemoveSessionOutput { session }),
        Ok(Answer::Ended(Err(error))) => Err(RemoveSessionError::Refused { error }),
        Ok(answer) => Err(RemoveSessionError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(RemoveSessionError::NotAnswered {
            reason: error.reason,
        }),
    }
}

/// Git's part, which goes with the old factory in step D6.
fn remove_worktree<C: Context>(
    ctx: &C,
    session: &Session,
    if_work_is_lost: IfWorkIsLost,
) -> Result<(), RemoveSessionError> {
    let force = if_work_is_lost == IfWorkIsLost::LoseIt;
    let git = ctx.git().map_err(|_| RemoveSessionError::GitRequired)?;
    let failed = |reason: String| RemoveSessionError::WorktreeFailed { reason };

    if !force {
        let has_uncommitted = git
            .has_uncommitted_changes(&session.path)
            .map_err(|error| failed(error.to_string()))?;
        if has_uncommitted {
            return Err(RemoveSessionError::UncommittedChanges);
        }
        let has_unpushed = git
            .has_unpushed_commits(&session.path)
            .map_err(|error| failed(error.to_string()))?;
        if has_unpushed {
            return Err(RemoveSessionError::UnpushedCommits);
        }
    }

    if let Err(error) = git.remove_worktree(&session.path, force) {
        if !force {
            return Err(failed(error.to_string()));
        }
        // A broken worktree: remove its directory, and prune what git keeps of it.
        if session.path.exists() {
            std::fs::remove_dir_all(&session.path).map_err(|error| failed(error.to_string()))?;
        }
        git.prune_worktrees()
            .map_err(|error| failed(error.to_string()))?;
    }
    Ok(())
}
