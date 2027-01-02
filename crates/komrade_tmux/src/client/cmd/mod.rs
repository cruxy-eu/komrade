use crate::client::{Backend, Hangs, WaitsFor};
use crate::prelude::*;

use std::{io::Read, process::Command};

mod capture_pane;
pub use capture_pane::CapturePane;
mod attach_session;
pub use attach_session::AttachSession;
mod default_shell;
pub use default_shell::{AskDefaultShell, DefaultShell};
mod display_message;
pub use display_message::DisplayMessage;
mod display_popup;
pub use display_popup::DisplayPopup;
mod find_window;
pub use find_window::{FindWindow, FindWindowOutput};
mod follow_session;
pub use follow_session::FollowSession;
mod has_session;
pub use has_session::HasSession;
mod kill_session;
pub use kill_session::KillSession;
mod kill_window;
pub use kill_window::KillWindow;
mod list_clients;
mod literal;
pub use list_clients::ListClients;
mod list_panes;
pub use list_panes::ListPanes;
mod list_windows;
pub use list_windows::ListWindows;
mod move_window;
pub use move_window::MoveWindow;
mod new_session;
pub use new_session::{NewSession, NewSessionOutput};
mod new_window;
pub use new_window::{NewWindow, NewWindowOutput};
mod refresh_client;
pub use refresh_client::RefreshClient;
mod rename_session;
pub use rename_session::RenameSession;
mod rename_window;
pub use rename_window::RenameWindow;
mod respawn_pane;
pub use respawn_pane::RespawnPane;
mod select_window;
pub use select_window::SelectWindow;
mod send_keys;
pub use send_keys::SendKeys;
mod sequence;
pub use sequence::Sequence;
mod set_option;
pub use set_option::SetOption;
mod show_options;
pub use show_options::{ShowOptions, ShowOptionsOutput};
mod split_window;
pub use split_window::{SplitWindow, SplitWindowOutput};
mod swap_option;
pub use swap_option::{SwapOption, Swapped};
mod switch_client;
pub use switch_client::SwitchClient;

mod whole;
#[cfg(test)]
pub(crate) use whole::framed;

pub mod test_helpers;

pub trait Args: Send + Sync {
    fn apply<C: CmdBuilder>(&self, builder: &mut C);
}

pub trait Cmd: Args + HasBackend {
    type Output;
    const WAITS_FOR: WaitsFor = WaitsFor::Tmux;
    fn handle(output: CmdProcess) -> Result<Self::Output, TmuxError>;
}

pub trait CmdBuilder: Sized {
    fn arg(&mut self, value: &str) -> &mut Self;
    fn with<T: Args>(&mut self, provider: &T) -> &mut Self {
        provider.apply(self);
        self
    }
}

pub trait Execute {
    type Output;
    fn execute(&self) -> Result<Self::Output, TmuxError>;
}

fn not_read(reason: String) -> TmuxError {
    TmuxError::NotRead { reason }
}

/// Waits for a command that says nothing but why it failed.
fn succeeded(mut process: CmdProcess) -> Result<(), TmuxError> {
    if let Some(mut child) = process.child {
        let status = child.wait().map_err(|error| not_read(error.to_string()))?;
        match status.code() {
            Some(0) => {}
            Some(_) => {
                let mut err = String::new();
                let read = process.stderr.read_to_string(&mut err);
                read.map_err(|error| not_read(error.to_string()))?;
                return Err(TmuxError::CommandError(err));
            }
            // A signal ended it, so it did not say what it did.
            None => return Err(not_read(status.to_string())),
        }
    }
    Ok(())
}

/// Waits for a command that prints one line, or nothing.
fn printed_line(mut process: CmdProcess) -> Result<Option<String>, TmuxError> {
    let mut printed = String::new();
    let read = process.stdout.read_to_string(&mut printed);
    read.map_err(|error| not_read(error.to_string()))?;
    succeeded(process)?;
    let line = printed.lines().next().map(str::trim);
    Ok(line.filter(|line| !line.is_empty()).map(str::to_string))
}

pub trait HasBackend {
    type B: Backend;
    fn backend(&self) -> &Self::B;
}

pub(crate) struct CommandBuilder {
    command: Command,
}

impl CommandBuilder {
    /// A tmux command that answers in UTF-8 whatever the locale (`-u`).
    /// Without a UTF-8 locale, as under launchd or systemd, tmux replaces
    /// the tabs separating the fields of its output with underscores.
    ///
    /// It drops the variables `dropped`: the first command starts the server,
    /// which hands its own environment to every shell from then on.
    pub(crate) fn new(bin: &str, dropped: &[&str]) -> Self {
        let mut command = Command::new(bin);
        command.arg("-u");
        for name in dropped {
            command.env_remove(name);
        }
        Self { command }
    }

    pub(crate) fn build(self) -> Command {
        self.command
    }
}

impl CmdBuilder for CommandBuilder {
    fn arg(&mut self, value: &str) -> &mut Self {
        self.command.arg(value);
        self
    }
}

pub struct CmdProcess {
    pub stdout: Box<dyn Read + Send>,
    pub stderr: Box<dyn Read + Send>,
    pub child: Option<std::process::Child>,
}

impl<C: Cmd> Execute for C {
    type Output = C::Output;
    fn execute(&self) -> Result<Self::Output, TmuxError> {
        let output = self.backend().call(self, C::WAITS_FOR)?;
        C::handle(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tmux_command_asks_for_utf8_before_its_own_arguments() {
        let mut builder = CommandBuilder::new("tmux", &[]);
        builder.arg("list-windows").arg("-a");

        let command = builder.build();
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["-u", "list-windows", "-a"]);
    }
}
