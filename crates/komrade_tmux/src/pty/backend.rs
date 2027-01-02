use std::fmt;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;

use komrade_pty::{AlivePty, AliveWindow, ConnectError, PtyBackend, PtyName, SpawnError};

use crate::client::{Client, Execute, NewSessionOutput, Operations};
use crate::prelude::*;
use crate::{CarriedOut, Context, TmuxContext, TmuxError};

use super::first_line::with_first_line;
use super::{TmuxPty, TmuxSession};

/// PTY backend where each session is a tmux session on the default tmux
/// server, so it shows up next to the user's own sessions.
pub struct TmuxPtyBackend<C: Context> {
    pub(super) ctx: Arc<C>,
    /// What a user is told to do when there is no tmux, after that it was not found.
    when_missing: &'static str,
}

impl TmuxPtyBackend<TmuxContext> {
    /// The variables that its commands drop from their environment.
    pub fn dropped(&self) -> &'static [&'static str] {
        self.ctx.backend().dropped()
    }
}

impl<C: Context> TmuxPtyBackend<C> {
    pub fn new(ctx: Arc<C>) -> Self {
        Self {
            ctx,
            when_missing: "",
        }
    }

    /// The same, which tells a user to do `advice` when there is no tmux: that depends on who runs this.
    pub fn advising_when_missing(self, advice: &'static str) -> Self {
        Self {
            when_missing: advice,
            ..self
        }
    }

    /// What a user is told to do when there is no tmux.
    pub fn when_missing(&self) -> &'static str {
        self.when_missing
    }

    /// What a user reads of a listing that failed: that tmux could not be run, when it could not.
    fn listing_failed(&self, error: &TmuxError) -> String {
        match error {
            TmuxError::IoError(error) if error.kind() == ErrorKind::NotFound => {
                let said = format!("tmux was not found on the `PATH`. {}", self.when_missing);
                said.trim_end().to_owned()
            }
            TmuxError::IoError(error) => format!("tmux could not be run: {error}"),
            TmuxError::NotAvailable => "tmux could not be found".to_owned(),
            TmuxError::NoAnswer { .. } | TmuxError::NotRead { .. } | TmuxError::NotAsked => {
                error.to_string()
            }
            other => format!("tmux failed: {}", other.to_string().trim()),
        }
    }

    fn not_listed(&self, error: &TmuxError) -> ConnectError {
        let reason = self.listing_failed(error);
        match error {
            TmuxError::NotAvailable => ConnectError::NotInstalled { reason },
            TmuxError::IoError(error) if error.kind() == ErrorKind::NotFound => {
                ConnectError::NotInstalled { reason }
            }
            TmuxError::IoError(_)
            | TmuxError::CommandError(_)
            | TmuxError::InvalidWindowId(_)
            | TmuxError::CommandFailed
            | TmuxError::NoAnswer { .. }
            | TmuxError::NotRead { .. }
            | TmuxError::NotAsked => ConnectError::NotListed { reason },
        }
    }

    pub(super) fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }

    /// What the start of the session called `name` in `dir` came to. One that tmux may have
    /// carried out is looked for: it did not fail as far as anybody knows.
    fn came_to(
        &self,
        created: Result<NewSessionOutput, TmuxError>,
        name: &PtyName,
        dir: &Path,
        failed: impl FnOnce(String) -> SpawnError,
    ) -> exn::Result<TmuxPty<C>, SpawnError> {
        let error = match created {
            Ok(created) => {
                // tmux leaves the ID out when it has no time for it.
                let id = created.line.or_else(|| self.id_of(name, dir));
                return Ok(self.started(name, id, dir));
            }
            Err(error) => error,
        };
        match error.carried_out() {
            CarriedOut::No => bail!(failed(error.to_string().trim().to_owned())),
            CarriedOut::NotKnown => match self.id_of(name, dir) {
                Some(id) => Ok(self.started(name, Some(id), dir)),
                None => bail!(SpawnError::NotKnown {
                    name: name.clone(),
                    reason: error.to_string(),
                }),
            },
        }
    }

    /// The ID of the session called `name` that was started in `dir`, when it is listed.
    fn id_of(&self, name: &PtyName, dir: &Path) -> Option<String> {
        let at = TmuxSession::resolved(dir);
        let is_it = |it: &TmuxSession| it.name == name.as_str() && it.path == at;
        let found = self.sessions().ok()?.into_iter().find(is_it)?;
        Some(found.id)
    }

    /// The session that was just started for `dir`, by the ID that tmux printed: its name may mean another session to
    /// tmux. With no ID it is not marked, and is found by where it was started.
    fn started(&self, name: &PtyName, id: Option<String>, dir: &Path) -> TmuxPty<C> {
        let ctx = Arc::clone(&self.ctx);
        let Some(id) = id else {
            tracing::debug!(%name, "tmux did not say the ID of the session it started");
            return TmuxPty::called(name.clone(), ctx);
        };
        let started = TmuxSession {
            id,
            name: name.as_str().to_owned(),
            ..TmuxSession::default()
        };
        self.say(name, &started.target(), TmuxSession::STARTED, "1");
        self.belongs_to(name, &started.target(), dir);
        TmuxPty::of(&started, ctx)
    }

    /// Have the session called `name`, which is at `target`, say that it belongs to `dir`.
    ///
    /// A session that could not be made to say so is still found by where
    /// it was started, so failing here is not failing to start it.
    fn belongs_to(&self, name: &PtyName, target: &str, dir: &Path) {
        self.say(
            name,
            target,
            TmuxSession::BELONGS_TO,
            &dir.to_string_lossy(),
        );
    }

    /// Set `option` of the session called `name`, which is at `target`.
    fn say(&self, name: &PtyName, target: &str, option: &str, value: &str) {
        let said = self
            .client()
            .set_option(option)
            .target(target)
            .value(value)
            .execute();
        if let Err(error) = said {
            tracing::debug!(%name, option, %error, "could not mark a tmux session");
        }
    }
}

