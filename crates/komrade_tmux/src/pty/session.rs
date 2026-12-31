use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use exn::bail;
use komrade_pty::{
    AliveError, KillError, Pty, PtyName, PtySize, PtyWindow, RenameError, ScreenError, Sizing,
    StreamError, TypeError, WindowError, WindowState,
};
use komrade_session::SeatError;

use crate::client::{Backend as _, Client, Execute, Operations, PaneInput, Sequence, literal};
use crate::{CarriedOut, Context, TmuxError, WindowId};

use super::clients::Draws;
use super::in_front::{InFront, InFrontError, in_front};
use super::tty::{self, Reads};
use super::{TmuxSession, TmuxStream, clients, exact};

/// How long a program that the shell runs in its own group is taken for one that asks something. After that it is
/// taken for one in the background, which may run for ever.
const CHILD_MAY_ASK_FOR: Duration = Duration::from_secs(2);

/// When tmux itself lets keys into a pane again that they were kept out of: whoever kept them out may be gone.
const KEYS_KEPT_OUT_FOR: Duration = Duration::from_secs(15);

/// Handle to a komrade session running as a tmux session.
pub struct TmuxPty<C: Context> {
    name: PtyName,
    target: String,
    /// Where a line is typed, once one was. It stays that pane, whatever I do in the session.
    typed_in: OnceLock<Pane>,
    /// Says who is in front in a terminal with this shell: [`in_front`], but in a test.
    in_front: fn(&Path, u32) -> Result<InFront, InFrontError>,
    /// Since when nothing but a child of the shell, which may ask something, has kept a line from being typed.
    child_since: Mutex<Option<Instant>>,
    /// How long that keeps it: [`CHILD_MAY_ASK_FOR`], but in a test.
    child_may_ask_for: Duration,
    /// Set once the status line of the session says why no key reaches the pane.
    says_why: OnceLock<()>,
    ctx: Arc<C>,
}

/// A pane of a session.
struct Pane {
    /// As `%3`, which no other pane has while the server runs.
    id: String,
    /// The terminal that its shell reads.
    tty: PathBuf,
    /// The process that tmux started in it.
    shell: u32,
}

impl<C: Context> TmuxPty<C> {
    /// The session called `name`, whether it is there or not.
    pub(super) fn called(name: PtyName, ctx: Arc<C>) -> Self {
        Self {
            target: exact(&name),
            typed_in: OnceLock::new(),
            in_front,
            child_since: Mutex::default(),
            child_may_ask_for: CHILD_MAY_ASK_FOR,
            says_why: OnceLock::new(),
            name,
            ctx,
        }
    }

    /// The session `listed`, and no other: also once it is renamed.
    pub(super) fn of(listed: &TmuxSession, ctx: Arc<C>) -> Self {
        Self {
            name: PtyName::new(&listed.name),
            target: listed.target(),
            typed_in: OnceLock::new(),
            in_front,
            child_since: Mutex::default(),
            child_may_ask_for: CHILD_MAY_ASK_FOR,
            says_why: OnceLock::new(),
            ctx,
        }
    }

    fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }

    /// The commands that let keys into `pane` again, and give the session back the status line that I configured.
    fn keys_in(&self, pane: &str) -> Sequence<'_, C::Backend> {
        let client = Client::with_backend(self.ctx.backend());
        let sequence = Sequence::new(self.ctx.backend());
        let sequence = sequence.then(&client.select_pane(PaneInput::On).target(pane));
        if self.says_why.get().is_none() {
            return sequence;
        }
        let as_configured = |option| client.set_option(option).unset().target(pane);
        sequence
            .then(&as_configured("status"))
            .then(&as_configured("status-format"))
    }

    /// Whether the session has a status line of its own, which a hook of mine may have given it.
    fn has_its_own_status(&self) -> Result<bool, TmuxError> {
        let own = self
            .client()
            .show_options()
            .target(&self.target)
            .execute()?;
        Ok(own.lines.iter().any(|line| line.starts_with("status")))
    }

    /// What the active pane of its current window shows.
    pub(super) fn capture(&self) -> Result<String, TmuxError> {
        self.client().capture_pane(&self.target).execute()
    }

    /// The pane to type in: the active one of its current window when it is first asked for.
    fn pane(&self) -> Result<&Pane, TypeError> {
        if let Some(pane) = self.typed_in.get() {
            return Ok(pane);
        }
        let said = self
            .client()
            .display_message("#{pane_id}\t#{pane_tty}\t#{pane_pid}")
            .target(&self.target)
            .execute()
            .map_err(not_typed)?;
        let pane = parse_pane(&said).ok_or_else(|| TypeError::NotTyped {
            reason: format!("tmux does not say which pane it has: {said:?}"),
        })?;
        Ok(self.typed_in.get_or_init(|| pane))
    }

    /// Whether what is typed in `pane` now reaches the shell of it, in its line editor.
    fn is_ready(&self, pane: &Pane) -> Result<bool, TypeError> {
        let in_front = self.takes_keys(pane)?;
        let mut child_since = self
            .child_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if in_front != Some(InFront::ShellOrChild) {
            *child_since = None;
            return Ok(in_front == Some(InFront::Shell));
        }
        let since = child_since.get_or_insert_with(Instant::now);
        Ok(since.elapsed() >= self.child_may_ask_for)
    }

    /// Who takes each key that is typed in `pane` now. None when nobody does.
    fn takes_keys(&self, pane: &Pane) -> Result<Option<InFront>, TypeError> {
        if tty::reads(&pane.tty).map_err(not_typed)? == Reads::WholeLines {
            return Ok(None);
        }
        let in_front = (self.in_front)(&pane.tty, pane.shell).map_err(not_typed)?;
        if in_front == InFront::Another {
            return Ok(None);
        }
        // While I scroll back in it, tmux takes the keys itself.
        let in_mode = self
            .client()
            .display_message("#{pane_in_mode}")
            .target(&pane.id)
            .execute()
            .map_err(not_typed)?;
        Ok((in_mode.trim() == "0").then_some(in_front))
    }

    /// The tmux ids and states of this session's windows, keyed by name.
    fn listed_windows(&self) -> Result<Vec<(WindowId, PtyWindow)>, WindowError> {
        let output = self
            .client()
            .list_windows()
            .target_session(&self.target)
            .format("#{window_id}\t#{window_name}\t#{pane_dead}\t#{pane_dead_status}")
            .execute()
            .map_err(|_| WindowError::Failed)?;
        output.lines.iter().map(|line| parse_window(line)).collect()
    }

    fn window_id(&self, window: &str) -> Result<WindowId, WindowError> {
        self.listed_windows()?
            .into_iter()
            .find(|(_, w)| w.name == window)
            .map(|(id, _)| id)
            .ok_or_else(|| WindowError::NotFound(window.to_string()))
    }
}

fn not_typed(error: impl fmt::Display) -> TypeError {
    TypeError::NotTyped {
        reason: error.to_string(),
    }
}

/// The line of `sh` with which the server runs `commands` by the program `tmux`, when `pane` takes no keys by then. It
/// says nothing, because tmux would show me that.
fn if_still_kept_out(tmux: &Path, pane: &str, commands: &str) -> String {
    let tmux = tmux.to_string_lossy().replace('\'', r"'\''");
    let tmux = literal(&tmux);
    format!(
        "'{tmux}' -S #{{q:socket_path}} if-shell -F -t '{pane}' '##{{pane_input_off}}' '{commands}' >/dev/null 2>&1 || :"
    )
}

/// The first line of a status line that says `line`.
fn stressed(line: &str) -> String {
    format!("#[reverse,bold] {} #[default]", line.replace('#', "##"))
}

/// Where `program` is, for a server that may have another `PATH`.
fn on_the_path(program: &OsStr) -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|directory| directory.join(program))
        .find(|file| file.is_file())
        .unwrap_or_else(|| program.into())
}

/// `text` as tmux reads it back. A `;` at the end of an argument ends a tmux command, unless a `\` is before it.
fn as_one_argument(text: &str) -> String {
    match text.strip_suffix(';') {
        Some(rest) => format!("{rest}\\;"),
        None => text.to_owned(),
    }
}

