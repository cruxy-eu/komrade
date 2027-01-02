use std::path::{Path, PathBuf};

use komrade_git::GitBackend;
use komrade_session::{
    Answer, AskedBy, Called, Owner, Request, Session, SessionId, Show, StartSession,
};
use nanoid::nanoid;

use crate::client::Context;
use crate::client::run::{NotAnswered, Run};
use crate::worktree::CreateOpts;

#[derive(thiserror::Error, Debug)]
pub enum StartSessionError {
    #[error("the sessions could not be read: {reason}")]
    NotLoaded { reason: String },
    #[error("this operation requires a git repository")]
    GitRequired,
    #[error("the worktree could not be made: {reason}")]
    WorktreeFailed { reason: String },
    #[error("the session did not start: {error}")]
    Refused {
        error: komrade_session::StartSessionError,
    },
    #[error("the session did not start: {reason}")]
    NotAnswered { reason: String },
}

#[derive(Debug, Default)]
pub struct StartSessionOpts {
    pub branch: Option<String>,
    pub cwd: Option<PathBuf>,
    /// Switch the active tmux client to the new session once it runs.
    pub switch: bool,
    /// Who starts the session (e.g. `issue/42`). If a session with this
    /// owner exists whose directory is there, it is returned instead of
    /// starting another.
    pub owner: Option<Owner>,
}

impl StartSessionOpts {
    pub fn branch(mut self, branch: impl Into<String>) -> Self {
        self.branch = Some(branch.into());
        self
    }

    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn switch(mut self, switch: bool) -> Self {
        self.switch = switch;
        self
    }

    pub fn owner(mut self, owner: impl Into<Owner>) -> Self {
        self.owner = Some(owner.into());
        self
    }
}

#[derive(Debug)]
pub struct StartSessionOutput {
    pub session: Session,
    /// False when an existing session with the same owner was returned.
    pub created: bool,
}

/// The characters of an ID of a session.
const ID_ALPHABET: [char; 36] = [
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i',
    'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's', 't', 'u', 'v', 'w', 'x', 'y', 'z',
];

/// A new ID for a session: 21 random characters of [`ID_ALPHABET`].
pub fn new_session_id() -> SessionId {
    SessionId::from(nanoid!(21, &ID_ALPHABET))
}

#[tracing::instrument(skip_all, fields(prompt))]
pub(in crate::client) async fn start_session<C: Context>(
    ctx: &C,
    prompt: &str,
    opts: StartSessionOpts,
) -> Result<StartSessionOutput, StartSessionError> {
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| StartSessionError::NotLoaded {
            reason: error.reason,
        })?;
    if let Some(owner) = &opts.owner
        && let Some(session) = run.sessions.by_owner(owner)
    {
        return Ok(StartSessionOutput {
            session: session.clone(),
            created: false,
        });
    }

    // The old factory alone does this, by itself.
    let made = make_worktree(ctx, prompt, opts)?;
    start(&mut run, made, AskedBy::Nobody).await
}

/// A worktree that was made for a session, which starts in it.
#[derive(Debug)]
pub struct MadeWorktree {
    directory: PathBuf,
    branch: String,
    prompt: String,
    source_branch: Option<String>,
    opts: StartSessionOpts,
}

impl MadeWorktree {
    pub fn directory(&self) -> &Path {
        &self.directory
    }
}

pub(in crate::client) fn make_worktree<C: Context>(
    ctx: &C,
    prompt: &str,
    opts: StartSessionOpts,
) -> Result<MadeWorktree, StartSessionError> {
    let worktrees = ctx
        .worktrees()
        .map_err(|_| StartSessionError::GitRequired)?;
    let source_branch = ctx.git().ok().and_then(|git| git.current_branch().ok());
    let create_opts = CreateOpts {
        current_worktree: opts.cwd.as_deref(),
        source_branch: source_branch.as_deref(),
        on_conflict: ctx.config().branch.on_conflict,
    };
    let worktree = match &opts.branch {
        Some(branch) => worktrees.create_from_branch(branch, create_opts),
        None => worktrees.create_from_prompt(prompt, create_opts),
    }
    .map_err(|error| StartSessionError::WorktreeFailed {
        reason: error.to_string(),
    })?;
    Ok(MadeWorktree {
        directory: worktree.path,
        branch: worktree.branch,
        prompt: prompt.to_owned(),
        source_branch,
        opts,
    })
}

pub(in crate::client) async fn start_in_worktree<C: Context>(
    ctx: &C,
    made: MadeWorktree,
    asked_by: AskedBy,
) -> Result<StartSessionOutput, StartSessionError> {
    let mut run = Run::load(ctx)
        .await
        .map_err(|error| StartSessionError::NotLoaded {
            reason: error.reason,
        })?;
    start(&mut run, made, asked_by).await
}

async fn start<C: Context>(
    run: &mut Run<'_, C>,
    made: MadeWorktree,
    asked_by: AskedBy,
) -> Result<StartSessionOutput, StartSessionError> {
    let request = Request::Start(Box::new(StartSession {
        id: new_session_id(),
        called: Called::AfterDirectory,
        directory: made.directory,
        branch: made.branch,
        prompt: made.prompt,
        source_path: made.opts.cwd,
        source_branch: made.source_branch,
        owner: made.opts.owner,
        first: None,
        show: made.opts.switch.then_some(Show::LastUsed),
        asked_by,
    }));
    match run.ask(request).await {
        Ok(Answer::Started(Ok(session))) => Ok(StartSessionOutput {
            session,
            created: true,
        }),
        Ok(Answer::Started(Err(error))) => Err(StartSessionError::Refused { error }),
        Ok(answer) => Err(StartSessionError::NotAnswered {
            reason: NotAnswered::other(&answer).reason,
        }),
        Err(error) => Err(StartSessionError::NotAnswered {
            reason: error.reason,
        }),
    }
}

/// The session started with `owner` whose directory is there, if any.
pub(in crate::client) async fn find_by_owner<C: Context>(
    ctx: &C,
    owner: &Owner,
) -> Result<Option<Session>, StartSessionError> {
    let run = Run::load(ctx)
        .await
        .map_err(|error| StartSessionError::NotLoaded {
            reason: error.reason,
        })?;
    Ok(run.sessions.by_owner(owner).cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_id_is_21_lowercase_letters_and_digits() {
        let a = new_session_id();
        let b = new_session_id();

        assert_eq!(a.as_str().len(), 21);
        assert!(
            a.as_str()
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        );
        assert_ne!(a, b);
    }
}
