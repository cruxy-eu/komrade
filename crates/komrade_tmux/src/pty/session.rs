use std::fmt;
use std::path::Path;
use std::sync::Arc;

use komrade_pty::{
    AliveError, KillError, Pty, PtyName, PtySize, PtyWindow, RenameError, Running, RunningError,
    ScreenError, Sizing, StreamError, WindowError, WindowState,
};
use komrade_session::SeatError;

use crate::client::{Client, Execute, Operations, Sequence, whole_lines};
use crate::{CarriedOut, Context, TmuxError, WindowId};

use super::clients::Draws;
use super::running::running;
use super::seat::failed;
use super::{TmuxSession, TmuxStream, clients, exact};

/// Handle to a komrade session running as a tmux session.
pub struct TmuxPty<C: Context> {
    name: PtyName,
    target: String,
    ctx: Arc<C>,
}

impl<C: Context> TmuxPty<C> {
    /// The session called `name`, whether it is there or not.
    pub(super) fn called(name: PtyName, ctx: Arc<C>) -> Self {
        Self {
            target: exact(&name),
            name,
            ctx,
        }
    }

    /// The session `listed`, and no other: also once it is renamed.
    pub(super) fn of(listed: &TmuxSession, ctx: Arc<C>) -> Self {
        Self {
            name: PtyName::new(&listed.name),
            target: listed.target(),
            ctx,
        }
    }

    fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }

    /// What the active pane of its current window shows.
    pub(super) fn capture(&self) -> Result<String, TmuxError> {
        self.client().capture_pane(&self.target).execute()
    }

    /// The tmux ids and states of this session's windows, keyed by name.
    fn listed_windows(&self) -> Result<Vec<(WindowId, PtyWindow)>, WindowError> {
        let format = "#{window_id}\t#{window_name}\t#{pane_dead}\t#{pane_dead_status}";
        let lines = whole_lines("the windows", format, |format| {
            let tmux = self.client();
            let windows = tmux.list_windows().target_session(&self.target);
            Ok(windows.format(format).execute()?.lines)
        });
        let lines = lines.map_err(|_| WindowError::Failed)?;
        lines.iter().map(|line| parse_window(line)).collect()
    }

    fn window_id(&self, window: &str) -> Result<WindowId, WindowError> {
        self.listed_windows()?
            .into_iter()
            .find(|(_, w)| w.name == window)
            .map(|(id, _)| id)
            .ok_or_else(|| WindowError::NotFound(window.to_string()))
    }
}

/// The first line of a status line that says `line`.
fn stressed(line: &str) -> String {
    format!("#[reverse,bold] {} #[default]", line.replace('#', "##"))
}

/// Whether tmux failed because it has no session that is called or numbered so: `set-option` says `no such session`, and
/// `rename-session` says `can't find session`.
fn says_no_session(error: &TmuxError) -> bool {
    match error {
        TmuxError::CommandError(said) => {
            said.contains("no such session") || said.contains("can't find session")
        }
        TmuxError::NotAvailable
        | TmuxError::InvalidWindowId(_)
        | TmuxError::IoError(_)
        | TmuxError::CommandFailed
        | TmuxError::NoAnswer { .. }
        | TmuxError::NotRead { .. }
        | TmuxError::NotAsked => false,
    }
}

/// Why a window was not changed, or may have been.
fn not_changed(error: TmuxError) -> WindowError {
    match error.carried_out() {
        CarriedOut::NotKnown => WindowError::NotKnown {
            reason: error.to_string(),
        },
        CarriedOut::No => WindowError::Failed,
    }
}

/// The terminal of a pane, and the process that tmux started in it.
fn parse_pane(line: &str) -> Option<(&Path, u32)> {
    let (tty, first) = line.split_once('\t')?;
    Some((Path::new(tty), first.parse().ok()?))
}

/// Parse a `list-windows` line: id, name, whether the pane is dead, and its
/// exit status (empty while it runs).
fn parse_window(line: &str) -> Result<(WindowId, PtyWindow), WindowError> {
    let mut fields = line.split('\t');
    let (Some(id), Some(name), Some(dead), status) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(WindowError::Failed);
    };
    let state = if dead == "1" {
        WindowState::Exited(status.and_then(|s| s.parse().ok()).unwrap_or(-1))
    } else {
        WindowState::Running
    };
    let id = WindowId::new(id).map_err(|_| WindowError::Failed)?;
    Ok((
        id,
        PtyWindow {
            name: name.to_string(),
            state,
        },
    ))
}

