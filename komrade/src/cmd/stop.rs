use crate::cmd::CmdError;
use crate::cmd::end_session::{self, WhenWorkIsLost, end_with_worktree};
use crate::cmd::end_workspace::{How, Outcome, WhenSomethingIsLost, end_workspace};
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::tmux::Here;
use clap::Args;
use komrade_machine::prelude::*;
use komrade_sessions_client::{EndSession, Place};

/// Arguments for the stop command.
#[derive(Args)]
pub struct StopArgs {
    /// Stop even when uncommitted changes or unpushed commits would be lost,
    /// without asking
    #[arg(short, long)]
    pub force: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Stops the session I am in, with the workspace it is in, or the worktree that was made for it.
pub async fn stop(args: StopArgs) -> Result<(), CmdError> {
    let here = Here::find().ok_or_raise(|| {
        CmdError::failed(
            "Komrade, you are in no tmux session. `komrade stop` stops the session you are in; \
             `komrade session rm` removes any other.",
        )
    })?;
    let daemon = ControlPlane::at(args.daemon.clone())?;
    let list = daemon.session_list().await?;
    let session = list
        .sessions
        .into_iter()
        .find(|session| session.terminal == here.terminal.as_str())
        .ok_or_raise(|| {
            CmdError::failed(format!(
                "Komrade, the tmux session `{}` is none of komrade's. There is nothing to stop.",
                here.terminal
            ))
        })?;

    if let Place::Workspace { workspace } = &session.place {
        let how = How::Remove {
            caller: Some(here.of_workspaces()),
        };
        let when = if args.force {
            WhenSomethingIsLost::LoseIt
        } else {
            WhenSomethingIsLost::AskInPopup { here: here.clone() }
        };
        match end_workspace(&daemon, workspace, &how, when).await? {
            Outcome::Ended(_) => {
                stopped_as(&session.terminal);
                return Ok(());
            }
            Outcome::Spared => {
                spared();
                return Ok(());
            }
            // The clone stays, and the session alone ends.
            Outcome::IsClone => {}
        }
    } else if session.branch.is_some() {
        let when = if args.force {
            WhenWorkIsLost::LoseIt
        } else {
            WhenWorkIsLost::AskInPopup {
                over: here.terminal.clone(),
            }
        };
        let caller = Some(here.of_sessions()?);
        match end_with_worktree(&daemon, &session, caller, when).await? {
            end_session::Outcome::Ended => stopped_as(&session.terminal),
            end_session::Outcome::WorktreeStays { reason } => {
                stopped_as(&session.terminal);
                println!("Its worktree stays: {reason}");
            }
            end_session::Outcome::Spared => spared(),
        }
        return Ok(());
    }

    let ended = daemon
        .sessions()
        .end_session(EndSession {
            id: session.id,
            caller: Some(here.of_sessions()?),
            worktree: None,
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match ended {
        Ok(ended) => stopped_as(&ended.terminal),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Seldom seen: the tmux session this runs in has ended by now.
fn stopped_as(terminal: &str) {
    println!("Komrade, the session `{terminal}` is stopped. ☭");
}

fn spared() {
    println!("The session is spared, Komrade. Its work stays where it is.");
}
