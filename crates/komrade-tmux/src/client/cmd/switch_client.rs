use super::*;

/// switch-client [-c target-client] [-t target-session]
/// (alias: switchc)
/// Switch the current client, or the target client, to another session.
pub struct SwitchClient<'b, B: Backend> {
    backend: &'b B,
    socket: Option<String>,
    client: Option<String>,
    target: String,
}

impl<'b, B: Backend> SwitchClient<'b, B> {
    pub fn new(backend: &'b B, target: &str) -> Self {
        Self {
            backend,
            socket: None,
            client: None,
            target: target.to_string(),
        }
    }

    /// Switch the client called `client` (`-c`) instead of the current one.
    pub fn client(mut self, client: &str) -> Self {
        self.client = Some(client.to_string());
        self
    }

    pub fn socket(mut self, socket: &str) -> Self {
        self.socket = Some(socket.to_string());
        self
    }
}

impl<B: Backend> HasBackend for SwitchClient<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for SwitchClient<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(socket);
        }
        builder.arg("switch-client");
        if let Some(client) = &self.client {
            builder.arg("-c").arg(client);
        }
        builder.arg("-t").arg(&self.target);
    }
}

impl<B: Backend> Cmd for SwitchClient<'_, B> {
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
    fn test_switch_client_args() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = SwitchClient::new(&backend, "my-session")
            .socket("/tmp/tmux.sock")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["-S", "/tmp/tmux.sock", "switch-client", "-t", "my-session"]
        );
    }

    #[test]
    fn switch_client_switches_the_named_client() {
        let backend = MockBackend::new().with_stdout("");
        SwitchClient::new(&backend, "=lobby")
            .client("/dev/ttys004")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["switch-client", "-c", "/dev/ttys004", "-t", "=lobby"]
        );
    }
}
