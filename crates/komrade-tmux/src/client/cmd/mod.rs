use crate::client::Backend;
use crate::prelude::*;

use std::{io::Read, process::Command};

mod capture_pane;
pub use capture_pane::CapturePane;
mod attach_session;
pub use attach_session::AttachSession;
mod find_window;
pub use find_window::{FindWindow, FindWindowOutput};
mod has_session;
pub use has_session::HasSession;
mod kill_session;
pub use kill_session::KillSession;
mod kill_window;
pub use kill_window::KillWindow;
mod list_windows;
pub use list_windows::ListWindows;
mod move_window;
pub use move_window::MoveWindow;
mod new_session;
pub use new_session::NewSession;
mod new_window;
pub use new_window::{NewWindow, NewWindowOutput};
mod rename_window;
pub use rename_window::RenameWindow;
mod respawn_pane;
pub use respawn_pane::RespawnPane;
mod select_window;
pub use select_window::SelectWindow;
mod send_keys;
pub use send_keys::SendKeys;
mod set_option;
pub use set_option::SetOption;
mod show_options;
pub use show_options::{ShowOptions, ShowOptionsOutput};
mod split_window;
pub use split_window::{SplitWindow, SplitWindowOutput};
mod switch_client;
pub use switch_client::SwitchClient;

pub mod test_helpers;

pub trait Args: Send + Sync {
    fn apply<C: CmdBuilder>(&self, builder: &mut C);
}

pub trait Cmd: Args + HasBackend {
    type Output;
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

pub trait HasBackend {
    type B: Backend;
    fn backend(&self) -> &Self::B;
}

pub(crate) struct CommandBuilder {
    command: Command,
}

impl CommandBuilder {
    pub(crate) fn new(bin: &str) -> Self {
        Self {
            command: Command::new(bin),
        }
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
        let output = self.backend().call(self)?;
        C::handle(output)
    }
}
