mod commands;
mod log;
mod prompt;
mod table;

use clap::{Parser, Subcommand};
use komrade_core::{ClientError, RegistryError, RemoveSessionError, StartSessionError, config::ConfigError};
use komrade_tmux::TmuxError;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum Error {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Tmux(#[from] TmuxError),
    #[error(transparent)]
    Registry(#[from] RegistryError),
    #[error(transparent)]
    StartSession(#[from] StartSessionError),
    #[error(transparent)]
    RemoveSession(#[from] RemoveSessionError),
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
    /// Initialize a new .komrade.toml configuration file
    Init {
        /// Overwrite existing config file
        #[arg(short, long)]
        force: bool,
    },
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
        /// Session query (id, directory name, branch, or prompt words)
        #[arg(required = true, num_args = 1..)]
        query: Vec<String>,

        /// Skip confirmation prompt
        #[arg(short = 'y', long)]
        yes: bool,

        /// Force removal even with uncommitted or unpushed changes
        #[arg(short, long)]
        force: bool,
    },
    /// Open a session in a tmux window (or switch to it if already open)
    Open {
        /// Session query (id, directory name, branch, or prompt word)
        query: String,
    },
    /// Manage configuration
    Config {
        #[command(subcommand)]
        command: ConfigCommands,
    },
}

#[derive(Subcommand)]
enum ConfigCommands {
    /// View the current merged configuration
    View {
        /// Path to config file
        #[arg(short, long)]
        config: Option<std::path::PathBuf>,
    },
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    log::init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Init { force } => {
            commands::init(force)?;
        }
        Commands::Start {
            description,
            branch,
            config,
            no_tmux,
        } => {
            commands::start(commands::StartArgs {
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
        Commands::Rm { query, yes, force } => {
            commands::remove_session_cmd(query, yes, force)?;
        }
        Commands::Open { query } => {
            commands::open_session(&query)?;
        }
        Commands::Config { command } => match command {
            ConfigCommands::View { config } => {
                commands::view_config(config)?;
            }
        },
    }

    Ok(())
}
