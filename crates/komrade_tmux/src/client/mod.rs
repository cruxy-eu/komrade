use std::process::{Command, Stdio};
use std::time::Duration;

use crate::prelude::*;

mod cmd;
pub use cmd::*;
mod raw;
pub use raw::RawBackend;

pub trait Backend: Send + Sync {
    /// tmux with `args`, ready to be started.
    fn command<A: Args>(&self, args: &A) -> Command;

    /// Starts tmux with `args`, whose output is read from here.
    fn call<A: Args>(&self, args: &A) -> Result<CmdProcess, TmuxError> {
        let mut child = self
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();

        Ok(CmdProcess {
            stdout: Box::new(stdout),
            stderr: Box::new(stderr),
            child: Some(child),
        })
    }
}

pub trait Operations<B: Backend> {
    fn is_available(&self) -> bool;
    fn attach_session(&self, target: &str) -> AttachSession<'_, B>;
    fn capture_pane(&self, target: &str) -> CapturePane<'_, B>;
    fn display_message(&self, message: &str) -> DisplayMessage<'_, B>;
    fn display_popup(&self, command: &str) -> DisplayPopup<'_, B>;
    fn find_window(&self, match_string: &str) -> FindWindow<'_, B>;
    fn has_session(&self, target: &str) -> HasSession<'_, B>;
    fn kill_session(&self, target: &str) -> KillSession<'_, B>;
    fn kill_window(&self) -> KillWindow<'_, B>;
    fn list_clients(&self) -> ListClients<'_, B>;
    fn list_windows(&self) -> ListWindows<'_, B>;
    fn move_window(&self, source: &str, target: &str) -> MoveWindow<'_, B>;
    fn new_session(&self) -> NewSession<'_, B>;
    fn new_window(&self) -> NewWindow<'_, B>;
    fn refresh_client(&self, client: &str, flags: &str) -> RefreshClient<'_, B>;
    fn rename_session(&self, new_name: &str) -> RenameSession<'_, B>;
    fn rename_window(&self, new_name: &str) -> RenameWindow<'_, B>;
    fn respawn_pane(&self, target: WindowId) -> RespawnPane<'_, B>;
    fn run_later(&self, delay: Duration, command: &str) -> RunLater<'_, B>;
    fn select_pane(&self, input: PaneInput) -> SelectPane<'_, B>;
    fn select_window(&self) -> SelectWindow<'_, B>;
    fn send_keys(&self) -> SendKeys<'_, B>;
    fn sequence(&self) -> Sequence<'_, B>;
    fn set_option(&self, option: &str) -> SetOption<'_, B>;
    fn show_options(&self) -> ShowOptions<'_, B>;
    fn split_window(&self) -> SplitWindow<'_, B>;
    fn switch_client(&self, target: &str) -> SwitchClient<'_, B>;
}

pub struct Client<B: Backend> {
    backend: B,
}

impl<B: Backend> Client<B> {
    pub fn with_backend(backend: B) -> Self {
        Self { backend }
    }
}

impl<B: Backend> Operations<B> for Client<B> {
    fn attach_session(&self, target: &str) -> AttachSession<'_, B> {
        AttachSession::new(&self.backend, target)
    }

    fn display_message(&self, message: &str) -> DisplayMessage<'_, B> {
        DisplayMessage::new(&self.backend, message)
    }

    fn display_popup(&self, command: &str) -> DisplayPopup<'_, B> {
        DisplayPopup::new(&self.backend, command)
    }

    fn find_window(&self, match_string: &str) -> FindWindow<'_, B> {
        FindWindow::new(&self.backend, match_string)
    }

    fn has_session(&self, target: &str) -> HasSession<'_, B> {
        HasSession::new(&self.backend, target)
    }

    fn capture_pane(&self, target: &str) -> CapturePane<'_, B> {
        CapturePane::new(&self.backend, target)
    }

    fn kill_session(&self, target: &str) -> KillSession<'_, B> {
        KillSession::new(&self.backend, target)
    }

    fn kill_window(&self) -> KillWindow<'_, B> {
        KillWindow::new(&self.backend)
    }

    fn list_clients(&self) -> ListClients<'_, B> {
        ListClients::new(&self.backend)
    }

    fn list_windows(&self) -> ListWindows<'_, B> {
        ListWindows::new(&self.backend)
    }

    fn move_window(&self, source: &str, target: &str) -> MoveWindow<'_, B> {
        MoveWindow::new(&self.backend, source, target)
    }

    fn new_session(&self) -> NewSession<'_, B> {
        NewSession::new(&self.backend)
    }

    fn new_window(&self) -> NewWindow<'_, B> {
        NewWindow::new(&self.backend)
    }

    fn refresh_client(&self, client: &str, flags: &str) -> RefreshClient<'_, B> {
        RefreshClient::new(&self.backend, client, flags)
    }

    fn rename_session(&self, new_name: &str) -> RenameSession<'_, B> {
        RenameSession::new(&self.backend, new_name)
    }

    fn rename_window(&self, new_name: &str) -> RenameWindow<'_, B> {
        RenameWindow::new(&self.backend, new_name)
    }

    fn respawn_pane(&self, target: WindowId) -> RespawnPane<'_, B> {
        RespawnPane::new(&self.backend, target)
    }

    fn run_later(&self, delay: Duration, command: &str) -> RunLater<'_, B> {
        RunLater::new(&self.backend, delay, command)
    }

    fn select_pane(&self, input: PaneInput) -> SelectPane<'_, B> {
        SelectPane::new(&self.backend, input)
    }

    fn select_window(&self) -> SelectWindow<'_, B> {
        SelectWindow::new(&self.backend)
    }

    fn send_keys(&self) -> SendKeys<'_, B> {
        SendKeys::new(&self.backend)
    }

    fn sequence(&self) -> Sequence<'_, B> {
        Sequence::new(&self.backend)
    }

    fn set_option(&self, option: &str) -> SetOption<'_, B> {
        SetOption::new(&self.backend, option)
    }

    fn show_options(&self) -> ShowOptions<'_, B> {
        ShowOptions::new(&self.backend)
    }

    fn split_window(&self) -> SplitWindow<'_, B> {
        SplitWindow::new(&self.backend)
    }

    fn switch_client(&self, target: &str) -> SwitchClient<'_, B> {
        SwitchClient::new(&self.backend, target)
    }

    fn is_available(&self) -> bool {
        todo!()
    }
}

impl Client<RawBackend> {
    pub fn raw() -> Self {
        Self::with_backend(RawBackend::new())
    }
}

impl<B: Backend> Backend for &B {
    fn command<A: Args>(&self, args: &A) -> Command {
        (*self).command(args)
    }

    fn call<A: Args>(&self, args: &A) -> Result<CmdProcess, TmuxError> {
        (*self).call(args)
    }
}
