use std::fmt;
use std::path::Path;
use std::sync::Arc;

use komrade_pty::{ConnectError, PtyBackend, Socket, SpawnError};

use crate::client::{Client, Execute, Operations};
use crate::Context;

use super::TmuxPty;

/// PTY backend using tmux detached sessions.
pub struct TmuxPtyBackend<C: Context> {
    ctx: Arc<C>,
    scrollback: Option<usize>,
}

impl<C: Context> TmuxPtyBackend<C> {
    pub fn new(ctx: Arc<C>) -> Self {
        Self {
            ctx,
            scrollback: None,
        }
    }

    /// Set the scrollback buffer size in lines.
    ///
    /// Currently stored for future use; the tmux default (2000 lines) applies.
    pub fn with_scrollback(mut self, lines: usize) -> Self {
        self.scrollback = Some(lines);
        self
    }

    fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }
}

impl<C: Context> fmt::Debug for TmuxPtyBackend<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TmuxPtyBackend")
            .field("scrollback", &self.scrollback)
            .finish()
    }
}

impl<C: Context + 'static> PtyBackend for TmuxPtyBackend<C> {
    type Pty = TmuxPty<C>;

    fn spawn(
        &self,
        cmd: &str,
        socket: &Socket,
        cwd: &Path,
    ) -> exn::Result<TmuxPty<C>, SpawnError> {
        use exn::ResultExt;

        if let Some(parent) = socket.path().parent() {
            std::fs::create_dir_all(parent)
                .or_raise(|| SpawnError::Failed(cmd.to_string()))?;
        }

        let socket_str = socket.to_string();
        let cwd_str = cwd.to_str().unwrap_or(".");

        self.client()
            .new_session()
            .socket(&socket_str)
            .detached()
            .start_directory(cwd_str)
            .shell_command(cmd)
            .execute()
            .or_raise(|| SpawnError::Failed(cmd.to_string()))?;

        // TODO: Apply scrollback via set-option with -S socket once supported.

        Ok(TmuxPty::new(socket.clone(), Arc::clone(&self.ctx)))
    }

    fn connect(&self, socket: &Socket) -> exn::Result<TmuxPty<C>, ConnectError> {
        use exn::bail;

        if !socket.exists() {
            bail!(ConnectError::NotFound);
        }

        let socket_str = socket.to_string();
        let alive = self
            .client()
            .has_session("0")
            .socket(&socket_str)
            .execute()
            .unwrap_or(false);

        if !alive {
            bail!(ConnectError::Unavailable);
        }

        Ok(TmuxPty::new(socket.clone(), Arc::clone(&self.ctx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::test_helpers::MockBackend;
    use crate::MockContext;
    use tempfile::TempDir;

    fn mock_backend(backend: MockBackend) -> TmuxPtyBackend<MockContext> {
        let ctx = Arc::new(MockContext::new(backend));
        TmuxPtyBackend::new(ctx)
    }

    #[test]
    fn spawn_calls_new_session_detached_with_socket() {
        let dir = TempDir::new().unwrap();
        let socket_path = dir.path().join("test.sock");
        let socket = Socket::new(&socket_path);

        let backend = MockBackend::new().with_stdout("");
        let pty_backend = mock_backend(backend);
        let result = pty_backend.spawn("bash", &socket, dir.path());
        assert!(result.is_ok());

        let args = pty_backend.ctx.backend().last_args();
        assert!(args.contains(&"-S".to_string()));
        assert!(args.contains(&"new-session".to_string()));
        assert!(args.contains(&"-d".to_string()));
        assert!(args.contains(&"bash".to_string()));
        assert!(args.contains(&socket_path.to_str().unwrap().to_string()));
    }

    #[test]
    fn connect_fails_for_nonexistent_socket() {
        let dir = TempDir::new().unwrap();
        let socket = Socket::new(dir.path().join("nonexistent.sock"));

        let backend = MockBackend::new().with_stdout("");
        let pty_backend = mock_backend(backend);
        let result = pty_backend.connect(&socket);
        assert!(result.is_err());
    }
}
