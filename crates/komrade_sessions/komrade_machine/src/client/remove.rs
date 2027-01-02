use std::path::PathBuf;

use komrade_git::GitBackend;
use komrade_git::command::other_repository_in;
use komrade_session::{Answer, AskedBy, Caller, FindSessionError, Request, Session};

use crate::client::Context;
use crate::client::handed::Places;
use crate::client::run::{NotAnswered, Run};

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
    #[error("the session has uncommitted changes; use --force to remove it anyway")]
    UncommittedChanges,
    #[error("the session has unpushed commits; use --force to remove it anyway")]
    UnpushedCommits,
    /// Git ignores it, and would remove it without a word.
    #[error("its worktree holds another git repository, `{}`, which would go with it", repository.display())]
    HoldsRepository { repository: PathBuf },
    #[error(
        "other sessions live in its worktree: {}; end them first",
        names_of(sessions)
    )]
    WorktreeShared { sessions: Vec<Session> },
    /// Its terminal could not be ended after this, and would run on in a directory that is gone.
    #[error("the terminals could not be listed: {reason}")]
    TerminalsNotListed { reason: String },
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
enum IfWorkIsLost {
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

#[derive(Default)]
pub struct RemoveSessionOpts {
    pub force: bool,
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
    let mut run = load(ctx, places).await?;
    let session = found(&run, query)?;
    refuse_with_guests(&run, &session)?;
    let if_work_is_lost = IfWorkIsLost::forced(opts.force);
    remove(ctx, &mut run, session, if_work_is_lost, opts.caller).await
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

/// Refuses to remove `session` while another session lives in the worktree that would go with it.
fn refuse_with_guests<C: Context>(
    run: &Run<'_, C>,
    session: &Session,
) -> Result<(), RemoveSessionError> {
    if !run.sessions.reaches_directory_of(session) {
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

/// Removes the worktree of `session`, unless its directory is gone or out of reach, and then
/// the session.
async fn remove<C: Context>(
    ctx: &C,
    run: &mut Run<'_, C>,
    session: Session,
    if_work_is_lost: IfWorkIsLost,
    caller: Caller,
) -> Result<RemoveSessionOutput, RemoveSessionError> {
    if run.sessions.takes_worktree_along(&session) && run.sessions.reaches_directory_of(&session) {
        refuse_with_guests(run, &session)?;
        if let Some(reason) = run.sessions.not_listed() {
            return Err(RemoveSessionError::TerminalsNotListed { reason });
        }
        remove_worktree(ctx, &session, if_work_is_lost)?;
    }

    let request = Request::End {
        id: session.id.clone(),
        caller,
        // The old factory alone does this, by itself.
        asked_by: AskedBy::Nobody,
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
        let other = other_repository_in(&session.path);
        if let Some(repository) = other.map_err(|error| failed(error.to_string()))? {
            return Err(RemoveSessionError::HoldsRepository { repository });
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
