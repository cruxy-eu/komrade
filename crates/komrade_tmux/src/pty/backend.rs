use std::fmt;
use std::path::Path;
use std::sync::Arc;

use komrade_pty::{AlivePty, AliveWindow, ConnectError, PtyBackend, PtyName, SpawnError};

use crate::client::{Client, Execute, Operations};
use crate::prelude::*;
use crate::{Context, TmuxError};

use super::{TmuxPty, TmuxSession, exact};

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

    /// Have the session called `name` say that it belongs to `dir`.
    ///
    /// A session that could not be made to say so is still found by where
    /// it was started, so failing here is not failing to start it.
    fn belongs_to(&self, name: &PtyName, dir: &Path) {
        let said = self
            .client()
            .set_option(TmuxSession::BELONGS_TO)
            .target(&format!("{}:", exact(name)))
            .value(&dir.to_string_lossy())
            .execute();
        if let Err(error) = said {
            tracing::debug!(%name, %error, "could not mark a tmux session with its directory");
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
        self.client()
            .new_session()
            .detached()
            .session_name(name.as_str())
            .start_directory(&cwd.to_string_lossy())
            .shell_command(cmd)
            .execute()
            .or_raise(|| SpawnError::Failed(cmd.to_string()))?;
        self.belongs_to(name, cwd);

        Ok(TmuxPty::new(name.clone(), Arc::clone(&self.ctx)))
    }

    /// No command is passed, so tmux starts its own `default-command` (or
    /// `default-shell`), like a session the user creates by hand.
    fn spawn_shell(&self, name: &PtyName, cwd: &Path) -> exn::Result<TmuxPty<C>, SpawnError> {
        self.client()
            .new_session()
            .detached()
            .session_name(name.as_str())
            .start_directory(&cwd.to_string_lossy())
            .execute()
            .or_raise(|| SpawnError::ShellFailed(name.clone()))?;
        self.belongs_to(name, cwd);

        Ok(TmuxPty::new(name.clone(), Arc::clone(&self.ctx)))
    }

    fn connect(&self, name: &PtyName) -> exn::Result<TmuxPty<C>, ConnectError> {
        let exists = self
            .client()
            .has_session(&exact(name))
            .execute()
            .or_raise(|| ConnectError::Unavailable)?;
        if !exists {
            bail!(ConnectError::NotFound);
        }
        Ok(TmuxPty::new(name.clone(), Arc::clone(&self.ctx)))
    }

    /// Without a server there are no sessions; any other failure to list them is an error.
    fn alive(&self) -> exn::Result<Vec<AlivePty>, ConnectError> {
        match self.sessions() {
            Ok(sessions) => Ok(sessions
                .into_iter()
                .map(|session| AlivePty {
                    name: PtyName::new(session.name),
                    directory: session.belongs_to.unwrap_or(session.path),
                    attached: session.attached,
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
        let name = PtyName::new(&found.name);
        if found.belongs_to.is_none() {
            self.belongs_to(&name, dir);
        }
        Ok(TmuxPty::new(name, Arc::clone(&self.ctx)))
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
    use komrade_pty::Pty;

    fn mock_backend(backend: MockBackend) -> TmuxPtyBackend<MockContext> {
        let ctx = Arc::new(MockContext::new(backend));
        TmuxPtyBackend::new(ctx)
    }

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn every_session_on_the_server_is_alive_in_the_directory_it_belongs_to_with_its_windows() {
        let backend = mock_backend(MockBackend::new().with_stdout(
            "fix-login\t1\t/work\t/work/fix-login\t10\t0\tzsh\t1\n\
             notes\t0\t/work/notes\t\t5\t0\tzsh\t0\n\
             notes\t0\t/work/notes\t\t5\t2\tvim\t1\n",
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
                    attached: true,
                    windows: vec![window(0, "zsh", true)],
                },
                AlivePty {
                    name: PtyName::new("notes"),
                    directory: "/work/notes".into(),
                    attached: false,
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
                "-s",
                "fix-login",
                "-c",
                "/work/fix-login"
            ]
        );
    }

    #[test]
    fn a_started_session_says_which_directory_it_belongs_to() {
        let pty_backend = mock_backend(MockBackend::new().with_stdout(""));
        pty_backend
            .spawn_shell(&PtyName::new("main"), Path::new("/git/komrade/main"))
            .unwrap();

        assert_eq!(
            pty_backend.ctx.backend().last_args(),
            vec![
                "set-option",
                "-t",
                "=main:",
                "@komrade_worktree",
                "/git/komrade/main"
            ]
        );
    }

    #[test]
    fn the_session_of_a_directory_is_found_whatever_it_is_called() {
        let listed = "main\t0\t/git/herdr/main\t/git/herdr/main\t5\t0\tzsh\t1\n\
                      main-2\t0\t/git/komrade/main\t/git/komrade/main\t5\t0\tzsh\t1\n";
        let pty_backend = mock_backend(MockBackend::new().with_stdout(listed));

        let found = pty_backend
            .connect_at(Path::new("/git/komrade/main"))
            .unwrap();

        assert_eq!(found.name(), &PtyName::new("main-2"));
        assert!(pty_backend.connect_at(Path::new("/git/kp/main")).is_err());
    }

    #[test]
    fn a_session_started_by_hand_in_a_directory_is_made_that_directory_s() {
        let listed = "notes\t0\t/git/komrade/main\t\t5\t0\tzsh\t1\n";
        let pty_backend = mock_backend(MockBackend::new().with_stdout(listed));

        let found = pty_backend
            .connect_at(Path::new("/git/komrade/main"))
            .unwrap();

        assert_eq!(found.name(), &PtyName::new("notes"));
        assert_eq!(
            pty_backend.ctx.backend().last_args(),
            vec![
                "set-option",
                "-t",
                "=notes:",
                "@komrade_worktree",
                "/git/komrade/main"
            ]
        );
    }

    #[test]
    fn connect_checks_the_exact_session_name() {
        let pty_backend = mock_backend(MockBackend::new().with_stdout(""));
        pty_backend.connect(&PtyName::new("fix-login")).unwrap();

        let args = pty_backend.ctx.backend().last_args();
        assert!(args.contains(&"has-session".to_string()));
        assert!(args.windows(2).any(|w| w == ["-t", "=fix-login"]));
    }
}
