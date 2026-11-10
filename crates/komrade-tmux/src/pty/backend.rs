use std::fmt;
use std::path::Path;
use std::sync::Arc;

use komrade_pty::{ConnectError, PtyBackend, PtyName, SpawnError};

use crate::Context;
use crate::client::{Client, Execute, Operations};
use crate::prelude::*;

use super::{TmuxPty, exact};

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
            )
            .unwrap();
        assert_eq!(pty.name(), &PtyName::new("fix-login"));

        let args = pty_backend.ctx.backend().last_args();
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

        assert_eq!(
            pty_backend.ctx.backend().last_args(),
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
    fn connect_checks_the_exact_session_name() {
        let pty_backend = mock_backend(MockBackend::new().with_stdout(""));
        pty_backend.connect(&PtyName::new("fix-login")).unwrap();

        let args = pty_backend.ctx.backend().last_args();
        assert!(args.contains(&"has-session".to_string()));
        assert!(args.windows(2).any(|w| w == ["-t", "=fix-login"]));
    }
}
