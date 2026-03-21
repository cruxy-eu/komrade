use std::path::PathBuf;

use crate::client::Context;
use crate::prelude::*;
use crate::window::WindowPtyExt;
use komrade_pty::{Pty, PtyBackend};

#[derive(thiserror::Error, Debug)]
pub enum StartSessionError {
    #[error("Failed to create worktree")]
    WorktreeFailed,
    #[error("Failed to create session")]
    SessionFailed,
    #[error("This operation requires a git repository")]
    GitRequired,
    #[error("Failed to create window")]
    OpenWindowFailed,
    #[error("Failed to spawn process")]
    SpawnProcessFailed,
}

pub struct StartSessionOpts {
    pub branch: Option<String>,
    pub cwd: Option<PathBuf>,
    pub open: bool,
}

impl Default for StartSessionOpts {
    fn default() -> Self {
        Self {
            branch: None,
            cwd: None,
            open: true,
        }
    }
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

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
}

#[derive(Debug)]
pub struct StartSessionOutput {
    pub session: Session,
}

#[tracing::instrument(skip_all, fields(prompt))]
pub fn start_session<C: Context>(
    ctx: &C,
    prompt: &str,
    opts: StartSessionOpts,
) -> Result<StartSessionOutput, StartSessionError> {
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
    let mut session = builder.build();
    ctx.sessions()
        .save(&session)
        .or_raise(|| StartSessionError::SessionFailed)?;

    // Spawn process via PTY backend
    let pty_handle =
        try_spawn_pty(ctx, &session).or_raise(|| StartSessionError::SpawnProcessFailed)?;

    // Persist the actual PTY socket path on the session
    session.pty_socket = Some(pty_handle.socket().clone());
    ctx.sessions()
        .save(&session)
        .or_raise(|| StartSessionError::SessionFailed)?;

    // Open window if requested
    if opts.open {
        try_open_window(ctx, &session, &pty_handle)
            .or_raise(|| StartSessionError::OpenWindowFailed)?;
    }

    Ok(StartSessionOutput { session })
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
    let cmd = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    pty_backend
        .spawn(&cmd, &session.resolve_pty_socket(), &session.path)
        .or_raise(|| SpawnPtyError::SpawnFailed)
}

#[derive(thiserror::Error, Debug)]
pub enum OpenWindowError {
    #[error("Windows not available")]
    Unavailable,
    #[error("Failed to create window")]
    CreateFailed,
    #[error("Failed to attach PTY to window")]
    AttachPtyFailed,
}

fn try_open_window<C: Context>(
    ctx: &C,
    session: &Session,
    pty: &<C::Pty as PtyBackend>::Pty,
) -> Result<(), OpenWindowError> {
    let sw = ctx.windows().ok_or_raise(|| OpenWindowError::Unavailable)?;
    let result = sw
        .find_or_create_for_session(session)
        .or_raise(|| OpenWindowError::CreateFailed)?;
    let window = result.into_window();
    window
        .attach_pty(pty)
        .or_raise(|| OpenWindowError::AttachPtyFailed)?;
    Ok(())
}
