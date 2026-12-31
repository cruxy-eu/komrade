pub(super) mod ask;

use crate::caller::Caller;
use crate::cmd::session::end_with_worktree::{self, WhenWorkIsLost, end_with_worktree};
use crate::cmd::session::named::short_id;
use crate::cmd::workspace::end::{
    How, HowIAmAsked, Outcome, directory_stays, end_workspace, files_stay,
};
use crate::error::CmdError;
use crate::local_daemon::asking::as_proven;
use crate::local_daemon::{ControlPlane, SocketArgs};
use clap::Args;
use komrade_machine::prelude::*;
use komrade_session::Seat;
use komrade_sessions_client::{EndSession, Place, Session};

pub use ask::{StopAskArgs, stop_ask};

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
pub async fn stop(args: StopArgs, seat: &impl Seat) -> Result<(), CmdError> {
    let caller = Caller::at(seat).await.ok_or_raise(|| {
        CmdError::failed(
            "Komrade, you are in no tmux session. `komrade stop` stops the session you are in; \
             `komrade session rm` removes any other.",
        )
    })?;
    stop_as(&caller, seat, &as_proven(args.daemon).await?, args.force).await
}

/// Stops the session that `caller` is in.
async fn stop_as(
    caller: &Caller,
    seat: &impl Seat,
    daemon: &ControlPlane,
    force: bool,
) -> Result<(), CmdError> {
    let list = daemon.session_list().await?;
    let session = list
        .sessions
        .into_iter()
        .find(|session| session.terminal == caller.terminal.as_str())
        .ok_or_raise(|| {
            CmdError::failed(format!(
                "Komrade, the tmux session `{}` is none of komrade's. There is nothing to stop.",
                caller.terminal
            ))
        })?;

    if let Place::Workspace { workspace } = &session.place {
        let how = How::Stop {
            caller: caller.of_workspaces(),
            session: session.id.clone(),
        };
        let asked = if force {
            HowIAmAsked::NotAtAll
        } else {
            HowIAmAsked::InPopup {
                seat,
                over: caller.terminal.clone(),
            }
        };
        match end_workspace(daemon, workspace, &how, asked).await? {
            Outcome::Ended(ended) => {
                stopped_as(&session.terminal);
                for path in &ended.files_at {
                    println!("{}", files_stay(path));
                }
                if let Some(left) = &ended.left {
                    println!("{}", directory_stays(left));
                }
                return Ok(());
            }
            Outcome::Spared => {
                spared();
                return Ok(());
            }
            Outcome::NotKnown { reason } => {
                bail!(CmdError::failed(only_the_session(&reason, &session)))
            }
            // The clone stays, and the session alone ends.
            Outcome::IsClone => {}
        }
    } else if session.branch.is_some() {
        let when = if force {
            WhenWorkIsLost::LoseIt
        } else {
            WhenWorkIsLost::AskInPopup {
                seat,
                over: caller.terminal.clone(),
            }
        };
        match end_with_worktree(daemon, &session, Some(caller.of_sessions()?), when).await? {
            end_with_worktree::Outcome::Ended => stopped_as(&session.terminal),
            end_with_worktree::Outcome::WorktreeStays { reason } => {
                stopped_as(&session.terminal);
                println!("Its worktree stays: {reason}");
            }
            end_with_worktree::Outcome::Spared => spared(),
        }
        return Ok(());
    }

    let ended = daemon
        .sessions()
        .end_session(EndSession {
            id: session.id,
            caller: Some(caller.of_sessions()?),
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match ended {
        Ok(ended) => stopped_as(&ended.terminal),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// How I get out of a session whose workspace cannot be removed, for `reason`.
fn only_the_session(reason: &str, session: &Session) -> String {
    format!(
        "{reason}\nThe session goes on. `komrade session rm {}` ends it alone, and leaves the worktree.",
        short_id(session)
    )
}

/// Seldom seen: the tmux session this runs in has ended by now.
fn stopped_as(terminal: &str) {
    println!("Komrade, the session `{terminal}` is stopped. ☭");
}

fn spared() {
    println!("The session is spared, Komrade. Its work stays where it is.");
}

#[cfg(test)]
mod tests {
    use komrade_session::{MemorySeat, QuestionAnswer, SeatCall, TerminalName};
    use komrade_workspaces_api::{EndWorkspaceError, Ended, Placement, Workspace};

    use super::*;
    use crate::local_daemon::fake::{FakeDaemon, holding, session_in};
    use crate::local_daemon::tests::soon;

    #[test]
    fn when_the_workspace_is_not_known_the_way_to_end_the_session_alone_is_named() {
        let session = session_in(Place::Free);

        let said = only_the_session("The workspaces do not run.", &session);

        assert!(said.starts_with("The workspaces do not run."), "{said}");
        assert!(
            said.contains(&format!("komrade session rm {}", short_id(&session))),
            "{said}"
        );
    }
    /// Stopping the session of the daemon, from inside it.
    async fn stopped(daemon: &FakeDaemon) -> Result<(), CmdError> {
        let (caller, seat) = (
            Caller::in_terminal("login"),
            MemorySeat::in_terminal("login"),
        );
        soon(stop_as(&caller, &seat, &daemon.plane, true)).await
    }

    #[tokio::test]
    async fn outside_of_a_terminal_there_is_nothing_to_stop_and_the_daemon_is_not_asked() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let args = StopArgs {
            force: false,
            daemon: daemon.socket(),
        };

        let said = stop(args, &MemorySeat::outside()).await.unwrap_err();

        let said = said.to_string();
        assert!(
            said.starts_with("Komrade, you are in no tmux session."),
            "{said}"
        );
        assert!(daemon.asked().is_empty());
    }

    #[tokio::test]
    async fn work_that_would_be_lost_is_asked_about_over_the_terminal_that_stops() {
        let answers = [Err(holding(2))];
        let daemon = FakeDaemon::start(session_in(Place::Free), answers, []);
        let seat = MemorySeat::in_terminal("login").answering(QuestionAnswer::No);
        let args = StopArgs {
            force: false,
            daemon: daemon.socket(),
        };

        soon(stop(args, &seat)).await.unwrap();

        let over = TerminalName::new("login");
        assert!(
            matches!(&seat.calls()[..], [SeatCall::Ask(at, _)] if *at == over),
            "{:?}",
            seat.calls()
        );
        assert_eq!(
            daemon.asked(),
            ["end `a1b2c3d4` and its worktree, losing 0"]
        );
    }

    fn in_a_workspace() -> Session {
        let workspace = "kp/login".parse().unwrap();
        session_in(Place::Workspace { workspace })
    }

    #[tokio::test]
    async fn in_an_adopted_worktree_the_workspace_goes_and_the_session_with_it() {
        let ended = Ended {
            workspace: Workspace {
                address: "kp/login".parse().unwrap(),
                title: "login".to_owned(),
                prompt: None,
                placement: Placement::Anywhere,
                machine: "laptop".parse().unwrap(),
                directory: None,
                parent: None,
                repositories: Vec::new(),
                can_join: Vec::new(),
                worktrees: Vec::new(),
                placed_at: None,
                archived_at: None,
                unfinished: None,
            },
            nothing_at: Vec::new(),
            files_at: Vec::new(),
            merged: Vec::new(),
            left: None,
        };
        let daemon = FakeDaemon::start(in_a_workspace(), [], [Ok(ended)]);

        stopped(&daemon).await.unwrap();

        assert_eq!(daemon.asked(), ["remove `kp/login`, ending `a1b2c3d4`"]);
    }

    #[tokio::test]
    async fn in_an_adopted_clone_the_session_alone_ends() {
        let is_clone = EndWorkspaceError::IsClone {
            workspace: "kp/login".parse().unwrap(),
            path: "/git/login".into(),
        };
        let daemon = FakeDaemon::start(in_a_workspace(), [], [Err(is_clone)]);

        stopped(&daemon).await.unwrap();

        assert_eq!(
            daemon.asked(),
            ["remove `kp/login`, ending `a1b2c3d4`", "end `a1b2c3d4`"]
        );
    }

    #[tokio::test]
    async fn in_a_workspace_that_the_daemon_does_not_know_nothing_ends() {
        let unknown = EndWorkspaceError::UnknownWorkspace {
            workspace: "kp/login".parse().unwrap(),
        };
        let daemon = FakeDaemon::start(in_a_workspace(), [], [Err(unknown)]);

        let said = stopped(&daemon).await.unwrap_err().to_string();

        assert!(said.contains("komrade session rm a1b2c3d4"), "{said}");
        assert_eq!(daemon.asked(), ["remove `kp/login`, ending `a1b2c3d4`"]);
    }

    #[tokio::test]
    async fn in_a_worktree_that_nobody_adopted_the_session_goes_with_it() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [Ok(())], []);

        stopped(&daemon).await.unwrap();

        assert_eq!(
            daemon.asked(),
            ["end `a1b2c3d4` and its worktree, losing 0"]
        );
    }
}