impl<C: Context> fmt::Debug for TmuxPty<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TmuxPty").field("name", &self.name).finish()
    }
}

/// What [`TmuxSeat`](super::TmuxSeat) does with one session.
impl<C: Context> TmuxPty<C> {
    /// Shows it in this terminal, until I detach.
    pub(super) fn attach(&self) -> Result<(), SeatError> {
        self.client()
            .attach_session(&self.target)
            .execute()
            .map_err(|_| not_attached())?;
        Ok(())
    }

    /// Shows it in the client of the user that was used last.
    pub(super) fn switch_to(&self) -> Result<(), SeatError> {
        let client = clients::of_the_user(&self.client()).map_err(failed)?;
        let Some(client) = client else {
            return Err(SeatError::NobodyThere);
        };
        self.switch_client(&client)
    }

    /// Shows it in the client called `client`.
    pub(super) fn switch_client(&self, client: &str) -> Result<(), SeatError> {
        self.client()
            .switch_client(&self.target)
            .client(client)
            .execute()
            .map_err(|_| not_attached())?;
        Ok(())
    }

    /// Shows the session called `to` in every client of the user that shows this one. A stream ends with its session.
    pub(super) fn send_clients_to(&self, to: &PtyName) -> Result<(), SeatError> {
        let clients = clients::showing(&self.client(), &self.target).map_err(failed)?;
        for client in clients
            .iter()
            .filter(|client| client.draws == Draws::Window)
        {
            self.client()
                .switch_client(&exact(to))
                .client(&client.name)
                .execute()
                .map_err(|_| not_attached())?;
        }
        Ok(())
    }

    /// Shows `lines` on its status line, the first one stressed: the session's own `status` and `status-format`, so no other
    /// session's status line changes. tmux shows five lines at most.
    pub(super) fn announce(&self, lines: &[String]) -> Result<(), SeatError> {
        let lines = &lines[..lines.len().min(5)];
        let mut options = vec![(
            "status".to_string(),
            match lines.len() {
                0 | 1 => "on".to_string(),
                n => n.to_string(),
            },
        )];
        for (index, line) in lines.iter().enumerate() {
            let styled = if index == 0 {
                stressed(line)
            } else {
                format!(" {}", line.replace('#', "##"))
            };
            options.push((format!("status-format[{index}]"), styled));
        }
        for (option, value) in options {
            self.client()
                .set_option(&option)
                .target(&self.target)
                .value(&value)
                .execute()
                .map_err(|_| not_announced())?;
        }
        Ok(())
    }
}

fn not_attached() -> SeatError {
    SeatError::Failed {
        reason: "failed to attach".to_owned(),
    }
}

fn not_announced() -> SeatError {
    SeatError::Failed {
        reason: "failed to announce".to_owned(),
    }
}

