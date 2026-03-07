use std::fmt;
use std::sync::Arc;

use komrade_pty::{AliveError, AttachError, KillError, Pty, Socket};

use crate::Context;
use crate::client::{Client, Execute, Operations};

/// Handle to a tmux-managed PTY session.
pub struct TmuxPty<C: Context> {
    socket: Socket,
    ctx: Arc<C>,
}

impl<C: Context> TmuxPty<C> {
    pub(crate) fn new(socket: Socket, ctx: Arc<C>) -> Self {
        Self { socket, ctx }
    }

    fn client(&self) -> Client<&C::Backend> {
        Client::with_backend(self.ctx.backend())
    }
}

impl<C: Context> fmt::Debug for TmuxPty<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TmuxPty")
            .field("socket", &self.socket)
            .finish()
    }
}

impl<C: Context + 'static> Pty for TmuxPty<C> {
    fn attach(&self) -> exn::Result<(), AttachError> {
        if !self.socket.exists() {
            exn::bail!(AttachError::NotFound);
        }

        let socket_str = self.socket.to_string();
        self.client()
            .attach_session("0")
            .socket(&socket_str)
            .execute()
            .map_err(|_| AttachError::Failed)?;

        Ok(())
    }

    fn attach_cmd(&self, target: &str) -> String {
        format!("tmux -S {} move-window -t {}", self.socket, target)
    }

    fn is_alive(&self) -> exn::Result<bool, AliveError> {
        if !self.socket.exists() {
            return Ok(false);
        }

        let socket_str = self.socket.to_string();
        let alive = self
            .client()
            .has_session("0")
            .socket(&socket_str)
            .execute()
            .map_err(|_| AliveError::Failed)?;

        Ok(alive)
    }

    fn kill(&self) -> exn::Result<(), KillError> {
        if !self.socket.exists() {
            return Ok(());
        }

        let socket_str = self.socket.to_string();
        self.client()
            .kill_session("0")
            .socket(&socket_str)
            .execute()
            .map_err(|_| KillError::Failed)?;

        // Clean up the socket file.
        let _ = std::fs::remove_file(self.socket.as_ref());

        Ok(())
    }

    fn socket(&self) -> &Socket {
        &self.socket
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MockContext;
    use crate::client::test_helpers::MockBackend;
    use tempfile::TempDir;

    fn mock_pty(backend: MockBackend, socket: Socket) -> TmuxPty<MockContext> {
        let ctx = Arc::new(MockContext::new(backend));
        TmuxPty::new(socket, ctx)
    }

    #[test]
    fn attach_cmd_returns_move_window_command() {
        let socket = Socket::new("/tmp/komrade-test.sock");
        let backend = MockBackend::new().with_stdout("");
        let pty = mock_pty(backend, socket);

        let cmd = pty.attach_cmd("my-session:42");
        assert_eq!(
            cmd,
            "tmux -S /tmp/komrade-test.sock move-window -t my-session:42"
        );
    }

    #[test]
    fn kill_calls_kill_session() {
        let dir = TempDir::new().unwrap();
        let socket_path = dir.path().join("kill-test.sock");
        std::fs::write(&socket_path, "").unwrap();
        let socket = Socket::new(&socket_path);

        let backend = MockBackend::new().with_stdout("");
        let pty = mock_pty(backend, socket);
        let result = pty.kill();
        assert!(result.is_ok());

        let args = pty.ctx.backend().last_args();
        assert!(args.contains(&"kill-session".to_string()));
        assert!(args.contains(&"-S".to_string()));
        assert!(!socket_path.exists());
    }

    #[test]
    fn is_alive_returns_false_for_nonexistent_socket() {
        let dir = TempDir::new().unwrap();
        let socket = Socket::new(dir.path().join("nonexistent.sock"));

        let backend = MockBackend::new().with_stdout("");
        let pty = mock_pty(backend, socket);
        let alive = pty.is_alive().unwrap();
        assert!(!alive);
    }
}
