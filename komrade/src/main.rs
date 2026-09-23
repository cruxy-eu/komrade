mod cmd;
mod fmt;
mod log;
mod prompt;

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use cmd::CmdError;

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
    #[command(alias = "ls")]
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
    /// Run the komrade daemon: the API server and, optionally, the console
    Daemon {
        #[command(flatten)]
        args: cmd::DaemonArgs,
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

fn run(result: std::result::Result<(), komrade_machine::prelude::Exn<CmdError>>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:?}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();

    match cli.command {
        Commands::Daemon { .. } => komrade_logging::init(),
        _ => log::init(),
    }

    match cli.command {
        Commands::Init { args } => run(cmd::init(args)),
        Commands::Start { args } => run(cmd::start(args)),
        Commands::List { args } => run(cmd::list(args).await),
        Commands::Tree { args } => run(cmd::tree(args)),
        Commands::Prune { args } => run(cmd::prune(args)),
        Commands::Rm { args } => run(cmd::rm(args)),
        Commands::Open { args } => run(cmd::open(args)),
        Commands::Daemon { args } => run(cmd::daemon(args).await),
        Commands::Config { command } => match command {
            ConfigCommands::View { args } => run(cmd::view(args)),
        },
    }
}
