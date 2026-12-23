//! `komrade session start`: in a repository a worktree plus a tmux session, with no issue; elsewhere a tmux session in
//! the directory I am in.

use crate::cmd::CmdError;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::sessions::short_id;
use crate::cmd::tmux;
use clap::Args;
use komrade_machine::prelude::*;
use komrade_sessions_client::{NewWorktree, OpenTerminal, StartSession, TerminalOf};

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
}

/// Execute `komrade session start`.
#[tracing::instrument(skip_all)]
pub async fn session_start(args: SessionStartArgs) -> Result<(), CmdError> {
    let directory = std::env::current_dir()
        .or_raise(|| CmdError::failed("The directory you are in cannot be read"))?;
    let prompt = (!args.description.is_empty()).then(|| args.description.join(" "));
    let worktree = if komrade_git::repository_around(&directory).is_some() {
        if prompt.is_none() {
            bail!(CmdError::failed(
                "Say what the session is for: its branch is named after it."
            ));
        }
        Some(NewWorktree {
            branch: args.branch,
        })
    } else if args.branch.is_some() {
        bail!(CmdError::failed(format!(
            "`{}` is in no repository, so there is no branch to make.",
            directory.display()
        )));
    } else {
        None
    };

    let daemon = ControlPlane::at(args.daemon)?;
    let started = daemon
        .patient_sessions()
        .start_session(StartSession {
            directory,
            place: None,
            name: None,
            prompt,
            worktree,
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
