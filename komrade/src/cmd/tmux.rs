//! What the CLI knows of the tmux it runs in: its client, its session, and the lobby to go to when that ends.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_machine::prelude::*;
use komrade_machine::{Caller, Lobby};
use komrade_pty::PtyName;
use komrade_sessions_client as sessions;
use komrade_tmux::{TmuxConfig, TmuxContext, TmuxPtyBackend};
use komrade_workspaces_client as workspaces;

use crate::cmd::CmdError;

/// The default tmux server.
pub fn server() -> TmuxPtyBackend<TmuxContext> {
    TmuxPtyBackend::new(Arc::new(TmuxContext::new(TmuxConfig::default())))
}

/// The tmux pane that this command runs in, as `$TMUX_PANE` names it.
pub fn pane() -> Option<String> {
    std::env::var("TMUX_PANE").ok()
}

/// The tmux client that this command acts on, for a command that runs in tmux. `None` when tmux names none: the
/// daemon then takes the one that was used last.
pub fn client() -> Option<sessions::ClientName> {
    let name = server()
        .current_client()
        .inspect_err(|error| tracing::debug!(%error, "could not tell which tmux client this is"))
        .ok()??;
    sessions::ClientName::new(name).ok()
}

/// Whoever runs this command in a tmux session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Here {
    /// The tmux session they are in.
    pub terminal: PtyName,
    /// The command that runs in the lobby, as a line for the shell, and where.
    lobby: (String, PathBuf),
}

impl Here {
    /// `None` outside tmux.
    pub fn find() -> Option<Self> {
        let terminal = server()
            .session_of_pane(&pane()?)
            .inspect_err(
                |error| tracing::debug!(%error, "could not tell which tmux session this is"),
            )
            .ok()?;
        let lobby = format!("{} lobby", quoted(&std::env::current_exe().ok()?));
        Some(Self {
            terminal,
            lobby: (lobby, std::env::home_dir()?),
        })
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

    /// Them, as `komrade_machine` takes it.
    pub fn of_machine(&self) -> Caller {
        let (command, cwd) = self.lobby.clone();
        Caller::InSession {
            terminal: komrade_machine::terminals::terminal_name(&self.terminal),
            lobby: Lobby { command, cwd },
            now: chrono::Local::now().fixed_offset(),
        }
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

/// `path` as one word of a POSIX shell, which tmux runs a command in.
pub fn quoted(path: &Path) -> String {
    quoted_text(&path.to_string_lossy())
}

/// `text` as one word of a POSIX shell.
pub fn quoted_text(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_one_word_of_the_shell_whatever_it_holds() {
        assert_eq!(
            quoted(Path::new("/Users/me/.cargo/bin/komrade")),
            "'/Users/me/.cargo/bin/komrade'"
        );
        assert_eq!(
            quoted(Path::new("/opt/it's here/komrade")),
            r"'/opt/it'\''s here/komrade'"
        );
    }
}
