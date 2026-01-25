//! Start command - creates a new session with worktree.

use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::cmd::CmdError;
use clap::Args;
use komrade_core::prelude::*;
use komrade_core::StartSessionOpts;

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
    let client = args.client().or_raise(|| CmdError::failed("Failed to create client"))?;

    let mut opts = StartSessionOpts::default();
    if let Some(branch) = args.branch {
        opts = opts.branch(branch);
    }
    if let Some(cwd) = std::env::current_dir().ok() {
        opts = opts.cwd(cwd);
    }

    let output = match client.start_session(&prompt, opts) {
        Ok(o) => o,
        Err(e) => bail!(CmdError::failed(e.current_value().to_string())),
    };

    println!("Created session at: {}", output.session.path.display());
    println!("Session ID: {}", output.session.short_id());

    Ok(())
}
