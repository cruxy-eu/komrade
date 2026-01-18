mod commands;
mod log;
mod table;

use clap::{Parser, Subcommand};
use komrade_core::{
    branch::BranchNameBuilder,
    config::ConfigError,
    git::{GitBackend, GitError, GitoxideBackend},
    worktree::{expand_path, SessionManager, StartOptions, WorktreeError},
    ConfigResolver, Registry, RegistryError,
};
use komrade_tmux::{TmuxError, TmuxWindow};
use thiserror::Error;
use tracing::info;

#[derive(Error, Debug)]
pub enum Error {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Worktree(#[from] WorktreeError),
    #[error(transparent)]
    Tmux(#[from] TmuxError),
    #[error(transparent)]
    Registry(#[from] RegistryError),
}

#[derive(Parser)]
#[command(name = "komrade")]
#[command(about = "Git worktree manager with smart branch naming and tmux integration")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Start a new worktree with smart branch naming
    Start {
        /// Description for the branch (e.g., "fixing api login-bug")
        #[arg(required = true, num_args = 1..)]
        description: Vec<String>,

        /// Override the branch name entirely
        #[arg(short, long)]
        branch: Option<String>,

        /// Path to config file
        #[arg(short, long)]
        config: Option<std::path::PathBuf>,

        /// Skip tmux window creation
        #[arg(long)]
        no_tmux: bool,
    },
    /// List all sessions
    List,
    /// Show all sessions as a tree based on origin relationships
    Tree,
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    log::init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Start {
            description,
            branch,
            config,
            no_tmux,
        } => {
            start_worktree(description, branch, config, no_tmux).await?;
        }
        Commands::List => {
            commands::list_sessions()?;
        }
        Commands::Tree => {
            commands::tree_sessions()?;
        }
    }

    Ok(())
}

async fn start_worktree(
    description: Vec<String>,
    branch_override: Option<String>,
    config_path: Option<std::path::PathBuf>,
    no_tmux: bool,
) -> Result<(), Error> {
    let config = ConfigResolver::load(config_path)?;
    let input = description.join(" ");

    info!("Starting worktree with description: {}", input);

    let (branch_name, worktree_dir_name) = if let Some(branch) = branch_override {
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
    let session_manager = SessionManager::new(git);

    let session = session_manager.start(StartOptions {
        branch_name: &branch_name,
        dir_name: &worktree_dir_name,
        prompt: &input,
        config: Some(&config.worktree),
        config_dir: config.config_dir.as_deref(),
        current_session: current_dir.as_deref(),
        source_branch: current_branch.as_deref(),
    })?;

    // Register session in central registry
    let registry = Registry::new()?;
    registry.save(&session)?;
    info!("Registered session {} in registry", session.short_id());

    println!("Created session at: {}", session.path.display());
    println!("Session ID: {}", session.short_id());

    if !no_tmux && TmuxWindow::is_inside_tmux() {
        let tmux = TmuxWindow::new(&config.tmux);
        tmux.create(&branch_name, &session.path)?;
        println!("Created tmux window: {}", branch_name);
    } else if !no_tmux {
        println!("Not inside tmux session, skipping window creation");
    }

    Ok(())
}
