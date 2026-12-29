//! What the CLI knows of the tmux it runs in: its client, its session, and the lobby to go to when that ends.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use komrade_agents::environment::OF_AN_AGENT;
use komrade_machine::prelude::*;
use komrade_pty::PtyName;
use komrade_sessions_client as sessions;
use komrade_tmux::{TmuxConfig, TmuxContext, TmuxEnvironment, TmuxPtyBackend, TmuxSeat};
use komrade_workspaces_client as workspaces;

use crate::cmd::CmdError;

/// The default tmux server.
pub fn server() -> TmuxPtyBackend<TmuxContext> {
    TmuxPtyBackend::new(Arc::new(TmuxContext::new(
        TmuxConfig::default(),
        &OF_AN_AGENT,
    )))
}

/// Where whoever runs this command sits.
pub fn seat() -> TmuxSeat<TmuxContext> {
    TmuxSeat::new(server(), TmuxEnvironment::of_this_process())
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

    /// Whoever is in the tmux session `terminal` of a test.
    #[cfg(test)]
    pub fn in_terminal(terminal: &str) -> Self {
        Self {
            terminal: PtyName::from(terminal),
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

/// `path` as one word of a shell: the one that tmux runs a command in, or mine.
pub fn quoted(path: &Path) -> String {
    quoted_text(&path.to_string_lossy())
}

/// `text` as one word of a POSIX shell, and of fish, which reads a backslash between quotes too: so each is outside them.
pub fn quoted_text(text: &str) -> String {
    let mut word = String::from("'");
    for c in text.chars() {
        match c {
            '\'' => word.push_str(r"'\''"),
            '\\' => word.push_str(r"'\\'"),
            c => word.push(c),
        }
    }
    word.push('\'');
    word
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn a_tmux_server_that_a_command_starts_gets_nothing_of_an_agent() {
        assert_eq!(server().dropped(), OF_AN_AGENT);
    }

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
        assert_eq!(quoted(Path::new(r"/a\")), r"'/a'\\''");
    }

    /// A shell that is not on this machine is left out, which is said past what the test harness captures. CI has them
    /// all.
    #[test]
    fn every_shell_reads_the_same_word() {
        let path = r"/it's a/$HOME \\ `x` !! *;#/komrade\";
        let line = format!("printf %s {}", quoted(Path::new(path)));
        // None reads the configuration of whoever runs this.
        let shells: [(&str, &[&str]); 4] = [
            ("sh", &[]),
            ("bash", &[]),
            ("zsh", &["-f"]),
            ("fish", &["--no-config"]),
        ];
        for (shell, plain) in shells {
            let said = std::process::Command::new(shell)
                .args(plain)
                .args(["-c", &line])
                .env_remove("BASH_ENV")
                .output();
            match said {
                Ok(said) => assert_eq!(String::from_utf8_lossy(&said.stdout), path, "{shell}"),
                Err(error) => {
                    let is_ci = std::env::var_os("CI").is_some();
                    assert!(shell != "sh" && !is_ci, "`{shell}`: {error}");
                    let _ = writeln!(std::io::stderr(), "not tried with `{shell}`: {error}");
                }
            }
        }
    }
}
