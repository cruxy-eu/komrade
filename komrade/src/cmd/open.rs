use crate::cmd::CmdError;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::sessions::{find, short_id};
use crate::cmd::tmux;
use clap::Args;
use komrade_machine::prelude::*;
use komrade_pty::{Pty, PtyBackend, PtyName};
use komrade_sessions_client::{
    OpenTerminal, OpenTerminalError, Opened, StartTerminal, StartTerminalError, TerminalOf,
    TerminalOutcome,
};

/// Arguments for the open command.
#[derive(Args)]
pub struct OpenArgs {
    /// Session query (address, id, directory name, branch, or prompt word)
    pub query: String,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Inside tmux, switch this client to the session; outside, attach to it.
pub async fn open(args: OpenArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.daemon)?;
    let list = daemon.session_list().await?;
    let session = find(&list.sessions, &args.query)?;
    let id = session.id.clone();

    if std::env::var_os("TMUX").is_some() {
        let opened = daemon
            .sessions()
            .open_terminal(OpenTerminal {
                of: TerminalOf::Session { id },
                client: tmux::client(),
            })
            .await
            .map_err(|error| daemon.unsent(&error))?;
        match opened {
            Ok(Opened::Shown) => {}
            Ok(Opened::Started) => restarted(short_id(session), &session.terminal),
            Err(OpenTerminalError::DirectoryGone { directory }) => {
                bail!(stale(short_id(session), &directory))
            }
            Err(refused) => bail!(CmdError::failed(refused.to_string())),
        }
        return Ok(());
    }

    let started = daemon
        .sessions()
        .start_terminal(StartTerminal { id })
        .await
        .map_err(|error| daemon.unsent(&error))?;
    let started = match started {
        Ok(started) => started,
        Err(StartTerminalError::DirectoryGone { directory }) => {
            bail!(stale(short_id(session), &directory))
        }
        Err(refused) => bail!(CmdError::failed(refused.to_string())),
    };
    if started.outcome == TerminalOutcome::Started {
        restarted(short_id(session), &started.session.terminal);
    }
    attach(&started.session.terminal)
}

/// Attaches this terminal to the tmux session `terminal`, until it is detached.
pub fn attach(terminal: &str) -> Result<(), CmdError> {
    tmux::server()
        .connect(&PtyName::new(terminal))
        .or_raise(|| CmdError::failed(format!("The tmux session `{terminal}` is gone")))?
        .attach()
        .or_raise(|| CmdError::failed(format!("Failed to attach to `{terminal}`")))
}

fn restarted(id: &str, terminal: &str) {
    println!("Restarted session {id} ({terminal})");
}

fn stale(id: &str, directory: &std::path::Path) -> CmdError {
    CmdError::failed(format!(
        "Session '{id}' is stale (its directory no longer exists at {})",
        directory.display()
    ))
}
