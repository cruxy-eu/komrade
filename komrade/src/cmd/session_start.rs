//! `komrade session start`: in a repository a worktree plus a tmux session, with no issue; elsewhere a tmux session in
//! the directory I am in.

use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::sessions::short_id;
use crate::cmd::tmux;
use clap::Args;
use komrade_machine::StartSessionOpts;
use komrade_machine::prelude::*;
use komrade_sessions_client::{OpenTerminal, StartSession, TerminalOf};
use std::path::{Path, PathBuf};

/// Arguments for `komrade session start`.
#[derive(Args)]
pub struct SessionStartArgs {
    /// Description for the branch (e.g., "fixing api login-bug"). Not needed outside a repository
    #[arg(num_args = 1..)]
    pub description: Vec<String>,

    /// Override the branch name entirely
    #[arg(short, long)]
    pub branch: Option<String>,

    /// Switch to the new session's tmux session once it runs
    #[arg(long)]
    pub switch: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,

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
    let here = std::env::current_dir()
        .or_raise(|| CmdError::failed("The directory you are in cannot be read"))?;
    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;
    if client.git().is_err() && !holds_repository(&here) {
        return start_in_directory(args, here).await;
    }
    if args.description.is_empty() {
        bail!(CmdError::failed(
            "Say what the session is for: its branch is named after it."
        ));
    }

    let mut opts = StartSessionOpts::default().cwd(here).switch(args.switch);
    if let Some(branch) = args.branch {
        opts = opts.branch(branch);
    }
    let output = client
        .start_session(&args.description.join(" "), opts)
        .await
        .or_raise(|| CmdError::failed("Failed to start session"))?;

    println!("Created session at: {}", output.session.path.display());
    println!("Session ID: {}", output.session.short_id());
    println!("tmux session: {}", output.session.terminal());
    Ok(())
}

/// Whether git keeps something in `directory` or above it, also when it cannot be read.
fn holds_repository(directory: &Path) -> bool {
    let mut above = directory.ancestors();
    above.any(|directory| directory.join(".git").exists())
}

/// Starts a session in `directory`, which is in no repository, with no worktree made for it.
async fn start_in_directory(args: SessionStartArgs, directory: PathBuf) -> Result<(), CmdError> {
    if args.branch.is_some() {
        bail!(CmdError::failed(format!(
            "`{}` is in no repository, so there is no branch to make.",
            directory.display()
        )));
    }
    let daemon = ControlPlane::at(args.daemon)?;
    let started = daemon
        .sessions()
        .start_session(StartSession {
            directory,
            place: None,
            name: None,
            prompt: (!args.description.is_empty()).then(|| args.description.join(" ")),
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    let session = match started {
        Ok(session) => session,
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    };
    println!("Created session at: {}", session.directory.display());
    println!("Session ID: {}", short_id(&session));
    println!("tmux session: {}", session.terminal);

    if args.switch {
        let opened = daemon
            .sessions()
            .open_terminal(OpenTerminal {
                of: TerminalOf::Session { id: session.id },
                client: tmux::client(),
            })
            .await
            .map_err(|error| daemon.unsent(&error))?;
        if let Err(refused) = opened {
            bail!(CmdError::failed(refused.to_string()));
        }
    }
    Ok(())
}
