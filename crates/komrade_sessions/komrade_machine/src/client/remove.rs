use std::path::Path;

use komrade_git::GitBackend;
use komrade_session::{
    Answer, Caller, FindSessionError, Request, Session, SessionStoreError, TerminalState,
};

use crate::client::handed::Places;
use crate::client::run::{NotAnswered, Run};
use crate::client::{Context, SessionConfirmFn};

/// The names of the terminals of `sessions`, as a message lists them.
pub(in crate::client) fn names_of(sessions: &[Session]) -> String {
    let names: Vec<String> = sessions
        .iter()
        .map(|session| format!("`{}`", session.terminal()))
        .collect();
    names.join(", ")
}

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
    #[error(
        "other sessions live in its worktree: {}; end them first",
        names_of(sessions)
    )]
    WorktreeShared { sessions: Vec<Session> },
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
    places: Places,
    query: &str,
    opts: RemoveSessionOpts,
) -> Result<RemoveSessionOutput, RemoveSessionError> {
    let mut run = load(ctx, places.clone()).await?;
    let mut session = found(&run, query)?;
    let mut caller = opts.caller;
    refuse_with_guests(&run, &session)?;

    if let Some(confirm) = opts.confirm {
        let info = RemoveSessionInfo {
            session: (&session).into(),
        };
        if !confirm(&info) {
            return Err(RemoveSessionError::Cancelled);
        }
        (run, session, caller) = read_again(ctx, places, &session, caller).await?;
    }

    remove(
        ctx,
        &mut run,
        session,
        IfWorkIsLost::forced(opts.force),
        caller,
    )
    .await
}

/// The one session that `query` matches.
pub(in crate::client) async fn find_session<C: Context>(
    ctx: &C,
    places: Places,
    query: &str,
) -> Result<Session, RemoveSessionError> {
    found(&load(ctx, places).await?, query)
}

/// The sessions that lose their directory when `directory` is removed.
pub(in crate::client) async fn guests_in<C: Context>(
    ctx: &C,
    places: Places,
    directory: &Path,
) -> Result<Vec<Session>, SessionStoreError> {
    let run = Run::load_in(ctx, places).await?;
    let resolved = directory
        .canonicalize()
        .unwrap_or_else(|_| directory.to_owned());
    Ok(run
        .sessions
        .guests_in(&resolved)
        .into_iter()
        .cloned()
        .collect())
}

async fn load<C: Context>(ctx: &C, places: Places) -> Result<Run<'_, C>, RemoveSessionError> {
    Run::load_in(ctx, places)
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

/// `asked` and its caller as they are after a question about it. It may have been renamed while the question was
/// open, and its terminal with it.
pub(in crate::client) async fn read_again<'a, C: Context>(
    ctx: &'a C,
    places: Places,
    asked: &Session,
    caller: Caller,
) -> Result<(Run<'a, C>, Session, Caller), RemoveSessionError> {
    let run = load(ctx, places).await?;
    let session = run
        .sessions
        .records()
        .iter()
        .find(|session| session.id == asked.id)
        .cloned()
        .ok_or_else(|| RemoveSessionError::NotFound {
            query: asked.id.to_string(),
        })?;
    let caller = match caller {
        Caller::InSession {
            terminal,
            lobby,
            now,
        } if terminal == asked.terminal() => Caller::InSession {
            terminal: session.terminal(),
            lobby,
            now,
        },
        caller => caller,
    };
    Ok((run, session, caller))
}

/// Refuses to remove `session` while another session lives in the worktree that would go with it.
pub(in crate::client) fn refuse_with_guests<C: Context>(
    run: &Run<'_, C>,
    session: &Session,
) -> Result<(), RemoveSessionError> {
    if run.sessions.state_of(session) == TerminalState::Gone {
        return Ok(());
    }
    let sessions: Vec<Session> = run
        .sessions
        .guests_of(session)
        .into_iter()
        .cloned()
        .collect();
    if sessions.is_empty() {
        return Ok(());
    }
    Err(RemoveSessionError::WorktreeShared { sessions })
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
    if run.sessions.takes_worktree_along(&session)
        && run.sessions.state_of(&session) != TerminalState::Gone
    {
        refuse_with_guests(run, &session)?;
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
