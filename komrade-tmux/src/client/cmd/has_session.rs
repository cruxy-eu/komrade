use super::*;

/// has-session [-t target-session]
/// (alias: has)
/// Report an error and exit with 1 if the specified session does not exist.
/// If it does exist, exit with 0.
pub struct HasSession<'b, B: Backend> {
    backend: &'b B,
    socket: Option<String>,
    target: String,
}

impl<'b, B: Backend> HasSession<'b, B> {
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

impl<B: Backend> HasBackend for HasSession<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for HasSession<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(socket);
        }
        builder.arg("has-session");
        builder.arg("-t").arg(&self.target);
    }
}

impl<B: Backend> Cmd for HasSession<'_, B> {
    type Output = bool;

    fn handle(process: CmdProcess) -> Result<bool, TmuxError> {
        if let Some(mut child) = process.child {
            let status = child.wait()?;
            return Ok(status.success());
        }
        // MockBackend (child is None) — assume session exists.
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_has_session_args() {
        let backend = MockBackend::new().with_stdout("");
        let result: bool = HasSession::new(&backend, "my-session")
            .socket("/tmp/tmux.sock")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["-S", "/tmp/tmux.sock", "has-session", "-t", "my-session"]
        );
        assert!(result);
    }
}
