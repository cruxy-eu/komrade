//! Whoever runs this command, as the daemon takes them: the terminal they are in, with the lobby to go to when that ends,
//! and what their seat is called.

use std::path::PathBuf;

use komrade_machine::prelude::*;
use komrade_session::{Seat, TerminalName};
use komrade_sessions_client as sessions;
use komrade_workspaces_client as workspaces;

use crate::error::CmdError;
use crate::shell::quoted;

/// What `seat` is called, for a command that has the daemon show something there. `None` when it has no name: the
/// daemon then takes the one that was used last.
pub async fn name_of(seat: &impl Seat) -> Option<sessions::ClientName> {
    let name = seat.name().await;
    let name = name
        .inspect_err(|error| tracing::debug!(%error, "could not tell which tmux client this is"))
        .ok()??;
    sessions::ClientName::new(name.as_str()).ok()
}

/// Whoever runs this command in a terminal of this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// The terminal they are in.
    pub terminal: TerminalName,
    /// The command that runs in the lobby, as a line for the shell, and where.
    lobby: (String, PathBuf),
}

impl Caller {
    /// Whoever sits at `seat`, or `None` when that is in no terminal.
    pub async fn at(seat: &impl Seat) -> Option<Self> {
        let terminal = seat.terminal().await;
        let terminal = terminal
            .inspect_err(
                |error| tracing::debug!(%error, "could not tell which tmux session this is"),
            )
            .ok()??;
        let lobby = format!("{} lobby", quoted(&std::env::current_exe().ok()?));
        Some(Self {
            terminal,
            lobby: (lobby, std::env::home_dir()?),
        })
    }

    /// Whoever is in the `terminal` of a test.
    #[cfg(test)]
    pub fn in_terminal(terminal: &str) -> Self {
        Self {
            terminal: TerminalName::new(terminal),
            lobby: ("komrade lobby".to_owned(), "/home/me".into()),
        }
    }

    /// Them, as an operation on sessions takes it.
    pub fn of_sessions(&self) -> Result<sessions::Caller, CmdError> {
        let terminal = sessions::TerminalName::new(self.terminal.as_str())
            .or_raise(|| CmdError::failed("The tmux session you are in has no usable name"))?;
        let (command, directory) = self.lobby.clone();
        Ok(sessions::Caller {
            terminal,
            lobby: sessions::Lobby { command, directory },
        })
    }

    /// Them, as an operation on workspaces takes it.
    pub fn of_workspaces(&self) -> workspaces::Caller {
        let (command, directory) = self.lobby.clone();
        workspaces::Caller {
            terminal: self.terminal.as_str().to_owned(),
            lobby: workspaces::Lobby { command, directory },
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_session::MemorySeat;

    use super::*;

    #[tokio::test]
    async fn whoever_is_in_a_terminal_can_go_to_the_lobby_and_whoever_is_in_none_is_nobody() {
        let inside = MemorySeat::in_terminal("kp/login/claude");

        let me = Caller::at(&inside).await.unwrap();

        assert_eq!(me.terminal.as_str(), "kp/login/claude");
        let caller = me.of_sessions().unwrap();
        assert_eq!(caller.terminal.as_str(), "kp/login/claude");
        assert!(caller.lobby.command.ends_with(" lobby"));
        assert_eq!(Caller::at(&MemorySeat::outside()).await, None);
    }

    #[tokio::test]
    async fn a_seat_is_named_as_its_runtime_calls_it_or_not_at_all() {
        let named = MemorySeat::in_terminal("notes").called("/dev/ttys004");

        let name = name_of(&named).await.unwrap();

        assert_eq!(name.as_str(), "/dev/ttys004");
        assert_eq!(name_of(&MemorySeat::in_terminal("notes")).await, None);
    }
}
