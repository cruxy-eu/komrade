use crate::cmd::CmdError;
use crate::cmd::end_workspace::{How, Outcome, WhenSomethingIsLost, end_workspace};
use crate::cmd::global::GlobalArgs;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::stop_ask::ask_in_popup;
use crate::cmd::tmux::Here;
use clap::Args;
use komrade_machine::prelude::*;
use komrade_machine::{AtRisk, StopSessionError, StopSessionOpts, WhenWorkWouldBeLost};
use komrade_sessions_client::{EndSession, Place};
use komrade_tmux::PopupAnswer;
use std::path::Path;

/// Arguments for the stop command.
#[derive(Args)]
pub struct StopArgs {
    /// Stop even when uncommitted changes or unpushed commits would be lost,
    /// without asking
    #[arg(short, long)]
    pub force: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,

    #[command(flatten)]
    pub global: GlobalArgs,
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
        return stop_with_worktree(args, &here, &session.directory).await;
    }

    let ended = daemon
        .sessions()
        .end_session(EndSession {
            id: session.id,
            caller: Some(here.of_sessions()?),
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match ended {
        Ok(ended) => stopped_as(&ended.terminal),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Stops the session I am in, and removes the worktree at `directory` that was made for it.
async fn stop_with_worktree(args: StopArgs, here: &Here, directory: &Path) -> Result<(), CmdError> {
    let caller = here.of_machine();
    // Git is opened at the session's own worktree: an agent that stops its session may have left it for another
    // directory, even another repository.
    let client = if directory.exists() {
        args.global.client_in(directory)
    } else {
        args.global.client()
    }
    .or_raise(|| CmdError::failed("Failed to create client"))?;
    let when_work_would_be_lost = if args.force {
        WhenWorkWouldBeLost::Force
    } else {
        WhenWorkWouldBeLost::Ask(Box::new(ask))
    };

    let stopped = match client
        .stop_session(StopSessionOpts {
            caller,
            when_work_would_be_lost,
        })
        .await
    {
        Ok(stopped) => stopped,
        Err(StopSessionError::Cancelled) => {
            spared();
            return Ok(());
        }
        Err(e) => {
            return Err(e
                .raise()
                .raise(CmdError::failed("Failed to stop the session")));
        }
    };

    stopped_as(stopped.session.terminal().as_str());
    Ok(())
}

/// Seldom seen: the tmux session this runs in has ended by now.
fn stopped_as(terminal: &str) {
    println!("Komrade, the session `{terminal}` is stopped. ☭");
}

fn spared() {
    println!("The session is spared, Komrade. Its work stays where it is.");
}

/// Asks in a popup over `session` whether what is `at_risk` may be lost.
fn ask(session: &Session, at_risk: &AtRisk) -> bool {
    let mut holds = Vec::new();
    if at_risk.uncommitted_changes {
        holds.push("uncommitted changes".to_owned());
    }
    if at_risk.unpushed_commits {
        holds.push("unpushed commits".to_owned());
    }
    let name = session.pty();
    let why = match ask_in_popup(&name, &format!("the session `{name}`"), &holds) {
        Ok(PopupAnswer::Yes) => return true,
        Ok(PopupAnswer::No) => return false,
        Ok(PopupAnswer::NobodyToAsk) => format!("nobody is looking at `{name}` to answer"),
        Err(error) => format!("the question could not be asked ({error})"),
    };
    eprintln!("Komrade, {why}, and work would be lost. Use `komrade stop -f` if it may go.");
    false
}