impl<C: Context> fmt::Debug for TmuxPtyBackend<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TmuxPtyBackend").finish()
    }
}

impl<C: Context + 'static> PtyBackend for TmuxPtyBackend<C> {
    type Pty = TmuxPty<C>;

    fn spawn(&self, cmd: &str, name: &PtyName, cwd: &Path) -> exn::Result<TmuxPty<C>, SpawnError> {
        let created = self
            .client()
            .new_session()
            .detached()
            .print("#{session_id}")
            .session_name(name.as_str())
            .start_directory(&cwd.to_string_lossy())
            .shell_command(cmd)
            .execute();
        self.came_to(created, name, cwd, |reason| SpawnError::Failed {
            command: cmd.to_string(),
            reason,
        })
    }

    /// No command is passed, so tmux starts its own `default-command` (or
    /// `default-shell`), like a session the user creates by hand.
    fn spawn_shell(&self, name: &PtyName, cwd: &Path) -> exn::Result<TmuxPty<C>, SpawnError> {
        let created = self
            .client()
            .new_session()
            .detached()
            .print("#{session_id}")
            .session_name(name.as_str())
            .start_directory(&cwd.to_string_lossy())
            .execute();
        self.came_to(created, name, cwd, |reason| SpawnError::ShellFailed {
            name: name.clone(),
            reason,
        })
    }

    fn spawn_shell_after(
        &self,
        line: &str,
        name: &PtyName,
        cwd: &Path,
    ) -> exn::Result<TmuxPty<C>, SpawnError> {
        let failed = |reason: String| SpawnError::ShellFailed {
            name: name.clone(),
            reason,
        };
        // No session is asked for yet, so whatever becomes of this, none started.
        let default = self.client().default_shell().execute();
        let default = default.map_err(|error| failed(error.to_string().trim().to_owned()))?;
        let created = self
            .client()
            .new_session()
            .detached()
            .print("#{session_id}")
            .session_name(name.as_str())
            .start_directory(&cwd.to_string_lossy())
            .program(&with_first_line(line, &default))
            .execute();
        self.came_to(created, name, cwd, failed)
    }

    /// The name is looked up in the list of the sessions: tmux itself takes a name for an ID, a client or a pattern
    /// when it looks like one.
    fn connect(&self, name: &PtyName) -> exn::Result<TmuxPty<C>, ConnectError> {
        let sessions = match self.sessions() {
            Ok(sessions) => sessions,
            Err(error) if says_no_server(&error) => bail!(ConnectError::NotFound),
            Err(error) => bail!(self.not_listed(&error)),
        };
        let Some(found) = sessions
            .iter()
            .find(|session| session.name == name.as_str())
        else {
            bail!(ConnectError::NotFound);
        };
        Ok(TmuxPty::of(found, Arc::clone(&self.ctx)))
    }

    /// Without a server there are no sessions; any other failure to list them is an error.
    fn alive(&self) -> exn::Result<Vec<AlivePty>, ConnectError> {
        match self.sessions() {
            Ok(sessions) => Ok(sessions
                .into_iter()
                .map(|session| AlivePty {
                    name: PtyName::new(session.name),
                    is_marked: session.belongs_to.is_some(),
                    started_by: session.started_by,
                    renamed_for: session.renamed_for,
                    directory: session.belongs_to.unwrap_or(session.path),
                    attached: session.attached,
                    last_active: session.activity,
                    windows: session
                        .windows
                        .into_iter()
                        .map(|window| AliveWindow {
                            index: window.index,
                            name: window.name,
                            active: window.active,
                        })
                        .collect(),
                })
                .collect()),
            Err(error) if says_no_server(&error) => Ok(Vec::new()),
            Err(error) => bail!(self.not_listed(&error)),
        }
    }
}

