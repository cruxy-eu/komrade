use std::process::{Command, Stdio};
use std::time::Duration;

use crate::prelude::*;

mod answer;
pub use answer::WaitsFor;
mod hangs;
pub use hangs::Hangs;
mod cmd;
pub use cmd::*;
mod raw;
pub use raw::RawBackend;

/// How long tmux may take for a command. It answers within milliseconds.
pub(crate) const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

/// How long it may take for one that may start the server. A client that is ended before that takes its session with it.
const STARTS_WITHIN: Duration = Duration::from_secs(60);

pub trait Backend: Send + Sync {
    /// How long a command may take that waits for tmux alone.
    fn answers_within(&self) -> Duration {
        ANSWERS_WITHIN
    }

    /// How long a command may take that may start the server.
    fn starts_within(&self) -> Duration {
        STARTS_WITHIN
    }

    /// Whether tmux hangs, for all who ask it through this.
    fn hangs(&self) -> &Hangs;

    /// tmux with `args`, ready to be started.
    fn command<A: Args>(&self, args: &A) -> Command;

    /// Runs tmux with `args`, once it does not hang. What waits for me is only started here, and goes on until it ends.
    fn call<A: Args>(&self, args: &A, waits_for: WaitsFor) -> Result<CmdProcess, TmuxError> {
        let gives_up_after = match waits_for {
            WaitsFor::Tmux => Some(self.answers_within()),
            WaitsFor::TmuxThatStarts => Some(self.starts_within()),
            WaitsFor::Me => None,
        };
        if gives_up_after.is_some() && !self.hangs().ended(self.answers_within()) {
            return Err(TmuxError::NotAsked);
        }
        let mut child = self
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(within) = gives_up_after {
            let answered = answer::answered(child, within);
            if matches!(answered, Err(TmuxError::NoAnswer { .. })) {
                let waits = self.hangs().began(self.command(&hangs::Question));
                if let Err(error) = waits {
                    tracing::warn!(%error, "tmux is asked again without knowing that it answers");
                }
            }
            return answered;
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
    fn default_shell(&self) -> AskDefaultShell<'_, B>;
    fn display_message(&self, message: &str) -> DisplayMessage<'_, B>;
    fn display_popup(&self, command: &str) -> DisplayPopup<'_, B>;
    fn find_window(&self, match_string: &str) -> FindWindow<'_, B>;
    fn has_session(&self, target: &str) -> HasSession<'_, B>;
    fn kill_session(&self, target: &str) -> KillSession<'_, B>;
    fn kill_window(&self) -> KillWindow<'_, B>;
    fn list_clients(&self, format: &str) -> ListClients<'_, B>;
    fn list_panes(&self, session: &str, format: &str) -> ListPanes<'_, B>;
    fn list_windows(&self, format: &str) -> ListWindows<'_, B>;
    fn move_window(&self, source: &str, target: &str) -> MoveWindow<'_, B>;
    fn new_session(&self) -> NewSession<'_, B>;
    fn new_window(&self) -> NewWindow<'_, B>;
    fn refresh_client(&self, client: &str, flags: &str) -> RefreshClient<'_, B>;
    fn rename_session(&self, new_name: &str) -> RenameSession<'_, B>;
    fn rename_window(&self, new_name: &str) -> RenameWindow<'_, B>;
    fn respawn_pane(&self, target: WindowId) -> RespawnPane<'_, B>;
    fn select_window(&self) -> SelectWindow<'_, B>;
    fn send_keys(&self) -> SendKeys<'_, B>;
    fn sequence(&self) -> Sequence<'_, B>;
    fn set_option(&self, option: &str) -> SetOption<'_, B>;
    fn show_options(&self) -> ShowOptions<'_, B>;
    fn split_window(&self) -> SplitWindow<'_, B>;
    fn swap_option(&self, option: &str, from: &str, to: &str) -> SwapOption<'_, B>;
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

    fn default_shell(&self) -> AskDefaultShell<'_, B> {
        AskDefaultShell::new(&self.backend)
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

    fn list_clients(&self, format: &str) -> ListClients<'_, B> {
        ListClients::new(&self.backend, format)
    }

    fn list_panes(&self, session: &str, format: &str) -> ListPanes<'_, B> {
        ListPanes::new(&self.backend, session, format)
    }

    fn list_windows(&self, format: &str) -> ListWindows<'_, B> {
        ListWindows::new(&self.backend, format)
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

    fn swap_option(&self, option: &str, from: &str, to: &str) -> SwapOption<'_, B> {
        SwapOption::new(&self.backend, option, from, to)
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

    fn starts_within(&self) -> Duration {
        (*self).starts_within()
    }