impl<C: Context + 'static> Pty for TmuxPty<C> {
    type Stream = TmuxStream<C>;

    fn stream(&self, size: PtySize, sizing: Sizing) -> exn::Result<TmuxStream<C>, StreamError> {
        Ok(TmuxStream::open(&self.target, size, sizing, &self.ctx)?)
    }

    fn screen(&self) -> exn::Result<String, ScreenError> {
        let screen = self.capture().map_err(|error| ScreenError::NotRead {
            reason: error.to_string(),
        })?;
        Ok(screen)
    }

    fn running(&self) -> exn::Result<Running, RunningError> {
        let not_known = |reason: String| RunningError::NotKnown { reason };
        // A pane that is dead stays without a process, and has nothing to lose.
        let format = "#{pane_dead}\t#{pane_tty}\t#{pane_pid}";
        let listed = whole_lines("the panes", format, |format| {
            let panes = self.client().list_panes(&self.target, format).execute()?;
            Ok(panes.lines().map(str::to_owned).collect())
        });
        for line in listed.map_err(|error| not_known(error.to_string()))? {
            let (state, pane) = line.split_once('\t').unwrap_or((&line, ""));
            let alive = match state {
                "0" => parse_pane(pane),
                "1" => continue,
                _ => None,
            };
            let (tty, first) = alive.ok_or_else(|| {
                not_known(format!("tmux does not say what runs in a pane: {line:?}"))
            })?;
            match running(tty, first).map_err(|error| not_known(error.to_string()))? {
                Running::Nothing => {}
                Running::AProgram => return Ok(Running::AProgram),
            }
        }
        Ok(Running::Nothing)
    }

    fn rename(&self, to: &PtyName, whom: &str) -> exn::Result<(), RenameError> {
        let client = self.client();
        let says_whom = client.set_option(TmuxSession::RENAMED_FOR).value(whom);
        // One call, so that a komrade that is killed leaves no session with a new name that does not say whose it is.
        Sequence::new(self.ctx.backend())
            .then(&says_whom.target(&self.target))
            .then(&client.rename_session(to.as_str()).target(&self.target))
            .execute()
            .map_err(|error| match error.carried_out() {
                CarriedOut::NotKnown => RenameError::NotKnown {
                    to: to.clone(),
                    reason: error.to_string(),
                },
                CarriedOut::No if says_no_session(&error) => RenameError::NotThere,
                CarriedOut::No => RenameError::Failed(to.clone()),
            })?;
        Ok(())
    }

    fn is_alive(&self) -> exn::Result<bool, AliveError> {
        let alive = self
            .client()
            .has_session(&self.target)
            .execute()
            .map_err(|_| AliveError::Failed)?;
        Ok(alive)
    }

    fn kill(&self) -> exn::Result<(), KillError> {
        self.client()
            .kill_session(&self.target)
            .execute()
            .map_err(|error| match error.carried_out() {
                CarriedOut::NotKnown => KillError::NotKnown {
                    reason: error.to_string(),
                },
                CarriedOut::No => KillError::Failed,
            })?;
        Ok(())
    }

    fn name(&self) -> &PtyName {
        &self.name
    }

    fn run_window(&self, window: &str, cmd: &str, cwd: &Path) -> exn::Result<(), WindowError> {
        let cwd = cwd.to_string_lossy();
        // Open the window on a placeholder, keep it after exit, then swap in the
        // real command: even a command that ends at once leaves its status.
        let created = self
            .client()
            .new_window()
            .detached()
            .print()
            .format("#{window_id}")
            .target_session(&self.target)
            .name(window)
            .start_directory(&cwd)
            .shell_command("cat")
            .execute()
            .map_err(not_changed)?;
        let id = created
            .line
            .as_deref()
            .and_then(|line| WindowId::new(line).ok())
            .ok_or_else(|| WindowError::NotKnown {
                reason: "tmux did not say which window it opened".to_owned(),
            })?;
        self.client()
            .set_option("remain-on-exit")
            .window()
            .target(&id.to_string())
            .value("on")
            .execute()
            .map_err(|_| WindowError::Failed)?;
        self.client()
            .respawn_pane(id)
            .kill()
            .start_directory(&cwd)
            .shell_command(cmd)
            .execute()
            .map_err(not_changed)?;
        Ok(())
    }

    fn windows(&self) -> exn::Result<Vec<PtyWindow>, WindowError> {
        Ok(self
            .listed_windows()?
            .into_iter()
            .map(|(_, window)| window)
            .collect())
    }

    fn kill_window(&self, window: &str) -> exn::Result<(), WindowError> {
        let id = self.window_id(window)?;
        self.client()
            .kill_window()
            .target(id)
            .execute()
            .map_err(not_changed)?;
        Ok(())
    }

    fn rename_window(&self, window: &str, to: &str) -> exn::Result<(), WindowError> {
        let id = self.window_id(window)?;
        self.client()
            .rename_window(to)
            .target(id)
            .execute()
            .map_err(not_changed)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MockContext;
    use crate::client::test_helpers::{CUT, MockBackend};
    use crate::client::with_end;

    fn mock_pty() -> TmuxPty<MockContext> {
        let ctx = Arc::new(MockContext::new(MockBackend::new().with_stdout("")));
        TmuxPty::called(PtyName::new("fix-login"), ctx)
    }

    fn last_args(pty: &TmuxPty<MockContext>) -> Vec<String> {
        pty.ctx.backend().last_args()
    }

    #[test]
    fn switch_to_switches_the_client_of_the_user_to_the_exact_session() {
        let ctx = Arc::new(MockContext::new(MockBackend::new().with_responses(vec![
            "/dev/ttys004\t40\t$1\t10\t 7 \tattached,UTF-8\n/dev/ttys009\t90\t$1\t20\t 7  90 \tattached,UTF-8\n",
            "/dev/ttys009",
            "",
        ])));
        let pty = TmuxPty::called(PtyName::new("fix-login"), ctx);

        pty.switch_to().unwrap();

        assert_eq!(
            last_args(&pty),
            ["switch-client", "-c", "/dev/ttys004", "-t", "=fix-login:"]
        );
    }

    #[test]
    fn a_session_is_not_shown_when_only_streams_are_open() {
        let ctx = Arc::new(MockContext::new(MockBackend::new().with_responses(vec![
            "/dev/ttys009\t90\t$1\t20\t 7  90 \tattached,UTF-8\n",
            "/dev/ttys009",
        ])));
        let pty = TmuxPty::called(PtyName::new("fix-login"), ctx);

        let error = pty.switch_to().unwrap_err();

        assert_eq!(error, SeatError::NobodyThere);
        assert_eq!(last_args(&pty)[0], "display-message");
    }

    #[test]
    fn switch_client_switches_the_client_it_is_told_to_the_exact_session() {
        let pty = mock_pty();
        pty.switch_client("/dev/ttys004").unwrap();
        assert_eq!(
            last_args(&pty),
            vec!["switch-client", "-c", "/dev/ttys004", "-t", "=fix-login:"]
        );
    }

    #[test]
    fn nothing_runs_in_a_pane_that_is_dead_and_what_tmux_says_otherwise_is_not_known() {
        let running = |says: &str| {
            let ctx = Arc::new(MockContext::new(MockBackend::new().with_stdout(says)));
            let running = TmuxPty::called(PtyName::new("fix-login"), ctx).running();
            running.map_err(drop)
        };
        assert_eq!(running("1\t/dev/no-such-tty\t40\n"), Ok(Running::Nothing));
        for says in [
            "\t/dev/no-such-tty\t40\n",
            "no\n",
            "0\t/dev/tty\n",
            "2\t\t\n",
            &format!("1\t{CUT}\n"),
            &format!("1\t/dev/no-such-tty\t40\n{CUT}\n"),
        ] {
            assert_eq!(running(says), Err(()), "{says:?}");
        }
    }

    #[test]
    fn its_screen_is_what_its_active_pane_shows() {
        let ctx = Arc::new(MockContext::new(MockBackend::new().with_stdout("$ ls\n")));
        let pty = TmuxPty::called(PtyName::new("fix-login"), ctx);

        assert_eq!(pty.screen().unwrap(), "$ ls\n");
        assert_eq!(
            last_args(&pty),
            vec!["capture-pane", "-p", "-t", "=fix-login:"]
        );
    }

    #[test]
    fn a_rename_that_tmux_did_not_answer_may_have_renamed_it() {
        let hangs = MockBackend::new().with_no_answer_to(&["set-option"]);
        let not_read = MockBackend::new().with_unread_answer_to(&["set-option"]);
        let refuses = MockBackend::new().with_refusal("duplicate session: login");
        let rename = |tmux: MockBackend| {
            let pty = TmuxPty::called(PtyName::new("claude"), Arc::new(MockContext::new(tmux)));
            pty.rename(&PtyName::new("login"), "a1b2c3d4").unwrap_err()
        };

        for said in [rename(hangs), rename(not_read)] {
            assert!(matches!(*said, RenameError::NotKnown { .. }), "{said}");
        }
        let refused = rename(refuses);
        assert!(matches!(*refused, RenameError::Failed(_)), "{refused}");
    }

    #[test]
    fn its_clients_are_sent_to_another_session_one_by_one_and_its_streams_stay() {
        let ctx = Arc::new(MockContext::new(MockBackend::new().with_responses(vec![
            "/dev/ttys001\t10\t$1\t5\t 7 \tattached,UTF-8\n/dev/ttys009\t90\t$1\t9\t 7  90 \tattached,UTF-8\n/dev/ttys004\t40\t$1\t7\t 7 \tattached,UTF-8\n",
            "",
            "",
        ])));
        let pty = TmuxPty::called(PtyName::new("fix-login"), ctx);

        pty.send_clients_to(&PtyName::new("komrade-lobby")).unwrap();
        let format = with_end(clients::FORMAT);

        assert_eq!(
            pty.ctx.backend().all_args(),
            vec![
                vec!["list-clients", "-F", &format, "-t", "=fix-login:"],
                vec![
                    "switch-client",
                    "-c",
                    "/dev/ttys001",
                    "-t",
                    "=komrade-lobby:"
                ],
                vec![
                    "switch-client",
                    "-c",
                    "/dev/ttys004",
                    "-t",
                    "=komrade-lobby:"
                ],
            ]
        );
    }

    #[test]
    fn news_shows_on_the_session_s_own_status_lines() {
        let pty = mock_pty();

        pty.announce(&[
            "KOMRADE  gmq/fix#1 is gone".to_string(),
            "slogan".to_string(),
        ])
        .unwrap();

        assert_eq!(
            pty.ctx.backend().all_args(),
            vec![
                vec!["set-option", "-t", "=fix-login:", "status", "2"],
                vec![
                    "set-option",
                    "-t",
                    "=fix-login:",
                    "status-format[0]",
                    "#[reverse,bold] KOMRADE  gmq/fix##1 is gone #[default]"
                ],
                vec![
                    "set-option",
                    "-t",
                    "=fix-login:",
                    "status-format[1]",
                    " slogan"
                ],
            ]
        );
    }

    #[test]
    fn rename_names_the_exact_session() {
        let pty = mock_pty();
        pty.rename(&PtyName::new("komrade/fix/claude"), "a1b2")
            .unwrap();
        let mark = [
            "set-option",
            "-t",
            "=fix-login:",
            "@komrade_session",
            "a1b2",
        ];
        let rename = ["rename-session", "-t", "=fix-login:", "komrade/fix/claude"];
        assert_eq!(last_args(&pty), [&mark[..], &[";"], &rename].concat());
    }

    #[test]
    fn attach_attaches_to_the_exact_session() {
        let pty = mock_pty();
        pty.attach().unwrap();
        let args = last_args(&pty);
        assert!(args.contains(&"attach-session".to_string()));
        assert!(args.windows(2).any(|w| w == ["-t", "=fix-login:"]));
    }

    #[test]
    fn run_window_opens_keeps_and_respawns_the_window() {
        let ctx = Arc::new(MockContext::new(
            MockBackend::new().with_responses(vec!["@7", "", ""]),
        ));
        let pty = TmuxPty::called(PtyName::new("fix-login"), ctx);
        pty.run_window("testing", "cargo test", Path::new("/work/fix-login"))
            .unwrap();

        let calls = pty.ctx.backend().all_args();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0][0], "new-window");
        assert!(calls[0].windows(2).any(|w| w == ["-t", "=fix-login:"]));
        assert!(calls[0].windows(2).any(|w| w == ["-n", "testing"]));
        assert_eq!(
            calls[1],
            vec!["set-option", "-w", "-t", "@7", "remain-on-exit", "on"]
        );
        assert_eq!(
            calls[2],
            vec![
                "respawn-pane",
                "-k",
                "-c",
                "/work/fix-login",
                "-t",
                "@7",
                "cargo test"
            ]
        );
    }

    #[test]
    fn a_window_that_tmux_did_not_answer_for_may_be_open_or_run_its_command() {
        let run = |tmux: MockBackend| {
            let ctx = Arc::new(MockContext::new(tmux.with_responses(vec!["@7", "", ""])));
            let pty = TmuxPty::called(PtyName::new("fix-login"), ctx);
            let ran = pty.run_window("testing", "cargo test", Path::new("/work/fix-login"));
            ran.unwrap_err()
        };

        for command in [&["new-window"], &["respawn-pane"]] {
            let hangs = run(MockBackend::new().with_no_answer_to(command));
            let not_read = run(MockBackend::new().with_unread_answer_to(command));
            for said in [hangs, not_read] {
                assert!(
                    matches!(*said, WindowError::NotKnown { .. }),
                    "{command:?}: {said}"
                );
            }
        }
        let refused = run(MockBackend::new().with_refusal("no space for new window"));
        // The command was not asked for yet.
        let before_it = run(MockBackend::new().with_no_answer_to(&["set-option"]));
        for said in [refused, before_it] {
            assert!(matches!(*said, WindowError::Failed), "{said}");
        }
    }

    #[test]
    fn a_window_that_tmux_did_not_answer_for_may_be_closed_or_have_its_new_name() {
        let listed = "@7\ttesting\t0\t\n";
        let pty = |tmux: MockBackend| {
            let ctx = Arc::new(MockContext::new(tmux.with_responses(vec![listed, ""])));
            TmuxPty::called(PtyName::new("fix-login"), ctx)
        };
        let kill = |tmux| pty(tmux).kill_window("testing").unwrap_err();
        let rename = |tmux| {
            let renamed = pty(tmux).rename_window("testing", "testing-1");
            renamed.unwrap_err()
        };

        for said in [
            kill(MockBackend::new().with_no_answer_to(&["kill-window"])),
            kill(MockBackend::new().with_unread_answer_to(&["kill-window"])),
            rename(MockBackend::new().with_no_answer_to(&["rename-window"])),
            rename(MockBackend::new().with_unread_answer_to(&["rename-window"])),
        ] {
            assert!(matches!(*said, WindowError::NotKnown { .. }), "{said}");
        }
        // Which window it is was not read, so nothing was asked of it.
        for said in [
            kill(MockBackend::new().with_no_answer_to(&["list-windows"])),
            rename(MockBackend::new().with_no_answer_to(&["list-windows"])),
        ] {
            assert!(matches!(*said, WindowError::Failed), "{said}");
        }
    }

    #[test]
    fn windows_reads_running_and_exited_windows() {
        let ctx = Arc::new(MockContext::new(
            MockBackend::new().with_stdout("@1\tshell\t0\t\n@7\ttesting\t1\t101\n"),
        ));
        let pty = TmuxPty::called(PtyName::new("fix-login"), ctx);
        assert_eq!(
            pty.windows().unwrap(),
            vec![
                PtyWindow {
                    name: "shell".into(),
                    state: WindowState::Running,
                },
                PtyWindow {
                    name: "testing".into(),
                    state: WindowState::Exited(101),
                },
            ]
        );
    }

    #[test]
    fn a_window_that_tmux_had_no_time_to_tell_of_does_not_run_and_did_not_exit() {
        for cut in ["", "@7\t", "@7\ttesting\t", "@7\ttesting\t1\t"] {
            let listed = format!("@1\tshell\t0\t\n{cut}{CUT}\n");
            let ctx = Arc::new(MockContext::new(MockBackend::new().with_stdout(&listed)));
            let windows = TmuxPty::called(PtyName::new("fix-login"), ctx).windows();
            assert!(windows.is_err(), "{cut:?}: {windows:?}");
        }
    }

    #[test]
    fn why_a_session_is_not_shown_is_what_tmux_said() {
        let cut = format!("/dev/ttys004\t{CUT}\n");
        let shown = |responses: Vec<&str>| {
            let tmux = MockBackend::new().with_responses(responses);
            let pty = TmuxPty::called(PtyName::new("fix"), Arc::new(MockContext::new(tmux)));
            pty.switch_to().unwrap_err().to_string()
        };
        let clients = "/dev/ttys004\t40\t$1\t10\t 7 \tattached,UTF-8\n";

        let said = shown(vec![&cut]);
        assert!(said.contains("the clients"), "{said}");
        // Nobody else is picked when the one that it is about is not known.
        let cut = format!("{CUT}\n");
        let said = shown(vec![clients, &cut]);
        assert!(said.contains("the client"), "{said}");
    }

    #[test]
    fn kill_kills_the_exact_session_on_the_default_server() {
        let pty = mock_pty();
        pty.kill().unwrap();
        let args = last_args(&pty);
        assert!(args.contains(&"kill-session".to_string()));
        assert!(!args.contains(&"-S".to_string()));
        assert!(args.windows(2).any(|w| w == ["-t", "=fix-login:"]));
    }
}