/// Whether tmux failed because no server runs, so that there is no session: it says `no server running on …`, or
/// `error connecting to …` when its socket is not there.
fn says_no_server(error: &TmuxError) -> bool {
    matches!(error, TmuxError::CommandError(said)
        if said.contains("no server running") || said.contains("error connecting to"))
}

#[cfg(test)]
mod tests {
    use komrade_pty::{KillError, Pty};

    use super::*;
    use crate::MockContext;
    use crate::client::test_helpers::{CUT, MockBackend};
    use komrade_pty::StartedBy;

    fn mock_backend(backend: MockBackend) -> TmuxPtyBackend<MockContext> {
        let ctx = Arc::new(MockContext::new(backend));
        TmuxPtyBackend::new(ctx)
    }

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn every_session_on_the_server_is_alive_in_the_directory_it_belongs_to_with_its_windows() {
        let backend = mock_backend(MockBackend::new().with_stdout(
            "$1\tfix-login\t1\t/work\t/work/fix-login\t10\t0\tzsh\t1\t1\ta1b2\n\
             $2\tnotes\t0\t/work/notes\t\t5\t0\tzsh\t0\n\
             $2\tnotes\t0\t/work/notes\t\t5\t2\tvim\t1\n",
        ));
        let window = |index, name: &str, active| AliveWindow {
            index,
            name: name.to_string(),
            active,
        };

        assert_eq!(
            backend.alive().unwrap(),
            [
                AlivePty {
                    name: PtyName::new("fix-login"),
                    directory: "/work/fix-login".into(),
                    is_marked: true,
                    started_by: StartedBy::Komrade,
                    renamed_for: Some("a1b2".to_owned()),
                    attached: true,
                    last_active: 10,
                    windows: vec![window(0, "zsh", true)],
                },
                AlivePty {
                    name: PtyName::new("notes"),
                    directory: "/work/notes".into(),
                    is_marked: false,
                    started_by: StartedBy::NotKnown,
                    renamed_for: None,
                    attached: false,
                    last_active: 5,
                    windows: vec![window(0, "zsh", false), window(2, "vim", true)],
                },
            ]
        );
    }

