//! Start command - creates a new session with worktree.

use crate::Error;
use komrade_core::{
    branch::BranchNameBuilder,
    expand_path,
    git::{GitBackend, GitoxideBackend},
    Registry, SessionService, StartSession, StartSessionInput, WorktreeManager,
};
use komrade_tmux::TmuxWindow;
use std::path::PathBuf;
use tracing::info;

/// Arguments for the start command.
pub struct StartArgs {
    pub description: Vec<String>,
    pub branch_override: Option<String>,
    pub config_path: Option<PathBuf>,
    pub no_tmux: bool,
}

/// Execute the start command.
pub fn start_session(args: StartArgs) -> Result<(), Error> {
    let config = komrade_core::ConfigResolver::load(args.config_path)?;
    let input = args.description.join(" ");

    info!("Starting session with description: {}", input);

    // Build branch name
    let (branch_name, worktree_dir_name) = if let Some(branch) = args.branch_override {
        let dir_name = branch.replace('/', "-");
        (branch, dir_name)
    } else {
        let mut builder = BranchNameBuilder::new(&config.branch);
        builder.parse_input(&input);
        (builder.build(), builder.worktree_dir_name())
    };

    info!("Branch name: {}", branch_name);
    info!("Worktree directory: {}", worktree_dir_name);

    // Open git repo from configured path or current directory
    let git = match (&config.worktree.repo, &config.config_dir) {
        (Some(repo_path), Some(config_dir)) => {
            let resolved = expand_path(repo_path, config_dir);
            info!("Using configured repo path: {}", resolved.display());
            GitoxideBackend::open(&resolved)?
        }
        _ => GitoxideBackend::open_current_dir()?,
    };
    let current_branch = git.current_branch().ok();
    let current_dir = std::env::current_dir().ok();

    // Set up domain services
    let worktree_manager = WorktreeManager::new(git);
    let registry = Registry::new()?;
    let session_service = SessionService::new(registry);

    // Execute the application service
    let start = StartSession::new(&worktree_manager, &session_service);
    let session = start.execute(StartSessionInput {
        branch_name: &branch_name,
        dir_name: &worktree_dir_name,
        prompt: &input,
        config: Some(&config.worktree),
        config_dir: config.config_dir.as_deref(),
        current_worktree: current_dir.as_deref(),
        source_branch: current_branch.as_deref(),
    })?;

    info!("Registered session {} in registry", session.short_id());

    println!("Created session at: {}", session.path.display());
    println!("Session ID: {}", session.short_id());

    // Handle tmux window creation
    if !args.no_tmux && TmuxWindow::is_inside_tmux() {
        let tmux = TmuxWindow::new(&config.tmux);
        tmux.create(&branch_name, &session.path)?;
        println!("Created tmux window: {}", branch_name);
    } else if !args.no_tmux {
        println!("Not inside tmux session, skipping window creation");
    }

    Ok(())
}
