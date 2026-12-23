use crate::cmd::CmdError;
use crate::cmd::global::GlobalArgs;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::sessions::{dir_name, find, short_id};
use crate::cmd::tmux::Here;
use crate::prompt;
use clap::Args;
use komrade_machine::Caller;
use komrade_machine::prelude::*;
use komrade_sessions_client::{EndSession, Place, Session};

/// Arguments for the rm command.
#[derive(Args)]
pub struct RmArgs {
    /// Session query (address, id, directory name, branch, or prompt words)
    #[arg(required = true, num_args = 1..)]
    pub query: Vec<String>,

    /// Skip confirmation prompt
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Force removal even with uncommitted or unpushed changes
    #[arg(short, long)]
    pub force: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,

    #[command(flatten)]
    pub global: GlobalArgs,
}

/// Ends a session. The worktree that was made for it goes with it, unless somebody adopted that.
pub async fn rm(args: RmArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.daemon.clone())?;
    let list = daemon.session_list().await?;
    let session = find(&list.sessions, &args.query.join(" "))?;

    if !args.yes && !prompt::confirm(&question(session)) {
        println!("Aborted.");
        return Ok(());
    }
    if matches!(session.place, Place::Free) && session.branch.is_some() {
        remove_with_worktree(&args, session).await?;
    } else {
        let caller = Here::find().map(|here| here.of_sessions()).transpose()?;
        let ended = daemon
            .sessions()
            .end_session(EndSession {
                id: session.id.clone(),
                caller,
            })
            .await
            .map_err(|error| daemon.unsent(&error))?;
        if let Err(refused) = ended {
            bail!(CmdError::failed(refused.to_string()));
        }
    }

    println!(
        "Removed session {} ({})",
        short_id(session),
        dir_name(session)
    );
    Ok(())
}

fn question(session: &Session) -> String {
    format!(
        "Remove session {} ({})?\n  Branch: {}\n  Path: {}",
        short_id(session),
        dir_name(session),
        session.branch.as_deref().unwrap_or("-"),
        session.directory.display(),
    )
}

/// Removes `session` and the worktree that was made for it.
async fn remove_with_worktree(args: &RmArgs, session: &Session) -> Result<(), CmdError> {
    // Git is opened at the session's own worktree, wherever this runs from: a session of another repository is removed
    // from its own.
    let client = if session.directory.exists() {
        args.global.client_in(&session.directory)
    } else {
        args.global.client()
    }
    .or_raise(|| CmdError::failed("Failed to create client"))?;
    let opts = RemoveSessionOpts::default()
        .force(args.force)
        .caller(Here::find().map_or(Caller::Elsewhere, |here| here.of_machine()));

    match client.remove_session(session.id.as_str(), opts).await {
        Ok(_) => Ok(()),
        Err(e) => match &e {
            RemoveSessionError::UncommittedChanges => bail!(CmdError::failed(
                "Uncommitted changes found. Please commit or stash them before removing the session."
            )),
            RemoveSessionError::UnpushedCommits => bail!(CmdError::failed(
                "Unpushed commits found. Please push or stash them before removing the session."
            )),
            RemoveSessionError::WorktreeShared { .. } => {
                bail!(CmdError::failed(format!("Not removed: {e}.")))
            }
            _ => Err(e
                .raise()
                .raise(CmdError::failed("Failed to remove session"))),
        },
    }
}
