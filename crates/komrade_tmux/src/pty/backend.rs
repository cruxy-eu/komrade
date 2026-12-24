use std::fmt;
use std::path::Path;
use std::sync::Arc;

use komrade_pty::{AlivePty, AliveWindow, ConnectError, Pty, PtyBackend, PtyName, SpawnError};

use crate::client::{Client, Execute, Operations};
use crate::prelude::*;
use crate::{Context, TmuxError};

use super::{TmuxPty, TmuxSession};

/// PTY backend where each session is a tmux session on the default tmux
/// server, so it shows up next to the user's own sessions.
pub struct TmuxPtyBackend<C: Context> {
    pub(super) ctx: Arc<C>,
}

impl<C: Context> TmuxPtyBackend<C> {
    pub fn new(ctx: Arc<C>) -> Self {
        Self { ctx }
    }

    pub(super) fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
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
            .execute()
            .or_raise(|| SpawnError::Failed(cmd.to_string()))?;
        Ok(self.started(name, created.line, cwd))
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
            .execute()
            .or_raise(|| SpawnError::ShellFailed(name.clone()))?;
        Ok(self.started(name, created.line, cwd))
    }

    /// The name is looked up in the list of the sessions: tmux itself takes a name for an ID, a client or a pattern
    /// when it looks like one.
    fn connect(&self, name: &PtyName) -> exn::Result<TmuxPty<C>, ConnectError> {
        let sessions = match self.sessions() {
            Ok(sessions) => sessions,
            Err(error) if says_no_server(&error) => bail!(ConnectError::NotFound),
            Err(error) => bail!(ConnectError::NotListed {
                reason: listing_failed(&error),
            }),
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
            Err(error) => bail!(ConnectError::NotListed {
                reason: listing_failed(&error),
            }),
        }
    }

    /// A session that was started in `dir` by hand says nothing about where
    /// it belongs; it is made to, so it stays that directory's.
    fn connect_at(&self, dir: &Path) -> exn::Result<TmuxPty<C>, ConnectError> {
        // Without a server there are no sessions.
        let sessions = self.sessions().unwrap_or_default();
        let Some(found) = TmuxSession::of(&sessions, dir) else {
            bail!(ConnectError::NotFound);
        };
        let pty = TmuxPty::of(found, Arc::clone(&self.ctx));
        if found.belongs_to.is_none() {
            self.belongs_to(pty.name(), &found.target(), dir);
        }
        Ok(pty)
    }
}

/// What a user reads of a listing that failed: that tmux could not be run, when it could not.
fn listing_failed(error: &TmuxError) -> String {
    match error {
        TmuxError::IoError(error) => format!("tmux could not be run: {error}"),
        TmuxError::NotAvailable => "tmux could not be found".to_owned(),
        other => format!("tmux failed: {}", other.to_string().trim()),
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
    use super::*;
    use crate::MockContext;
    use crate::client::test_helpers::MockBackend;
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
            "$1\tfix-login\t1\t/work\t/work/fix-login\t10\t0\tzsh\t1\t1\n\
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
                    attached: true,
                    last_active: 10,
                    windows: vec![window(0, "zsh", true)],
                },
                AlivePty {
                    name: PtyName::new("notes"),
                    directory: "/work/notes".into(),
                    is_marked: false,
                    started_by: StartedBy::NotKnown,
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

        assert!(listing_failed(&missing).starts_with("tmux could not be run: "));
        assert_eq!(
            listing_failed(&TmuxError::NotAvailable),
            "tmux could not be found"
        );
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

        assert_eq!(pty_backend.ctx.backend().all_args().len(), 1);
    }

    #[test]
    fn the_session_of_a_directory_is_found_whatever_it_is_called() {
        let listed = "$1\tmain\t0\t/git/herdr/main\t/git/herdr/main\t5\t0\tzsh\t1\n\
                      $2\tmain-2\t0\t/git/komrade/main\t/git/komrade/main\t5\t0\tzsh\t1\n";
        let pty_backend = mock_backend(MockBackend::new().with_stdout(listed));

        let found = pty_backend
            .connect_at(Path::new("/git/komrade/main"))
            .unwrap();

        assert_eq!(found.name(), &PtyName::new("main-2"));
        assert!(pty_backend.connect_at(Path::new("/git/kp/main")).is_err());
    }

    #[test]
    fn a_session_started_by_hand_in_a_directory_is_made_that_directory_s() {
        let listed = "$4\tnotes\t0\t/git/komrade/main\t\t5\t0\tzsh\t1\n";
        let pty_backend = mock_backend(MockBackend::new().with_stdout(listed));

        let found = pty_backend
            .connect_at(Path::new("/git/komrade/main"))
            .unwrap();

        assert_eq!(found.name(), &PtyName::new("notes"));
        assert_eq!(
            pty_backend.ctx.backend().all_args().len(),
            2,
            "nothing says that komrade started it"
        );
        assert_eq!(
            pty_backend.ctx.backend().last_args(),
            vec![
                "set-option",
                "-t",
                "$4:",
                "@komrade_worktree",
                "/git/komrade/main"
            ]
        );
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