/// Reads the id of a pane, its terminal and its process.
fn parse_pane(said: &str) -> Option<Pane> {
    let mut fields = said.trim_end().split('\t');
    let (id, tty, shell) = (fields.next()?, fields.next()?, fields.next()?);
    Some(Pane {
        id: id.to_owned(),
        tty: tty.into(),
        shell: shell.parse().ok()?,
    })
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
        let client = clients::of_the_user(&self.client()).map_err(|_| not_attached())?;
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
        let clients = clients::showing(&self.client(), &self.target).map_err(|_| not_attached())?;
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

    fn type_line(&self, line: &str) -> exn::Result<(), TypeError> {
        let pane = self.pane()?;
        if !self.is_ready(pane)? {
            bail!(TypeError::NotReady);
        }
        let client = self.client();
        let text = client.send_keys().target(&pane.id).literal();
        self.keys_in(&pane.id)
            .then(&text.key(&as_one_argument(line)))
            .then(&client.send_keys().target(&pane.id).key("Enter"))
            .execute()
            .map_err(|error| match error.carried_out() {
                CarriedOut::NotKnown => TypeError::NotKnown {
                    reason: error.to_string(),
                },
                CarriedOut::No => not_typed(error),
            })?;
        Ok(())
    }

    fn keep_keys_out(&self, why: &str) -> exn::Result<(), TypeError> {
        let pane = &self.pane()?.id;
        if !self.has_its_own_status().map_err(not_typed)? {
            let _ = self.says_why.set(());
        }
        let keys_in = self.keys_in(pane);
        let commands: Vec<String> = keys_in.args().to_vec();
        let tmux = self.ctx.backend().command(&keys_in);
        let tmux = on_the_path(tmux.get_program());
        let forgotten = if_still_kept_out(&tmux, pane, &commands.join(" "));
        let client = self.client();
        // No key is kept out unless the server is sure to let them in again.
        let mut commands = Sequence::new(self.ctx.backend())
            .then(&client.run_later(KEYS_KEPT_OUT_FOR, &forgotten));
        if self.says_why.get().is_some() {
            let status = |option| client.set_option(option).target(pane);
            commands = commands
                .then(&status("status").value("on"))
                .then(&status("status-format[0]").value(&stressed(why)));
        }
        commands
            .then(&client.select_pane(PaneInput::Off).target(pane))
            .execute()
            .map_err(not_typed)?;
        Ok(())
    }

    fn let_keys_in(&self) -> exn::Result<(), TypeError> {
        let pane = &self.pane()?.id;
        self.keys_in(pane).execute().map_err(not_typed)?;
        Ok(())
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
    use crate::client::test_helpers::MockBackend;
    use crate::pty::tty::test_helpers::TestTty;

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
            "/dev/ttys004\t40\t$1\t10\t0\tattached,UTF-8\n/dev/ttys009\t90\t$1\t20\t1\tattached,UTF-8\n",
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
            "/dev/ttys009\t90\t$1\t20\t1\tattached,UTF-8\n",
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
    fn its_screen_is_what_its_active_pane_shows() {
        let ctx = Arc::new(MockContext::new(MockBackend::new().with_stdout("$ ls\n")));
        let pty = TmuxPty::called(PtyName::new("fix-login"), ctx);

        assert_eq!(pty.screen().unwrap(), "$ ls\n");
        assert_eq!(
            last_args(&pty),
            vec!["capture-pane", "-p", "-t", "=fix-login:"]
        );
    }

    /// A session whose pane is `%3` on the terminal `shell`.
    fn pty_on(shell: &TestTty) -> TmuxPty<MockContext> {
        pty_saying(shell, &["0\n", "", ""])
    }

    /// The same, with what tmux says once its pane is known.
    fn pty_saying(shell: &TestTty, said: &[&str]) -> TmuxPty<MockContext> {
        let pane = format!("%3\t{}\t40\n", shell.path().display());
        let mut responses = vec![pane.as_str()];
        responses.extend(said);
        let ctx = Arc::new(MockContext::new(
            MockBackend::new().with_responses(responses),
        ));
        TmuxPty {
            in_front: |_, _| Ok(InFront::Shell),
            ..TmuxPty::called(PtyName::new("fix-login"), ctx)
        }
    }

    #[test]
    fn a_line_is_typed_as_it_is_in_its_pane_and_then_enter_is_pressed() {
        for (line, sent) in [
            ("npm run dev", "npm run dev"),
            ("Enter", "Enter"),
            ("-v; Enter", "-v; Enter"),
            ("ls;", "ls\\;"),
            ("find . -exec ls {} \\;", "find . -exec ls {} \\\\;"),
        ] {
            let shell = TestTty::new();
            shell.reads_each_key();
            let pty = pty_on(&shell);

            pty.type_line(line).unwrap();

            let format = "#{pane_id}\t#{pane_tty}\t#{pane_pid}";
            assert_eq!(
                pty.ctx.backend().all_args(),
                vec![
                    vec!["display-message", "-p", "-t", "=fix-login:", format],
                    vec!["display-message", "-p", "-t", "%3", "#{pane_in_mode}"],
                    [
                        &["select-pane", "-e", "-t", "%3", ";"][..],
                        &["send-keys", "-l", "-t", "%3", "--", sent, ";"],
                        &["send-keys", "-t", "%3", "Enter"],
                    ]
                    .concat(),
                ]
            );
        }
    }

    #[test]
    fn nothing_is_typed_until_its_shell_reads_and_then_it_is_once_in_the_same_pane() {
        let shell = TestTty::new();
        let pty = pty_on(&shell);

        for _ in 0..2 {
            let error = pty.type_line("npm run dev").unwrap_err();
            assert!(matches!(*error, TypeError::NotReady), "{error}");
        }
        assert_eq!(pty.ctx.backend().all_args().len(), 1, "its pane is known");

        shell.reads_each_key();
        pty.type_line("npm run dev").unwrap();
        let calls = pty.ctx.backend().all_args();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[2][..4], ["select-pane", "-e", "-t", "%3"]);
    }

    #[test]
    fn keys_are_kept_out_of_its_pane_until_it_is_let_go_of_or_forgotten() {
        let shell = TestTty::new();
        let mine = "select-pane -e -t %3";
        let and_its_status =
            "select-pane -e -t %3 ; set-option -u -t %3 status ; set-option -u -t %3 status-format";
        // What the session has of its own stays.
        for (own, lets_in) in [
            ("@komrade_started session\n", and_its_status),
            ("status off\n", mine),
            ("status-format[0] mine\n", mine),
        ] {
            let pty = pty_saying(&shell, &[own, "", ""]);

            pty.keep_keys_out("#1 starts").unwrap();
            pty.let_keys_in().unwrap();

            let calls = pty.ctx.backend().all_args();
            let [.., out, let_in] = &calls[..] else {
                panic!("{calls:?}");
            };
            assert_eq!(out[..4], ["run-shell", "-b", "-d", "15"]);
            assert!(out[4].contains(&format!("'{lets_in}'")), "{out:?}");
            let says = out.contains(&"#[reverse,bold] ##1 starts #[default]".to_owned());
            assert_eq!(says, lets_in == and_its_status, "{out:?}");
            let last = &out[out.len() - 5..];
            assert_eq!(last, [";", "select-pane", "-d", "-t", "%3"]);
            assert_eq!(let_in.join(" "), lets_in);
        }
    }

    #[test]
    fn the_server_lets_the_keys_in_with_the_same_tmux_on_its_own_socket() {
        assert_eq!(
            if_still_kept_out(Path::new("/it's #1/tmux"), "%3", "select-pane -e"),
            r"'/it'\''s ##1/tmux' -S #{q:socket_path} if-shell -F -t '%3' '##{pane_input_off}' 'select-pane -e' >/dev/null 2>&1 || :"
        );
        assert!(on_the_path(OsStr::new("sh")).is_absolute());
        let missing = OsStr::new("no-such-program");
        assert_eq!(on_the_path(missing), Path::new(missing));
    }

    #[test]
    fn a_line_whose_answer_was_not_read_may_have_been_typed() {
        let shell = TestTty::new();
        shell.reads_each_key();
        let pane = format!("%3\t{}\t40\n", shell.path().display());
        let backend = MockBackend::new()
            .with_responses(vec![&pane, "0\n"])
            .with_unread_answer_to(&["select-pane"]);
        let pty = TmuxPty {
            in_front: |_, _| Ok(InFront::Shell),
            ..TmuxPty::called(
                PtyName::new("fix-login"),
                Arc::new(MockContext::new(backend)),
            )
        };

        let not_read = pty.type_line("just deploy").unwrap_err();

        assert!(
            matches!(*not_read, TypeError::NotKnown { .. }),
            "{not_read}"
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
    fn nothing_is_typed_while_i_scroll_back_in_the_pane() {
        let shell = TestTty::new();
        shell.reads_each_key();
        let pty = pty_saying(&shell, &["1\n", "0\n", "", ""]);

        let error = pty.type_line("npm run dev").unwrap_err();
        assert!(matches!(*error, TypeError::NotReady), "{error}");
        pty.type_line("npm run dev").unwrap();

        let calls = pty.ctx.backend().all_args();
        let sent = calls.iter().filter(|call| call[0] == "select-pane");
        assert_eq!(sent.count(), 1);
    }

    #[test]
    fn nothing_is_typed_to_a_program_that_the_shell_runs() {
        let shell = TestTty::new();
        shell.reads_each_key();
        let pty = TmuxPty {
            in_front: |_, _| Ok(InFront::Another),
            ..pty_on(&shell)
        };

        let error = pty.type_line("yarn dev").unwrap_err();

        assert!(matches!(*error, TypeError::NotReady), "{error}");
        assert_eq!(pty.ctx.backend().all_args().len(), 1, "its pane is known");
    }

    /// Whose shell started a job in the background, or runs a program that asks something.
    fn pty_with_a_child(
        shell: &TestTty,
        may_ask_for: Duration,
        said: &[&str],
    ) -> TmuxPty<MockContext> {
        TmuxPty {
            in_front: |_, _| Ok(InFront::ShellOrChild),
            child_may_ask_for: may_ask_for,
            ..pty_saying(shell, said)
        }
    }

    #[test]
    fn a_job_in_the_background_only_delays_the_line() {
        let shell = TestTty::new();
        shell.reads_each_key();
        let wait = Duration::from_millis(50);
        let pty = pty_with_a_child(&shell, wait, &["0\n", "0\n", "", ""]);

        let error = pty.type_line("npm run dev").unwrap_err();
        assert!(matches!(*error, TypeError::NotReady), "{error}");
        std::thread::sleep(wait);
        pty.type_line("npm run dev").unwrap();

        let calls = pty.ctx.backend().all_args();
        let sent = calls.iter().filter(|call| call[0] == "select-pane");
        assert_eq!(sent.count(), 1);
    }

    #[test]
    fn the_delay_begins_again_once_something_else_was_in_the_way() {
        let shell = TestTty::new();
        shell.reads_each_key();
        let long = Duration::from_secs(3600);
        let pty = pty_with_a_child(&shell, long, &["0\n", "1\n"]);

        pty.type_line("npm run dev").unwrap_err();
        assert!(pty.child_since.lock().unwrap().is_some());
        pty.type_line("npm run dev").unwrap_err();
        assert_eq!(*pty.child_since.lock().unwrap(), None, "I scroll back");
    }

    #[test]
    fn a_pane_that_is_gone_or_not_known_gets_nothing() {
        for (said, reason) in [
            ("%3\t/dev/no-such-tty\t40\n", "no-such-tty"),
            ("%3\t/dev/no-such-tty\n", "which pane"),
            ("", "which pane"),
        ] {
            let ctx = Arc::new(MockContext::new(MockBackend::new().with_stdout(said)));
            let pty = TmuxPty::called(PtyName::new("fix-login"), ctx);

            let error = pty.type_line("npm run dev").unwrap_err().to_string();

            assert!(error.contains(reason), "{error}");
            assert_eq!(pty.ctx.backend().all_args().len(), 1);
        }
    }

    #[test]
    fn its_clients_are_sent_to_another_session_one_by_one_and_its_streams_stay() {
        let ctx = Arc::new(MockContext::new(MockBackend::new().with_responses(vec![
            "/dev/ttys001\t10\t$1\t5\t0\tattached,UTF-8\n/dev/ttys009\t90\t$1\t9\t1\tattached,UTF-8\n/dev/ttys004\t40\t$1\t7\t0\tattached,UTF-8\n",
            "",
            "",
        ])));
        let pty = TmuxPty::called(PtyName::new("fix-login"), ctx);

        pty.send_clients_to(&PtyName::new("komrade-lobby")).unwrap();

        assert_eq!(
            pty.ctx.backend().all_args(),
            vec![
                vec!["list-clients", "-F", clients::FORMAT, "-t", "=fix-login:"],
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
    fn kill_kills_the_exact_session_on_the_default_server() {
        let pty = mock_pty();
        pty.kill().unwrap();
        let args = last_args(&pty);
        assert!(args.contains(&"kill-session".to_string()));
        assert!(!args.contains(&"-S".to_string()));
        assert!(args.windows(2).any(|w| w == ["-t", "=fix-login:"]));
    }
}
