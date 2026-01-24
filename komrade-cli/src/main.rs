mod cmd;
mod log;
mod prompt;
mod table;

use clap::{Parser, Subcommand};
use komrade_core::{
    ClientError, InitError, OpenSessionError, PruneSessionsError, RegistryError,
    RemoveSessionError, StartSessionError, config::ConfigError,
};
use komrade_tmux::TmuxError;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum Error {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Init(#[from] InitError),
    #[error(transparent)]
    Tmux(#[from] TmuxError),
    #[error(transparent)]
    Registry(#[from] RegistryError),
    #[error(transparent)]
    StartSession(#[from] StartSessionError),
    #[error(transparent)]
    RemoveSession(#[from] RemoveSessionError),
    #[error(transparent)]
    PruneSessions(#[from] PruneSessionsError),
    #[error(transparent)]
    OpenSession(#[from] OpenSessionError),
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
        args: cmd::InitArgs,
    },
    /// Start a new worktree with smart branch naming
    Start {
        #[command(flatten)]
        args: cmd::StartArgs,
    },
    /// List all sessions
    List {
        #[command(flatten)]
        args: cmd::ListArgs,
    },
    /// Show all sessions as a tree based on origin relationships
    Tree {
        #[command(flatten)]
        args: cmd::TreeArgs,
    },
    /// Remove stale session entries whose worktrees no longer exist
    Prune {
        #[command(flatten)]
        args: cmd::PruneArgs,
    },
    /// Remove a session and its associated worktree
    Rm {
        #[command(flatten)]
        args: cmd::RmArgs,
    },
    /// Open a session in a tmux window (or switch to it if already open)
    Open {
        #[command(flatten)]
        args: cmd::OpenArgs,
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
        args: cmd::ConfigViewArgs,
    },
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    log::init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Init { args } => {
            cmd::init(args)?;
        }
        Commands::Start { args } => {
            cmd::start(args)?;
        }
        Commands::List { args } => {
            cmd::list(args)?;
        }
        Commands::Tree { args } => {
            cmd::tree(args)?;
        }
        Commands::Prune { args } => {
            cmd::prune(args)?;
        }
        Commands::Rm { args } => {
            cmd::rm(args)?;
        }
        Commands::Open { args } => {
            cmd::open(args)?;
        }
        Commands::Config { command } => match command {
            ConfigCommands::View { args } => {
                cmd::view(args)?;
            }
        },
    }

    Ok(())
}
