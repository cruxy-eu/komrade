use std::fmt;
use std::path::Path;
use std::sync::Arc;

use komrade_pty::{ConnectError, PtyBackend, PtyColor, PtyName, SpawnError, SpawnOpts};

use crate::Context;
use crate::client::{Client, Execute, Operations};
use crate::prelude::*;

use super::{TmuxPty, TmuxSession, exact};

/// PTY backend where each session is a tmux session on the default tmux
/// server, so it shows up next to the user's own sessions.
pub struct TmuxPtyBackend<C: Context> {
    ctx: Arc<C>,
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

    /// Have the session called `name` say that it is shown in `color`, for
    /// the user's tmux configuration to read. It styles nothing itself, and
    /// a session that could not be made to say so works all the same.
    fn shown_in(&self, name: &PtyName, color: &PtyColor) {
        let said = self
            .client()
            .set_option(TmuxSession::COLOR)
            .target(&format!("{}:", exact(name)))
            .value(color.as_str())
            .execute();
        if let Err(error) = said {
            tracing::debug!(%name, %error, "could not give a tmux session its colour");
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

    fn spawn(
        &self,
        cmd: &str,
        name: &PtyName,
        cwd: &Path,
        opts: SpawnOpts,
    ) -> exn::Result<TmuxPty<C>, SpawnError> {
        self.client()
            .new_session()
            .detached()
            .session_name(name.as_str())
            .start_directory(&cwd.to_string_lossy())
            .shell_command(cmd)
            .execute()
            .or_raise(|| SpawnError::Failed(cmd.to_string()))?;
        self.belongs_to(name, cwd);
        if let Some(color) = &opts.color {
            self.shown_in(name, color);
        }

        Ok(TmuxPty::new(name.clone(), Arc::clone(&self.ctx)))
    }

    /// No command is passed, so tmux starts its own `default-command` (or
    /// `default-shell`), like a session the user creates by hand.
    fn spawn_shell(
        &self,
        name: &PtyName,
        cwd: &Path,
        opts: SpawnOpts,
    ) -> exn::Result<TmuxPty<C>, SpawnError> {
        self.client()
            .new_session()
            .detached()
            .session_name(name.as_str())
            .start_directory(&cwd.to_string_lossy())
            .execute()
            .or_raise(|| SpawnError::ShellFailed(name.clone()))?;
        self.belongs_to(name, cwd);
        if let Some(color) = &opts.color {
            self.shown_in(name, color);
        }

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
                SpawnOpts::default(),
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
            .spawn_shell(
                &PtyName::new("fix-login"),
                Path::new("/work/fix-login"),
                SpawnOpts::default(),
            )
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
            .spawn_shell(
                &PtyName::new("main"),
                Path::new("/git/komrade/main"),
                SpawnOpts::default(),
            )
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
    fn a_session_started_with_a_colour_says_it_and_one_without_says_none() {
        let colored = mock_backend(MockBackend::new().with_stdout(""));
        colored
            .spawn_shell(
                &PtyName::new("main"),
                Path::new("/git/komrade/main"),
                SpawnOpts::default().color("#2aa198".parse::<PtyColor>().unwrap()),
            )
            .unwrap();
        let plain = mock_backend(MockBackend::new().with_stdout(""));
        plain
            .spawn_shell(
                &PtyName::new("main"),
                Path::new("/git/komrade/main"),
                SpawnOpts::default(),
            )
            .unwrap();

        assert_eq!(
            colored.ctx.backend().last_args(),
            vec!["set-option", "-t", "=main:", "@komrade_color", "#2aa198"]
        );
        assert!(
            plain
                .ctx
                .backend()
                .all_args()
                .iter()
                .all(|args| !args.contains(&"@komrade_color".to_string()))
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
