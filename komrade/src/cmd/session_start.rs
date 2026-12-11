//! `komrade session start`: a worktree plus a tmux session, with no issue.

use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use clap::Args;
use komrade_machine::StartSessionOpts;
use komrade_machine::prelude::*;

/// Arguments for `komrade session start`.
#[derive(Args)]
pub struct SessionStartArgs {
    /// Description for the branch (e.g., "fixing api login-bug")
    #[arg(required = true, num_args = 1..)]
    pub description: Vec<String>,

    /// Override the branch name entirely
    #[arg(short, long)]
    pub branch: Option<String>,

    /// Switch to the new session's tmux session once it runs
    #[arg(long)]
    pub switch: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for SessionStartArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

/// Execute `komrade session start`.
#[tracing::instrument(skip_all)]
pub async fn session_start(args: SessionStartArgs) -> Result<(), CmdError> {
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
    opts = opts.switch(args.switch);

    let output = client
        .start_session(&prompt, opts)
        .await
        .or_raise(|| CmdError::failed("Failed to start session"))?;

    println!("Created session at: {}", output.session.path.display());
    println!("Session ID: {}", output.session.short_id());
    println!("tmux session: {}", output.session.terminal());

    Ok(())
}