    #[test]
    fn a_listing_that_failed_says_when_tmux_could_not_be_run() {
        let missing = TmuxError::IoError(std::io::Error::from(std::io::ErrorKind::NotFound));

        let backend = mock_backend(MockBackend::new());
        let listing_failed = |error: &TmuxError| backend.listing_failed(error);
        assert_eq!(
            listing_failed(&missing),
            "tmux was not found on the `PATH`."
        );
        let advised = mock_backend(MockBackend::new()).advising_when_missing("Ask the cook");
        assert_eq!(
            advised.listing_failed(&missing),
            "tmux was not found on the `PATH`. Ask the cook"
        );
        let denied = TmuxError::IoError(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(listing_failed(&denied).starts_with("tmux could not be run: "));
        assert_eq!(
            listing_failed(&TmuxError::NotAvailable),
            "tmux could not be found"
        );
    }

    #[test]
    fn a_tmux_that_is_not_installed_is_another_failure_than_one_that_does_not_answer() {
        let backend = mock_backend(MockBackend::new());
        let not_listed = |error: &TmuxError| backend.not_listed(error);
        let failed = |kind: ErrorKind| not_listed(&TmuxError::IoError(kind.into()));
        let not_installed = |error| matches!(error, ConnectError::NotInstalled { .. });

        assert!(not_installed(failed(ErrorKind::NotFound)));
        assert!(not_installed(not_listed(&TmuxError::NotAvailable)));
        assert!(!not_installed(failed(ErrorKind::WouldBlock)));
        assert!(!not_installed(not_listed(&TmuxError::NotAsked)));
    }

    #[test]
    fn only_a_server_that_does_not_run_means_no_session() {
        let said = |text: &str| TmuxError::CommandError(text.to_owned());

        assert!(says_no_server(&said(
            "no server running on /tmp/tmux-501/default\n"
        )));
        assert!(says_no_server(&said(
            "error connecting to /tmp/tmux-501/default (No such file or directory)\n"
        )));
        assert!(!says_no_server(&said("server exited unexpectedly\n")));
        assert!(!says_no_server(&TmuxError::NotAvailable));
    }

    #[test]
    fn tmux_pty_backend_is_send_and_sync() {
        assert_send::<TmuxPtyBackend<crate::TmuxContext>>();
        assert_sync::<TmuxPtyBackend<crate::TmuxContext>>();
    }

    #[test]
    fn spawn_creates_a_named_detached_session_on_the_default_server() {
        let pty_backend = mock_backend(MockBackend::new().with_stdout(""));
        let pty = pty_backend
            .spawn(
                "bash",
                &PtyName::new("fix-login"),
                Path::new("/work/fix-login"),
            )
            .unwrap();
        assert_eq!(pty.name(), &PtyName::new("fix-login"));

        let calls = pty_backend.ctx.backend().all_args();
        let args = &calls[0];
        assert!(!args.contains(&"-S".to_string()));
        assert!(args.contains(&"new-session".to_string()));
        assert!(args.contains(&"-d".to_string()));
        assert!(args.windows(2).any(|w| w == ["-s", "fix-login"]));
        assert!(args.windows(2).any(|w| w == ["-c", "/work/fix-login"]));
        assert!(args.contains(&"bash".to_string()));
    }

    #[test]
    fn a_start_that_tmux_does_not_answer_in_time_is_looked_for_and_never_said_to_have_failed() {
        let start = |tmux: MockBackend| {
            let backend = mock_backend(tmux);
            let started = backend.spawn_shell(&PtyName::new("fix"), Path::new("/work/fix"));
            (
                started.map(drop).map_err(|it| it.to_string()),
                backend.ctx.backend().all_args(),
            )
        };
        let late = || MockBackend::new().with_no_answer_to(&["new-session"]);

        let (is_there, asked) =
            start(late().with_stdout("$7\tfix\t0\t/work/fix\t\t10\t0\tzsh\t1\n"));
        assert_eq!(is_there, Ok(()));
        let marks = asked.iter().filter(|it| it[0] == "set-option");
        assert!(
            marks.clone().all(|it| it.contains(&"$7:".to_owned())),
            "{asked:?}"
        );
        assert_eq!(marks.count(), 2, "it says that komrade started it");

        let elsewhere = late().with_stdout("$7\tfix\t0\t/work/other\t\t10\t0\tzsh\t1\n");
        let hangs_on = MockBackend::new().with_no_answer_to(&["new-session", "list-windows"]);
        for tmux in [late(), elsewhere, hangs_on] {
            let not_known = "whether the session 'fix' started is not known: tmux did not answer within 1 seconds";
            assert_eq!(start(tmux).0, Err(not_known.to_owned()));
        }
    }

    #[test]
    fn a_tmux_that_does_not_answer_has_no_session_that_is_gone_or_ended() {
        let commands = &["list-windows", "kill-session"];
        let backend = mock_backend(MockBackend::new().with_no_answer_to(commands));
        let name = PtyName::new("fix");

        let connected = backend.connect(&name).map_err(|it| it.to_string());
        let not_listed =
            "the PTY sessions could not be listed: tmux did not answer within 1 seconds";
        assert_eq!(connected.err().as_deref(), Some(not_listed));
        assert!(backend.alive().is_err());

        let ended = TmuxPty::called(name, Arc::clone(&backend.ctx)).kill();
        assert!(matches!(*ended.unwrap_err(), KillError::NotKnown { .. }));
    }

    #[test]
    fn a_session_that_tmux_had_no_time_to_tell_of_is_not_gone() {
        let notes = "$1\tnotes\t0\t/work/notes\t\t5\t0\tzsh\t1\t\t";
        let mut line = String::new();
        // `@komrade_started` and `@komrade_session` may be empty, so a line that was cut there looks like a whole one.
        for field in [
            "$2\t",
            "fix\t",
            "0\t",
            "/a/secret\t",
            "\t",
            "5\t",
            "0\t",
            "zsh\t",
            "1\t",
            "1\t",
        ] {
            let listed = format!("{notes}\n{line}{CUT}\n");
            line.push_str(field);
            let backend = mock_backend(MockBackend::new().with_stdout(&listed));

            let alive = backend.alive().map_err(|it| it.to_string());
            let gone = backend.connect(&PtyName::new("fix")).unwrap_err();

            let said = alive.expect_err(&listed);
            assert!(
                said.contains("the windows") && !said.contains("secret"),
                "{said}"
            );
            assert!(
                matches!(*gone, ConnectError::NotListed { .. }),
                "{listed}: {gone}"
            );
        }
    }

    #[test]
    fn a_start_whose_answer_was_not_read_is_looked_for_and_never_said_to_have_failed() {
        let start = |tmux: MockBackend| {
            let backend = mock_backend(tmux);
            let started = backend.spawn_shell(&PtyName::new("fix"), Path::new("/work/fix"));
            started.map(drop).map_err(|it| it.to_string())
        };
        let not_read = || MockBackend::new().with_unread_answer_to(&["new-session"]);

        let is_there = start(not_read().with_stdout("$7\tfix\t0\t/work/fix\t\t10\t0\tzsh\t1\n"));
        let is_not = start(not_read());

        assert_eq!(is_there, Ok(()));
        let not_known = "whether the session 'fix' started is not known: the answer of tmux could not be read: the \
                         pipe broke";
        assert_eq!(is_not, Err(not_known.to_owned()));
    }

    #[test]
    fn an_end_whose_answer_was_not_read_may_have_ended_it() {
        let backend = mock_backend(MockBackend::new().with_unread_answer_to(&["kill-session"]));

        let ended = TmuxPty::called(PtyName::new("fix"), Arc::clone(&backend.ctx)).kill();

        let ended = ended.unwrap_err();
        assert!(matches!(*ended, KillError::NotKnown { .. }), "{ended:?}");
    }

    #[test]
    fn a_session_that_tmux_refuses_says_what_tmux_said() {
        let said = "no space for a new session";
        let (name, at) = (PtyName::new("fix"), Path::new("/work/fix"));

        let shell = mock_backend(MockBackend::new().with_refusal(said)).spawn_shell(&name, at);
        let command = mock_backend(MockBackend::new().with_refusal(said)).spawn("vim", &name, at);
        for error in [shell.unwrap_err(), command.unwrap_err()] {
            assert!(error.to_string().ends_with(said), "{error}");
        }
    }

    #[test]
    fn spawn_shell_passes_no_command_so_tmux_uses_its_default() {
        let pty_backend = mock_backend(MockBackend::new().with_stdout(""));
        let pty = pty_backend
            .spawn_shell(&PtyName::new("fix-login"), Path::new("/work/fix-login"))
            .unwrap();
        assert_eq!(pty.name(), &PtyName::new("fix-login"));

        let calls = pty_backend.ctx.backend().all_args();
        assert_eq!(
            calls[0],
            vec![
                "new-session",
                "-d",
                "-P",
                "-F",
                "#{session_id}",
                "-s",
                "fix-login",
                "-c",
                "/work/fix-login"
            ]
        );
    }

    #[test]
    fn a_started_session_says_that_komrade_started_it_and_which_directory_it_belongs_to() {
        // tmux takes `$1` for the session with that ID, which is another one.
        let pty_backend = mock_backend(MockBackend::new().with_responses(vec!["$7\n", "", ""]));
        pty_backend
            .spawn_shell(&PtyName::new("$1"), Path::new("/git/komrade/main"))
            .unwrap();

        assert_eq!(
            pty_backend.ctx.backend().all_args()[1],
            ["set-option", "-t", "$7:", "@komrade_started", "1"]
        );
        assert_eq!(
            pty_backend.ctx.backend().last_args(),
            vec![
                "set-option",
                "-t",
                "$7:",
                "@komrade_worktree",
                "/git/komrade/main"
            ]
        );
    }

    #[test]
    fn a_started_session_whose_id_is_not_known_marks_no_other() {
        let pty_backend = mock_backend(MockBackend::new().with_stdout(""));
        pty_backend
            .spawn("vim", &PtyName::new("$1"), Path::new("/git/komrade/main"))
            .unwrap();

        let asked = pty_backend.ctx.backend().all_args();
        assert!(asked.iter().all(|it| it[0] != "set-option"), "{asked:?}");
    }

    #[test]
    fn a_started_session_whose_id_was_cut_is_found_and_says_that_komrade_started_it() {
        let listed = "$7\tfix\t0\t/work/fix\t\t10\t0\tzsh\t1\t\t\n";
        let tmux = MockBackend::new().with_responses(vec!["", listed, "", ""]);
        let backend = mock_backend(tmux);

        backend
            .spawn_shell(&PtyName::new("fix"), Path::new("/work/fix"))
            .unwrap();

        let asked = backend.ctx.backend().all_args();
        let started = ["set-option", "-t", "$7:", TmuxSession::STARTED, "1"];
        assert!(asked.iter().any(|it| *it == started), "{asked:?}");
    }

    /// The names that tmux keeps as they are, each of which it would take for something else as a target.
    const LISTED: &str = "$0\tfix\t0\t/a\t\t5\t0\tzsh\t1\n\
                          $1\tv0.13\t0\t/b\t\t5\t0\tzsh\t1\n\
                          $2\tn:1\t0\t/c\t\t5\t0\tzsh\t1\n\
                          $3\t$0\t0\t/d\t\t5\t0\tzsh\t1\n";

    #[test]
    fn a_session_is_reached_by_its_id_whatever_its_name_holds() {
        for (name, target) in [
            ("fix", "$0:"),
            ("v0.13", "$1:"),
            ("n:1", "$2:"),
            ("$0", "$3:"),
        ] {
            let pty_backend = mock_backend(MockBackend::new().with_responses(vec![LISTED, "$ ls"]));

            let pty = pty_backend.connect(&PtyName::new(name)).unwrap();
            pty.screen().unwrap();

            assert_eq!(pty.name(), &PtyName::new(name));
            assert_eq!(
                pty_backend.ctx.backend().last_args(),
                vec!["capture-pane", "-p", "-t", target]
            );
        }
    }

    #[test]
    fn what_tmux_would_find_but_does_not_list_by_that_name_is_not_there() {
        for name in ["$1", "client-23420", "fi", "v0", "=fix", "{last}"] {
            let pty_backend = mock_backend(MockBackend::new().with_stdout(LISTED));

            let error = pty_backend.connect(&PtyName::new(name)).unwrap_err();

            assert!(matches!(*error, ConnectError::NotFound), "{name}");
            assert_eq!(pty_backend.ctx.backend().all_args().len(), 1, "{name}");
        }
    }
}
