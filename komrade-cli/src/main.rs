mod commands;
mod log;
mod table;

use clap::{Parser, Subcommand};
use komrade_core::{
    config::ConfigError,
    git::GitError,
    RegistryError, SessionServiceError, StartSessionError, WorktreeError,
};
use komrade_tmux::TmuxError;
use thiserror::Error;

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
    #[error(transparent)]
    Session(#[from] SessionServiceError),
    #[error(transparent)]
    StartSession(#[from] StartSessionError),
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
    /// Remove stale session entries whose worktrees no longer exist
    Prune {
        /// Show what would be pruned without removing
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove a session and its associated worktree
    Rm {
        /// Session query (id, directory name, branch, or prompt word)
        query: String,

        /// Force removal even with uncommitted or unpushed changes
        #[arg(short, long)]
        force: bool,
    },
    /// Open a session in a tmux window (or switch to it if already open)
    Open {
        /// Session query (id, directory name, branch, or prompt word)
        query: String,
    },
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
            commands::start_session(commands::StartArgs {
                description,
                branch_override: branch,
                config_path: config,
                no_tmux,
            })?;
        }
        Commands::List => {
            commands::list_sessions()?;
        }
        Commands::Tree => {
            commands::tree_sessions()?;
        }
        Commands::Prune { dry_run } => {
            commands::prune_sessions(dry_run)?;
        }
        Commands::Rm { query, force } => {
            commands::remove_session(&query, force)?;
        }
        Commands::Open { query } => {
            commands::open_session(&query)?;
        }
    }

    Ok(())
}
