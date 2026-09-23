//! Start command - creates a new session with worktree.

use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use clap::Args;
use komrade_machine::StartSessionOpts;
use komrade_machine::prelude::*;

/// Arguments for the start command.
#[derive(Args)]
pub struct StartArgs {
    /// Description for the branch (e.g., "fixing api login-bug")
    #[arg(required = true, num_args = 1..)]
    pub description: Vec<String>,

    /// Override the branch name entirely
    #[arg(short, long)]
    pub branch: Option<String>,

    /// Skip tmux window creation
    #[arg(long)]
    pub no_tmux: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for StartArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

/// Execute the start command.
#[tracing::instrument(skip_all)]
pub fn start(args: StartArgs) -> Result<(), CmdError> {
    let prompt = args.description.join(" ");
    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;

    let mut opts = StartSessionOpts::default();
    if let Some(branch) = args.branch {
        opts = opts.branch(branch);
    }
    if let Ok(cwd) = std::env::current_dir() {
        opts = opts.cwd(cwd);
    }
    // Pass --no-tmux flag as inverted open option
    opts = opts.open(!args.no_tmux);

    let output = client
        .start_session(&prompt, opts)
        .or_raise(|| CmdError::failed("Failed to start session"))?;

    println!("Created session at: {}", output.session.path.display());
    println!("Session ID: {}", output.session.short_id());
    println!("PTY socket: {}", output.session.resolve_pty_socket());

    Ok(())
}
