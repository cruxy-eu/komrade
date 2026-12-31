use super::*;

/// move-window [-abdkr] [-s src-window] [-t dst-window]
/// (alias: movew)
/// Move a window from one position to another.
pub struct MoveWindow<'b, B: Backend> {
    backend: &'b B,
    socket: Option<String>,
    source: String,
    target: String,
}

impl<'b, B: Backend> MoveWindow<'b, B> {
    pub fn new(backend: &'b B, source: &str, target: &str) -> Self {
        Self {
            backend,
            socket: None,
            source: source.to_string(),
            target: target.to_string(),
        }
    }

    pub fn socket(mut self, socket: &str) -> Self {
        self.socket = Some(socket.to_string());
        self
    }
}

impl<B: Backend> HasBackend for MoveWindow<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for MoveWindow<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(socket);
        }
        builder.arg("move-window");
        builder.arg("-s").arg(&self.source);
        builder.arg("-t").arg(&self.target);
    }
}

impl<B: Backend> Cmd for MoveWindow<'_, B> {
    type Output = ();

    fn handle(process: CmdProcess) -> Result<(), TmuxError> {
        succeeded(process)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_move_window_with_socket_and_target() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = MoveWindow::new(&backend, "src-sess:0", "dst-sess:")
            .socket("/tmp/tmux.sock")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec![
                "-S",
                "/tmp/tmux.sock",
                "move-window",
                "-s",
                "src-sess:0",
                "-t",
                "dst-sess:",
            ]
        );
    }
}
