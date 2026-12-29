use crate::cmd::CmdError;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::sessions::{here, named, short_id};
use crate::cmd::tmux;
use clap::Args;
use komrade_machine::prelude::*;
use komrade_session::{Seat as _, SeatError, Show, TerminalName};
use komrade_sessions_client::{
    OpenTerminal, OpenTerminalError, Opened, Session, StartTerminal, StartTerminalError,
    TerminalOf, TerminalOutcome,
};

/// Arguments for `komrade session open`, and for `komrade attach`.
#[derive(Args)]
pub struct OpenArgs {
    /// Session query (address, id, directory name, branch, or prompt word)
    pub query: String,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Open the session that I name.
pub async fn open(args: OpenArgs) -> Result<(), CmdError> {
    let daemon = ControlPlane::at(args.daemon)?;
    let session = named(&daemon, &args.query, &here()?).await?.session();
    show(&daemon, &session).await
}

/// Inside tmux, switch this client to `session`; outside, attach to it.
pub async fn show(daemon: &ControlPlane, session: &Session) -> Result<(), CmdError> {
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
    attach(&started.session.terminal).await
}

/// Shows the tmux session `terminal` right here, until I leave it.
pub async fn attach(terminal: &str) -> Result<(), CmdError> {
    let shown = tmux::seat()
        .show(&TerminalName::new(terminal), Show::Here)
        .await;
    shown.map_err(|error| {
        let said = match error {
            SeatError::NotThere | SeatError::NotListed { .. } => {
                format!("The tmux session `{terminal}` is gone")
            }
            SeatError::NobodyThere | SeatError::Failed { .. } => {
                format!("Failed to attach to `{terminal}`")
            }
        };
        Exn::from(error).raise(CmdError::failed(said))
    })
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
