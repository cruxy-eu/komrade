use std::process::{Command, Stdio};
use std::time::Duration;

use crate::prelude::*;

mod answer;
pub use answer::WaitsFor;
mod cmd;
pub use cmd::*;
mod raw;
pub use raw::RawBackend;

/// How long tmux may take for a command. It answers within milliseconds, and the first command waits for a new server to
/// read my configuration.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

pub trait Backend: Send + Sync {
    /// How long a command may take that waits for tmux alone.
    fn answers_within(&self) -> Duration {
        ANSWERS_WITHIN
    }

    /// tmux with `args`, ready to be started.
    fn command<A: Args>(&self, args: &A) -> Command;

    /// Runs tmux with `args`. What waits for me is only started here, and goes on until it ends.
    fn call<A: Args>(&self, args: &A, waits_for: WaitsFor) -> Result<CmdProcess, TmuxError> {
        let mut child = self
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        match waits_for {
            WaitsFor::Tmux => return answer::answered(child, self.answers_within()),
            WaitsFor::Me => {}
        }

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

impl<B: Backend> Backend for &B {
    fn command<A: Args>(&self, args: &A) -> Command {
        (*self).command(args)
    }

    fn answers_within(&self) -> Duration {
        (*self).answers_within()
    }

    fn call<A: Args>(&self, args: &A, waits_for: WaitsFor) -> Result<CmdProcess, TmuxError> {
        (*self).call(args, waits_for)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc::channel;

    use super::*;

    /// A line of `sh` in place of tmux, and how long it has.
    struct InPlaceOfTmux(String, Duration);

    impl Backend for InPlaceOfTmux {
        fn command<A: Args>(&self, _: &A) -> Command {
            let mut command = Command::new("sh");
            command.args(["-c", &self.0]);
            command
        }

        fn answers_within(&self) -> Duration {
            self.1
        }
    }

    const SHORT: Duration = Duration::from_millis(500);

    /// What `ask` comes to when `line` runs in place of tmux, and has `within` to answer.
    fn asked<T: Send + 'static>(
        line: &str,
        within: Duration,
        ask: impl FnOnce(&Client<InPlaceOfTmux>) -> T + Send + 'static,
    ) -> T {
        let tmux = Client::with_backend(InPlaceOfTmux(line.to_owned(), within));
        let (says, said) = channel();
        std::thread::spawn(move || says.send(ask(&tmux)));
        let said = said.recv_timeout(Duration::from_secs(5));
        said.expect("it does not wait for a tmux that hangs")
    }

    #[test]
    fn a_command_that_tmux_does_not_answer_is_given_up_and_ended() {
        let dir = tempfile::tempdir().unwrap();
        for says_nothing_more in ["", "exec >&- 2>&-;"] {
            let process = dir.path().join("process");
            let line = format!(
                "echo $$ >{}; {says_nothing_more} exec sleep 30",
                process.display()
            );

            let listed = asked(&line, SHORT, |tmux| {
                tmux.list_windows().execute().map(|it| it.lines)
            });
            let ended = asked(&line, SHORT, |tmux| tmux.kill_session("$3:").execute());

            assert!(
                matches!(listed, Err(TmuxError::NoAnswer { .. })),
                "{listed:?}"
            );
            assert!(
                matches!(ended, Err(TmuxError::NoAnswer { .. })),
                "{ended:?}"
            );
            assert!(!runs(&process), "nothing is left of it");
        }
    }

    /// Whether the process that wrote its ID to `file` is there.
    fn runs(file: &Path) -> bool {
        let process = std::fs::read_to_string(file).unwrap();
        let process = process.trim().parse().unwrap();
        let process = rustix::process::Pid::from_raw(process).unwrap();
        rustix::process::test_kill_process(process).is_ok()
    }

    #[test]
    fn whatever_tmux_says_in_time_is_read_whole() {
        let line = "head -c 300000 /dev/zero | tr '\\0' e >&2; head -c 300000 /dev/zero | tr '\\0' a; exit 1";
        let listed = asked(line, ANSWERS_WITHIN, |tmux| tmux.list_windows().execute());
        assert!(matches!(listed, Err(TmuxError::CommandError(said)) if said.len() == 300_000));

        let line = "head -c 300000 /dev/zero | tr '\\0' a";
        let listed = asked(line, ANSWERS_WITHIN, |tmux| {
            tmux.list_windows().execute().unwrap().lines
        });
        assert_eq!(listed[0].len(), 300_000);
    }

    #[test]
    fn what_waits_for_me_is_never_given_up() {
        let line = "sleep 0.8; exit 3";
        let popup = asked(line, SHORT, |tmux| tmux.display_popup("ask").execute());
        assert_eq!(popup.unwrap(), Some(3));

        let attached = asked("sleep 0.8", SHORT, |tmux| {
            tmux.attach_session("$3:").execute()
        });
        assert!(attached.is_ok());
    }
}
