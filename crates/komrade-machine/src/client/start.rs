use std::path::PathBuf;

use crate::client::Context;
use crate::prelude::*;
use komrade_pty::{Pty, PtyBackend, PtyName, SpawnOpts};

#[derive(thiserror::Error, Debug)]
pub enum StartSessionError {
    #[error("Failed to create worktree")]
    WorktreeFailed,
    #[error("Failed to create session")]
    SessionFailed,
    #[error("This operation requires a git repository")]
    GitRequired,
    #[error("Failed to switch to the session")]
    SwitchFailed,
    #[error("Failed to spawn process")]
    SpawnProcessFailed,
}

#[derive(Default)]
pub struct StartSessionOpts {
    pub branch: Option<String>,
    pub cwd: Option<PathBuf>,
    /// Switch the active tmux client to the new session once it runs.
    pub switch: bool,
    /// An opaque key naming who starts the session (e.g. `issue/42`). If a
    /// live session with this owner exists, it is returned instead of
    /// starting another.
    pub owner: Option<String>,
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

    pub fn owner(mut self, owner: impl Into<String>) -> Self {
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

#[tracing::instrument(skip_all, fields(prompt))]
pub fn start_session<C: Context>(
    ctx: &C,
    prompt: &str,
    opts: StartSessionOpts,
) -> Result<StartSessionOutput, StartSessionError> {
    if let Some(owner) = &opts.owner
        && let Some(session) = find_by_owner(ctx, owner)?
    {
        return Ok(StartSessionOutput {
            session,
            created: false,
        });
    }

    let worktrees = ctx
        .worktrees()
        .or_raise(|| StartSessionError::GitRequired)?;
    let current_branch = ctx.git().ok().and_then(|g| g.current_branch().ok());

    let create_opts = CreateOpts {
        current_worktree: opts.cwd.as_deref(),
        source_branch: current_branch.as_deref(),
        on_conflict: ctx.config().branch.on_conflict,
    };

    let worktree_result = if let Some(branch) = &opts.branch {
        worktrees.create_from_branch(branch, create_opts)
    } else {
        worktrees.create_from_prompt(prompt, create_opts)
    }
    .or_raise(|| StartSessionError::WorktreeFailed)?;

    // Save session
    let mut builder = Session::builder()
        .path(worktree_result.path.clone())
        .branch(worktree_result.branch.clone())
        .prompt(prompt);
    if let Some(cwd) = &opts.cwd {
        builder = builder.source_path(cwd.clone());
    }
    if let Some(ref branch) = current_branch {
        builder = builder.source_branch(branch.clone());
    }
    if let Some(owner) = &opts.owner {
        builder = builder.owner(owner.clone());
    }
    let mut session = builder.build();
    ctx.sessions()
        .save(&session)
        .or_raise(|| StartSessionError::SessionFailed)?;

    let pty = try_spawn_pty(ctx, &session).or_raise(|| StartSessionError::SpawnProcessFailed)?;

    session.pty_name = Some(pty.name().clone());
    ctx.sessions()
        .save(&session)
        .or_raise(|| StartSessionError::SessionFailed)?;

    if opts.switch {
        pty.switch_to()
            .or_raise(|| StartSessionError::SwitchFailed)?;
    }

    Ok(StartSessionOutput {
        session,
        created: true,
    })
}

/// The live (non-stale) session started with `owner`, if any.
pub(in crate::client) fn find_by_owner<C: Context>(
    ctx: &C,
    owner: &str,
) -> Result<Option<Session>, StartSessionError> {
    let sessions = ctx
        .sessions()
        .list(ListOpts::new())
        .or_raise(|| StartSessionError::SessionFailed)?;
    Ok(sessions
        .into_iter()
        .find(|s| s.owner.as_deref() == Some(owner) && !s.is_stale()))
}

#[derive(thiserror::Error, Debug)]
pub enum SpawnPtyError {
    #[error("PTY backend not available")]
    Unavailable,
    #[error("Failed to spawn PTY process")]
    SpawnFailed,
}

fn try_spawn_pty<C: Context>(
    ctx: &C,
    session: &Session,
) -> Result<<C::Pty as PtyBackend>::Pty, SpawnPtyError> {
    let pty_backend = ctx.pty().ok_or_raise(|| SpawnPtyError::Unavailable)?;
    let name = free_pty_name(pty_backend, &session.default_pty_name());
    let opts = SpawnOpts::default().color(ctx.config().projects.color_of(&session.path));
    pty_backend
        .spawn_shell(&name, &session.path, opts)
        .or_raise(|| SpawnPtyError::SpawnFailed)
}

/// `base`, or `base-2`, `base-3`, … if a PTY with that name already runs (for
/// example another repo's worktree with the same directory name).
pub(crate) fn free_pty_name<B: PtyBackend>(backend: &B, base: &PtyName) -> PtyName {
    let mut name = base.clone();
    let mut suffix = 2;
    while backend.connect(&name).is_ok() {
        name = PtyName::new(format!("{base}-{suffix}"));
        suffix += 1;
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_pty::MockPtyBackend;

    #[test]
    fn free_pty_name_is_the_base_when_unused() {
        let backend = MockPtyBackend::new();
        let base = PtyName::new("fix-login");
        assert_eq!(free_pty_name(&backend, &base), base);
    }

    #[test]
    fn free_pty_name_suffixes_taken_names() {
        let backend = MockPtyBackend::new()
            .with_alive("fix-login")
            .with_alive("fix-login-2");
        assert_eq!(
            free_pty_name(&backend, &PtyName::new("fix-login")),
            PtyName::new("fix-login-3")
        );
    }
}
