use clap::{Parser, Subcommand};
use komrade_core::{
    branch::BranchNameBuilder,
    config::{Config, ConfigError},
    git::{GitBackend, GitError, GitoxideBackend},
    tmux::{Tmux, TmuxError},
    worktree::{WorktreeError, WorktreeManager},
};
use thiserror::Error;
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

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
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer())
        .with(tracing_subscriber::EnvFilter::from_default_env())
        .init();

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
    }

    Ok(())
}

async fn start_worktree(
    description: Vec<String>,
    branch_override: Option<String>,
    config_path: Option<std::path::PathBuf>,
    no_tmux: bool,
) -> Result<(), Error> {
    let config = match config_path {
        Some(path) => path.try_into()?,
        None => Config::load()?,
    };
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

    let git: Box<dyn GitBackend> = Box::new(GitoxideBackend::open_current_dir()?);
    let worktree_manager = WorktreeManager::new(git);

    let worktree_path = worktree_manager.create(&branch_name, &worktree_dir_name)?;
    println!("Created worktree at: {}", worktree_path.display());

    if !no_tmux && Tmux::is_inside_tmux() {
        let tmux = Tmux::new(&config.tmux);
        tmux.create_window(&branch_name, &worktree_path)?;
        println!("Created tmux window: {}", branch_name);
    } else if !no_tmux {
        println!("Not inside tmux session, skipping window creation");
    }

    Ok(())
}
