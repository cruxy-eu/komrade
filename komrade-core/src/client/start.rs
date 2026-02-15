use std::path::PathBuf;

use crate::client::Context;
use crate::config::OnConflict;
use crate::prelude::*;
use komrade_tmux::Window;

#[derive(thiserror::Error, Debug)]
pub enum StartSessionError {
    #[error("Failed to create branch")]
    BranchFailed,
    #[error("Failed to create worktree")]
    WorktreeFailed,
    #[error("Failed to create session")]
    SessionFailed,
    #[error("This operation requires a git repository")]
    GitRequired,
    #[error("Failed to create window")]
    CreateWindowFailed,
    #[error("Failed to select window")]
    SelectWindowFailed,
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
    pub opened: bool,
}

#[tracing::instrument(skip_all, fields(prompt))]
pub fn start_session<C: Context>(
    ctx: &C,
    prompt: &str,
    opts: StartSessionOpts,
) -> Result<StartSessionOutput, StartSessionError> {
    let git = ctx.git().or_raise(|| StartSessionError::GitRequired)?;

    let current_branch = git.current_branch().ok();

    let on_conflict = if opts.branch.is_some() {
        ctx.config().branch.on_conflict
    } else {
        OnConflict::Suffix
    };

    // Create worktree
    let config = ctx.config();
    let worktree_manager = WorktreeManager::new(
        git,
        &config.worktree,
        &config.branch,
        config.config_dir.as_deref(),
    );
    let create_opts = CreateOpts {
        current_worktree: opts.cwd.as_deref(),
        source_branch: current_branch.as_deref(),
        on_conflict,
    };
    let worktree_result = if let Some(branch) = &opts.branch {
        worktree_manager.create_from_branch(branch, create_opts)
    } else {
        worktree_manager.create_from_prompt(prompt, create_opts)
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
    let session = builder.build();
    ctx.sessions()
        .save(&session)
        .or_raise(|| StartSessionError::SessionFailed)?;

    // Open window if requested
    let opened = if opts.open {
        if let Some(sw) = ctx.windows() {
            match sw.find_or_create_for_session(&session) {
                Ok((window, created)) => {
                    if !created {
                        let _ = window.select();
                    }
                    true
                }
                Err(e) => {
                    tracing::debug!(
                        session_id = %session.id,
                        error = %e,
                        "Failed to open window for session"
                    );
                    false
                }
            }
        } else {
            false
        }
    } else {
        false
    };

    Ok(StartSessionOutput { session, opened })
}