    fn hangs(&self) -> &Hangs {
        (*self).hangs()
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

    /// A line of `sh` in place of tmux, which has its arguments, and how long it has.
    struct InPlaceOfTmux(String, Duration, Hangs);

    impl Backend for InPlaceOfTmux {
        fn command<A: Args>(&self, args: &A) -> Command {
            let mut said = test_helpers::ArgCapture::new();
            args.apply(&mut said);
            let mut command = Command::new("sh");
            command.args(["-c", &self.0, "tmux"]).args(said.args);
            command
        }

        fn answers_within(&self) -> Duration {
            self.1
        }

        fn starts_within(&self) -> Duration {
            6 * self.1
        }

        fn hangs(&self) -> &Hangs {
            &self.2
        }
    }

    const SHORT: Duration = Duration::from_millis(500);

    /// What `ask` comes to when `line` runs in place of tmux, and has `within` to answer.
    fn asked<T: Send + 'static>(
        line: &str,
        within: Duration,
        ask: impl FnOnce(&Client<InPlaceOfTmux>) -> T + Send + 'static,
    ) -> T {
        let tmux = Client::with_backend(InPlaceOfTmux(line.to_owned(), within, Hangs::default()));
        let (says, said) = channel();
        std::thread::spawn(move || says.send(ask(&tmux)));
        let said = said.recv_timeout(Duration::from_secs(5));
        said.expect("it does not wait for a tmux that hangs")
    }

    #[test]
    fn a_command_that_was_killed_did_not_say_that_it_failed() {
        type Asks = fn(&Client<InPlaceOfTmux>) -> Result<(), TmuxError>;
        let types: Asks = |tmux| {
            let enter = tmux.send_keys().target("%3").key("Enter");
            tmux.sequence().then(&enter).execute()
        };
        let starts: Asks = |tmux| tmux.new_session().execute().map(drop);
        let ends: Asks = |tmux| tmux.kill_session("$3:").execute();
        let renames: Asks = |tmux| tmux.rename_session("login").target("$3:").execute();
        let opens: Asks = |tmux| tmux.new_window().execute().map(drop);
        let splits: Asks = |tmux| tmux.split_window().execute().map(drop);
        for asks in [types, starts, ends, renames, opens, splits] {
            let killed = asked("kill -9 $$", SHORT, asks);
            let refused = asked("echo no pane >&2; exit 1", SHORT, asks);

            assert!(
                matches!(killed, Err(TmuxError::NotRead { .. })),
                "{killed:?}"
            );
            let said =
                matches!(&refused, Err(TmuxError::CommandError(said)) if said == "no pane\n");
            assert!(said, "{refused:?}");
        }
    }

    #[test]
    fn a_command_that_tmux_does_not_answer_is_given_up_and_ended() {
        let dir = tempfile::tempdir().unwrap();
        for says_nothing_more in ["", "exec >&- 2>&-;"] {
            let process = dir.path().join("process");
            let line = format!(
                "[ $1 = list-sessions ] && exit; echo $$ >{}; {says_nothing_more} exec sleep 30",
                process.display()
            );

            let listed = asked(&line, SHORT, |tmux| {
                tmux.list_windows("#{window_id}").execute()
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
    fn a_tmux_that_hangs_is_asked_one_thing_until_it_answers_or_is_gone() {
        for comes_back in ["exit 0", "echo no server running on /tmp/x >&2; exit 1"] {
            let dir = tempfile::tempdir().unwrap();
            let (hangs, asked_for) = (dir.path().join("hangs"), dir.path().join("asked"));
            std::fs::write(&hangs, "").unwrap();
            let line = format!(
                "echo $1 >>{asked_for}; while [ -e {hangs} ]; do sleep 0.05; done; {comes_back}",
                asked_for = asked_for.display(),
                hangs = hangs.display(),
            );
            let commands = || std::fs::read_to_string(&asked_for).unwrap();
            let tmux = Client::with_backend(InPlaceOfTmux(line, SHORT, Hangs::default()));

            let listed = tmux.list_windows("#{window_id}").execute();
            assert!(
                matches!(listed, Err(TmuxError::NoAnswer { .. })),
                "{listed:?}"
            );
            for _ in 0..2 {
                let started = tmux.new_session().execute().map(drop);
                assert!(matches!(started, Err(TmuxError::NotAsked)), "{started:?}");
            }
            assert_eq!(commands(), "list-windows\nlist-sessions\n");

            std::fs::remove_file(&hangs).unwrap();
            let started = tmux.new_session().execute().map(drop);
            assert!(!matches!(started, Err(TmuxError::NotAsked)), "{started:?}");
            assert_eq!(commands(), "list-windows\nlist-sessions\nnew-session\n");
        }
    }

    #[test]
    fn a_command_that_may_start_the_server_has_the_time_that_my_configuration_takes() {
        let started = asked("sleep 0.8", SHORT, |tmux| tmux.new_session().execute());
        assert!(started.is_ok());
    }

    #[test]
    fn whatever_tmux_says_in_time_is_read_whole() {
        let line = "head -c 300000 /dev/zero | tr '\\0' e >&2; head -c 300000 /dev/zero | tr '\\0' a; exit 1";
        let listed = asked(line, ANSWERS_WITHIN, |tmux| {
            tmux.list_windows("#{window_id}").execute()
        });
        assert!(matches!(listed, Err(TmuxError::CommandError(said)) if said.len() == 300_000));

        let line = "head -c 300000 /dev/zero | tr '\\0' a";
        let listed = asked(line, ANSWERS_WITHIN, |tmux| {
            tmux.capture_pane("=x:").execute().unwrap()
        });
        assert_eq!(listed.len(), 300_000);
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
