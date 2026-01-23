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
        #[command(flatten)]
        args: commands::InitArgs,
    },
    /// Start a new worktree with smart branch naming
    Start {
        #[command(flatten)]
        args: commands::StartArgs,
    },
    /// List all sessions
    List,
    /// Show all sessions as a tree based on origin relationships
    Tree,
    /// Remove stale session entries whose worktrees no longer exist
    Prune {
        #[command(flatten)]
        args: commands::PruneArgs,
    },
    /// Remove a session and its associated worktree
    Rm {
        #[command(flatten)]
        args: commands::RmArgs,
    },
    /// Open a session in a tmux window (or switch to it if already open)
    Open {
        #[command(flatten)]
        args: commands::OpenArgs,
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
        #[command(flatten)]
        args: commands::ConfigViewArgs,
    },
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    log::init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Init { args } => {
            commands::init(args)?;
        }
        Commands::Start { args } => {
            commands::start(args)?;
        }
        Commands::List => {
            commands::list()?;
        }
        Commands::Tree => {
            commands::tree()?;
        }
        Commands::Prune { args } => {
            commands::prune(args)?;
        }
        Commands::Rm { args } => {
            commands::rm(args)?;
        }
        Commands::Open { args } => {
            commands::open(args)?;
        }
        Commands::Config { command } => match command {
            ConfigCommands::View { args } => {
                commands::view(args)?;
            }
        },
    }

    Ok(())
}
