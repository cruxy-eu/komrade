//! `komrade session end`, `rename` and `read`: one operation each, on a session that I name.

use std::io::IsTerminal;

use clap::Args;
use komrade_machine::prelude::*;
use komrade_sessions_client::{
    EndSession, ReadTerminal, ReadTerminalError, RenameSession, SessionName, TerminalName,
};

use crate::cmd::CmdError;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::sessions::{Named, address, named};
use crate::cmd::tmux::Here;
use crate::prompt;

/// Which session a command is about.
#[derive(Args)]
pub struct SessionArg {
    /// The session: its address, as `claude@kp/authz`, `claude@authz` or `claude@.`, its ID, the name of one in no
    /// workspace, or its directory, its branch or a word of its prompt
    pub session: String,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade session end`.
#[derive(Args)]
pub struct SessionEndArgs {
    #[command(flatten)]
    pub session: SessionArg,
}

/// Arguments for `komrade session rename`.
#[derive(Args)]
pub struct SessionRenameArgs {
    #[command(flatten)]
    pub session: SessionArg,

    /// What to call it in its workspace, or on this machine
    pub name: SessionName,
}

/// Arguments for `komrade session read`.
#[derive(Args)]
pub struct SessionReadArgs {
    #[command(flatten)]
    pub session: SessionArg,

    /// Only this many lines, the last ones [default: the whole screen]
    #[arg(long)]
    pub lines: Option<usize>,
}

/// End a session, and leave its directory.
pub async fn session_end(args: SessionEndArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.session.daemon)?;
    let query = args.session.session;
    let session = match named(&daemon, &query).await? {
        Named::Exactly(session) => session,
        // What runs in it is lost, so a guess is asked about first.
        Named::Loosely(session) => {
            let address = address(&session);
            if !std::io::stdin().is_terminal() {
                bail!(CmdError::failed(format!(
                    "`{query}` means `{address}`: name it so, as there is no terminal to ask in."
                )));
            }
            if !prompt::confirm(&format!("`{query}` is `{address}`. Is it to end?")) {
                println!("Aborted.");
                return Ok(());
            }
            session
        }
    };
    let caller = Here::find().map(|here| here.of_sessions()).transpose()?;
    let ended = daemon
        .sessions()
        .end_session(EndSession {
            id: session.id,
            caller,
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match ended {
        Ok(ended) => println!(
            "Ended `{}`. Its directory stays: {}",
            address(&ended),
            ended.directory.display()
        ),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Give a session another name.
pub async fn session_rename(args: SessionRenameArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.session.daemon)?;
    let session = named(&daemon, &args.session.session).await?.session();
    let renamed = daemon
        .sessions()
        .rename_session(RenameSession {
            id: session.id.clone(),
            name: args.name,
        })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    match renamed {
        Ok(renamed) => println!(
            "`{}` is `{}` now, in the tmux session `{}`.",
            address(&session),
            address(&renamed),
            renamed.terminal
        ),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// Print what is on the screen of a session.
pub async fn session_read(args: SessionReadArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.session.daemon)?;
    let session = named(&daemon, &args.session.session).await?.session();
    let terminal = TerminalName::new(session.terminal.as_str())
        .or_raise(|| CmdError::failed("The tmux session of the session has no usable name"))?;
    let read = daemon
        .sessions()
        .read_terminal(ReadTerminal { terminal })
        .await
        .map_err(|error| daemon.unread_answer(&error))?;
    match read {
        Ok(screen) => {
            for line in last_lines(&screen.text, args.lines) {
                println!("{line}");
            }
        }
        Err(ReadTerminalError::UnknownTerminal) => bail!(CmdError::failed(format!(
            "`{}` does not run, so there is nothing on its screen. `komrade session open` starts it again.",
            address(&session)
        ))),
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    }
    Ok(())
}

/// The last `count` lines of `screen`, or all of them, without the empty ones below the last that says something.
fn last_lines(screen: &str, count: Option<usize>) -> Vec<&str> {
    let lines: Vec<&str> = screen.trim_end().lines().collect();
    let skipped = count.map_or(0, |count| lines.len().saturating_sub(count));
    lines[skipped..].to_vec()
}

#[cfg(test)]
mod tests {
    use komrade_sessions_client::Place;

    use super::*;
    use crate::cmd::local_daemon::tests::soon;
    use crate::cmd::scripted_daemon::{ScriptedDaemon, session_in};

    fn daemon() -> ScriptedDaemon {
        let workspace = "kp/login".parse().unwrap();
        ScriptedDaemon::start(session_in(Place::Workspace { workspace }), [], [])
    }

    fn of(daemon: &ScriptedDaemon, session: &str) -> SessionArg {
        SessionArg {
            session: session.to_owned(),
            daemon: daemon.socket(),
        }
    }

    #[tokio::test]
    async fn a_session_ends_alone_and_its_worktree_stays() {
        let daemon = daemon();
        let session = of(&daemon, "login@kp/login");

        let ended = soon(session_end(SessionEndArgs { session })).await;

        assert!(ended.is_ok(), "{ended:?}");
        assert_eq!(daemon.asked(), ["end the session"]);
    }

    #[tokio::test]
    async fn a_session_is_renamed_and_read_by_its_short_address() {
        let daemon = daemon();

        let renamed = soon(session_rename(SessionRenameArgs {
            session: of(&daemon, "login@login"),
            name: "claude".parse().unwrap(),
        }))
        .await;
        let read = soon(session_read(SessionReadArgs {
            session: of(&daemon, "login@login"),
            lines: None,
        }))
        .await;

        assert!(renamed.is_ok() && read.is_ok(), "{renamed:?} {read:?}");
        assert_eq!(
            daemon.asked(),
            ["rename the session to `claude`", "read `login`"]
        );
    }

    #[test]
    fn the_last_lines_are_those_that_say_something() {
        let screen = "one\n\ntwo\nthree\n\n\n";

        assert_eq!(last_lines(screen, None), ["one", "", "two", "three"]);
        assert_eq!(last_lines(screen, Some(2)), ["two", "three"]);
        assert_eq!(last_lines(screen, Some(9)), ["one", "", "two", "three"]);
        assert!(last_lines("\n\n", Some(2)).is_empty());
    }
}
