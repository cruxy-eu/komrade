use crate::client::{Context, SessionConfirmFn};
use crate::lobby::{Bulletin, Lobby};
use crate::prelude::*;
use chrono::{DateTime, FixedOffset};
use komrade_pty::{Pty, PtyBackend, PtyName};

#[derive(thiserror::Error, Debug)]
pub enum RemoveSessionError {
    #[error("No session found matching '{0}'")]
    NotFound(String),
    #[error("Multiple sessions match '{0}'")]
    Ambiguous(String, Vec<Session>),
    #[error("Removal cancelled")]
    Cancelled,
    #[error("Session has uncommitted changes. Use --force to remove anyway.")]
    UncommittedChanges,
    #[error("Session has unpushed commits. Use --force to remove anyway.")]
    UnpushedCommits,
    #[error("Failed to remove worktree")]
    WorktreeFailed,
    #[error("This operation requires a git repository")]
    GitRequired,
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

/// Where the user who removes a session is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Caller {
    /// In no PTY session, or one komrade cannot name.
    #[default]
    Elsewhere,
    /// In the PTY session called `session`, at `now`. When that is the
    /// session being removed, its clients go to `lobby` before it ends, so
    /// the terminal stays open.
    InSession {
        session: PtyName,
        lobby: Lobby,
        now: DateTime<FixedOffset>,
    },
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

    pub fn confirm<F: FnOnce(&RemoveSessionInfo) -> bool + 'static>(mut self, f: F) -> Self {
        self.confirm = Some(Box::new(f));
        self
    }
}

#[derive(Debug)]
pub struct RemoveSessionOutput {
    pub session: Session,
}

#[tracing::instrument(skip_all, fields(query))]
pub fn remove_session<C: Context>(
    ctx: &C,
    query: &str,
    opts: RemoveSessionOpts,
) -> Result<RemoveSessionOutput, RemoveSessionError> {
    // Find session
    let session = match ctx.sessions().find_one(query) {
        Ok(s) => s,
        Err(e) => match &*e {
            RegistryError::NotFound(q) => bail!(RemoveSessionError::NotFound(q.clone())),
            RegistryError::Ambiguous(q, sessions) => {
                bail!(RemoveSessionError::Ambiguous(q.clone(), sessions.clone()))
            }
            _ => bail!(RemoveSessionError::WorktreeFailed),
        },
    };

    // Confirmation
    if let Some(confirm) = opts.confirm {
        let info = RemoveSessionInfo {
            session: (&session).into(),
        };
        if !confirm(&info) {
            bail!(RemoveSessionError::Cancelled);
        }
    }

    // Check worktree status and remove (skip for stale sessions)
    if !session.is_stale() {
        let git = ctx.git().or_raise(|| RemoveSessionError::GitRequired)?;

        if !opts.force {
            let has_uncommitted = git
                .has_uncommitted_changes(&session.path)
                .or_raise(|| RemoveSessionError::WorktreeFailed)?;
            if has_uncommitted {
                bail!(RemoveSessionError::UncommittedChanges);
            }

            let has_unpushed = git
                .has_unpushed_commits(&session.path)
                .or_raise(|| RemoveSessionError::WorktreeFailed)?;
            if has_unpushed {
                bail!(RemoveSessionError::UnpushedCommits);
            }
        }

        if let Err(e) = git.remove_worktree(&session.path, opts.force) {
            if !opts.force {
                return Err(e).or_raise(|| RemoveSessionError::WorktreeFailed);
            }
            // Worktree broken — remove directory and prune stale metadata
            if session.path.exists() {
                std::fs::remove_dir_all(&session.path)
                    .or_raise(|| RemoveSessionError::WorktreeFailed)?;
            }
            git.prune_worktrees()
                .or_raise(|| RemoveSessionError::WorktreeFailed)?;
        }
    }

    // Remove from registry
    ctx.sessions()
        .remove(&session.id)
        .or_raise(|| RemoveSessionError::WorktreeFailed)?;

    // Last, because the caller may be running inside this session: a
    // komrade that dies with it has already cleaned up.
    if let Some(pty_backend) = ctx.pty()
        && let Ok(pty) = pty_backend.connect(&session.pty_name())
    {
        if let Caller::InSession {
            session: here,
            lobby,
            now,
        } = &opts.caller
            && here == pty.name()
        {
            let bulletin = Bulletin::of_removal(pty.name(), *now, started_on_the_day_of(ctx, *now));
            send_to_lobby(pty_backend, &pty, lobby, &bulletin);
        }
        if let Err(e) = pty.kill() {
            tracing::debug!(
                session_id = %session.id,
                error = %e,
                "Failed to kill PTY process"
            );
        }
    }

    Ok(RemoveSessionOutput { session })
}

/// How many of the sessions in the registry were started on the day of
/// `now`, where the user is.
fn started_on_the_day_of<C: Context>(ctx: &C, now: DateTime<FixedOffset>) -> usize {
    let today = now.date_naive();
    ctx.sessions()
        .list(ListOpts::new())
        .map(|sessions| {
            sessions
                .iter()
                .filter(|s| s.created_at.with_timezone(now.offset()).date_naive() == today)
                .count()
        })
        .unwrap_or(0)
}

/// Send the clients of `removed` to the lobby, starting it when it is not
/// there, with `bulletin` on its status line. When that fails the session
/// still ends, and the terminal closes with it, as it would without a lobby.
fn send_to_lobby<B: PtyBackend>(backend: &B, removed: &B::Pty, lobby: &Lobby, bulletin: &Bulletin) {
    let name = Lobby::name();
    let entered = match backend.connect(&name) {
        Ok(pty) => Ok(pty),
        Err(_) => backend.spawn(&lobby.command, &name, &lobby.cwd),
    };
    let pty = match entered {
        Ok(pty) => pty,
        Err(error) => {
            tracing::warn!(%error, "could not start the lobby");
            return;
        }
    };
    if let Err(error) = pty.announce(&bulletin.lines) {
        tracing::debug!(%error, "could not announce the removal in the lobby");
    }
    if let Err(error) = removed.send_clients_to(&name) {
        tracing::warn!(%error, "could not send the clients of a removed session to the lobby");
    }
}
