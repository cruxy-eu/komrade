use super::*;

/// kill-session [-aC] [-t target-session]
/// (alias: kill-sess)
/// Destroy the given session.
pub struct KillSession<'b, B: Backend> {
    backend: &'b B,
    socket: Option<String>,
    target: String,
}

impl<'b, B: Backend> KillSession<'b, B> {
    pub fn new(backend: &'b B, target: &str) -> Self {
        Self {
            backend,
            socket: None,
            target: target.to_string(),
        }
    }

    pub fn socket(mut self, socket: &str) -> Self {
        self.socket = Some(socket.to_string());
        self
    }
}

impl<B: Backend> HasBackend for KillSession<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for KillSession<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(socket);
        }
        builder.arg("kill-session");
        builder.arg("-t").arg(&self.target);
    }
}

impl<B: Backend> Cmd for KillSession<'_, B> {
    type Output = ();

    fn handle(mut process: CmdProcess) -> Result<(), TmuxError> {
        if let Some(mut child) = process.child {
            let status = child.wait()?;
            if !status.success() {
                let mut err = String::new();
                process.stderr.read_to_string(&mut err)?;
                return Err(TmuxError::CommandError(err));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_kill_session_args() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = KillSession::new(&backend, "my-session")
            .socket("/tmp/tmux.sock")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["-S", "/tmp/tmux.sock", "kill-session", "-t", "my-session"]
        );
    }
}
