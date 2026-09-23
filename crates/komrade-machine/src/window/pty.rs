//! Extension trait bridging Windows with PTY session handles.

use crate::prelude::*;
use komrade_pty::Pty;
use komrade_tmux::Window;

/// Extends [`Window`] with PTY attach capabilities.
pub trait WindowPtyExt {
    /// Send the PTY attach command to this window.
    fn attach_pty<P: Pty>(&self, pty: &P) -> Result<(), WindowAttachPtyError>;
}

impl<W: Window> WindowPtyExt for W {
    fn attach_pty<P: Pty>(&self, pty: &P) -> Result<(), WindowAttachPtyError> {
        let cmd = pty.attach_cmd(&self.id().to_string());
        self.send_keys(&cmd).or_raise(|| WindowAttachPtyError)
    }
}

#[derive(thiserror::Error, Debug)]
#[error("Failed to send attach command to window")]
pub struct WindowAttachPtyError;

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_pty::{MockPtyBackend, PtyBackend, Socket};
    use komrade_tmux::{MockCall, MockWindow, TmuxError};
    use tempfile::TempDir;

    #[test]
    fn attach_pty_sends_attach_cmd_to_window() {
        let tmp = TempDir::new().unwrap();
        let socket = Socket::new(tmp.path().join("session.sock"));

        let backend = MockPtyBackend::new();
        let pty = backend.spawn("echo hello", &socket, tmp.path()).unwrap();

        let window = MockWindow::new("@1", "test");
        window.attach_pty(&pty).unwrap();

        window.assert_calls(&[MockCall::SendKeys(format!("mock-attach {}", socket))]);
    }

    #[test]
    fn attach_pty_returns_error_on_send_keys_failure() {
        let tmp = TempDir::new().unwrap();
        let socket = Socket::new(tmp.path().join("session.sock"));

        let backend = MockPtyBackend::new();
        let pty = backend.spawn("echo hello", &socket, tmp.path()).unwrap();

        let window = MockWindow::new("@1", "test").with_send_keys_error(TmuxError::CommandFailed);

        assert!(window.attach_pty(&pty).is_err());
    }
}
