use std::path::PathBuf;

use crate::{config::OnConflict, git::GitError, prelude::*};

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
    #[error("This operation requires tmux")]
    TmuxRequired,
    #[error("Failed to open window")]
    OpenWindowFailed,
}

/// Options for starting a new session.
pub struct StartSessionOpts {
    /// Override the branch name
    pub branch: Option<String>,
    /// Current working directory (used to determine source worktree)
    pub cwd: Option<PathBuf>,
    /// Whether to open a tmux window for the session (default: true)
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

/// Output from starting a session.
#[derive(Debug)]
pub struct StartSessionOutput {
    /// The created session
    pub session: Session,
    /// Whether a tmux window was opened for the session
    pub opened: bool,
}

#[tracing::instrument(skip_all, fields(prompt))]
pub fn start_session<C: Context>(
    ctx: &C,
    prompt: &str,
    opts: StartSessionOpts,
) -> Result<StartSessionOutput, StartSessionError> {
    let git = ctx.git().or_raise(|| StartSessionError::GitRequired)?;

    // TODO MOVE THIS BRANCH SHIT TO WORKTREE MANAGER
    let explicit_branch = opts.branch.is_some();
    let (mut branch_name, mut dir_name) = if let Some(branch) = opts.branch.clone() {
        let dir = branch.replace('/', "-");
        (branch, dir)
    } else {
        let mut builder = crate::branch::BranchNameBuilder::new(&ctx.config().branch);
        builder.parse_input(prompt);
        (builder.build(), builder.worktree_dir_name())
    };

    let current_branch = git.current_branch().ok();

    // Handle branch conflicts
    // When branch is auto-generated (not explicit), always use suffix to find unique name
    // When branch is explicitly specified, use the configured on_conflict behavior
    let branch_exists = git
        .branch_exists(&branch_name)
        .or_raise(|| StartSessionError::BranchFailed)?;

    if branch_exists {
        let conflict_strategy = if explicit_branch {
            ctx.config().branch.on_conflict
        } else {
            OnConflict::Suffix
        };

        match conflict_strategy {
            OnConflict::Error => {
                return Err(GitError::BranchExists(branch_name.clone()))
                    .or_raise(|| StartSessionError::BranchFailed);
            }
            OnConflict::Reuse => {
                // TODO avoid listing sessions
                let sessions = ctx
                    .sessions()
                    .list(ListOpts::new())
                    .or_raise(|| StartSessionError::SessionFailed)?;
                if let Some(existing) = sessions.iter().find(|s| s.branch == branch_name) {
                    return Ok(StartSessionOutput {
                        session: existing.clone(),
                        config: ctx.config().clone(),
                        opened: false,
                    });
                }
            }
            OnConflict::Suffix => {
                let base_branch = branch_name.clone();
                let base_dir = dir_name.clone();
                let mut suffix = 2;
                loop {
                    let exists = git
                        .branch_exists(&branch_name)
                        .or_raise(|| StartSessionError::BranchFailed)?;
                    if !exists {
                        break;
                    }
                    branch_name = format!("{}-{}", base_branch, suffix);
                    dir_name = format!("{}-{}", base_dir, suffix);
                    suffix += 1;
                    if suffix > 100 {
                        return Err(GitError::BranchExists(format!(
                            "{} (too many conflicts)",
                            base_branch
                        )))
                        .or_raise(|| StartSessionError::BranchFailed);
                    }
                }
            }
        }
    }

    // Create worktree
    let worktree_manager = WorktreeManager::new(
        git,
        &self.config.worktree,
        self.config.config_dir.as_deref(),
    );
    let worktree_result = worktree_manager
        .create(
            &branch_name,
            &dir_name,
            CreateOptions {
                current_worktree: opts.cwd.as_deref(),
                source_branch: current_branch.as_deref(),
            },
        )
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
    self.registry
        .save(&session)
        .or_raise(|| StartSessionError::SessionFailed)?;

    // Open tmux window if requested and tmux is available
    if opts.open {
        let tmux = self
            .require_tmux()
            .or_raise(StartSessionError::TmuxRequired)?;

        // Find or create tmux window for this session
        let (window, created) = tmux
            .find_or_create_for_session(&session)
            .map_err(OpenSessionError::TmuxFailed)?;

        // If window already existed, switch to it
        if !created {
            window.open().map_err(OpenSessionError::TmuxFailed)?;
        }
        .or_raise(StartSessionError::OpenWindowFailed)
    }
    let opened = false;
    // TODO implement
    // let opened = if opts.open {
    //     if let Some(ref tmux) = ctx.windows() {
    //         match tmux.create_for_session(&session) {
    //             Ok(_window) => true,
    //             Err(e) => {
    //                 tracing::debug!(
    //                     session_id = %session.id,
    //                     error = %e,
    //                     "Failed to create tmux window for session"
    //                 );
    //                 false
    //             }
    //         }
    //     } else {
    //         false
    //     }
    // } else {
    //     false
    // };

    Ok(StartSessionOutput { session, opened })
}
