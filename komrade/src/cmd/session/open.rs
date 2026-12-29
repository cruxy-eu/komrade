use crate::caller::name_of;
use crate::cmd::session::named::{named, short_id};
use crate::error::CmdError;
use crate::global::here;
use crate::local_daemon::asking::as_proven;
use crate::local_daemon::{ControlPlane, SocketArgs};
use clap::Args;
use komrade_machine::prelude::*;
use komrade_session::{Seat, SeatError, Show, Sits, TerminalName};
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

/// Open the session that I name, at `seat`.
pub async fn open(args: OpenArgs, seat: &impl Seat) -> Result<(), CmdError> {
    let daemon = as_proven(args.daemon).await?;
    let session = named(&daemon, &args.query, &here()?).await?.session();
    show(&daemon, seat, &session).await
}

/// Shows `session` in place of the terminal that `seat` is in, or right here when it is in none.
pub async fn show(
    daemon: &ControlPlane,
    seat: &impl Seat,
    session: &Session,
) -> Result<(), CmdError> {
    let id = session.id.clone();

    if seat.sits() == Sits::InTerminal {
        let opened = daemon
            .sessions()
            .open_terminal(OpenTerminal {
                of: TerminalOf::Session { id },
                client: name_of(seat).await,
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
    attach(seat, &started.session.terminal).await
}

/// Shows the tmux session `terminal` right here, until I leave it.
pub async fn attach(seat: &impl Seat, terminal: &str) -> Result<(), CmdError> {
    let shown = seat.show(&TerminalName::new(terminal), Show::Here).await;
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

#[cfg(test)]
mod tests {
    use komrade_session::MemorySeat;
    use komrade_sessions_client::Place;

    use super::*;
    use crate::local_daemon::fake::{FakeDaemon, session_in};
    use crate::local_daemon::tests::soon;

    #[tokio::test]
    async fn from_inside_a_terminal_the_daemon_shows_the_session_at_my_seat() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let seat = MemorySeat::in_terminal("notes").called("/dev/ttys004");

        soon(show(&daemon.plane, &seat, &session_in(Place::Free)))
            .await
            .unwrap();

        assert_eq!(
            daemon.asked(),
            ["show the session `a1b2c3d4` at `/dev/ttys004`"]
        );
        assert!(seat.calls().is_empty());
    }

    #[tokio::test]
    async fn from_outside_the_daemon_starts_the_terminal_and_i_attach_to_it_here() {
        let daemon = FakeDaemon::start(session_in(Place::Free), [], []);
        let seat = MemorySeat::outside();

        soon(show(&daemon.plane, &seat, &session_in(Place::Free)))
            .await
            .unwrap();

        assert_eq!(daemon.asked(), ["start the terminal of `a1b2c3d4`"]);
        assert_eq!(seat.shown(), [(TerminalName::new("login"), Show::Here)]);
    }

    #[tokio::test]
    async fn a_terminal_that_is_gone_is_told_from_one_that_i_cannot_attach_to() {
        let gone = "The tmux session `login` is gone";
        let failed = "Failed to attach to `login`";
        let reason = || "failed to attach".to_owned();
        for (error, said) in [
            (SeatError::NotThere, gone),
            (SeatError::NotListed { reason: reason() }, gone),
            (SeatError::Failed { reason: reason() }, failed),
        ] {
            let seat = MemorySeat::outside().refusing(error);
            let refused = attach(&seat, "login").await.unwrap_err();
            assert_eq!(refused.to_string(), said);
        }
    }
}
