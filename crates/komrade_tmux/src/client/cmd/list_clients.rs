use super::*;

/// list-clients [-F format] [-t target-session]
/// (alias: lsc)
/// List the clients attached to the server, or to the target session.
pub struct ListClients<'b, B: Backend> {
    backend: &'b B,
    format: String,
    target_session: Option<String>,
}

impl<'b, B: Backend> ListClients<'b, B> {
    pub fn new(backend: &'b B, format: &str) -> Self {
        Self {
            backend,
            format: whole::framed(format),
            target_session: None,
        }
    }

    /// List the clients that show `session` (`-t <session>`).
    pub fn target_session(mut self, session: &str) -> Self {
        self.target_session = Some(session.to_string());
        self
    }
}

impl<B: Backend> HasBackend for ListClients<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for ListClients<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("list-clients");
        builder.arg("-F").arg(&self.format);
        if let Some(session) = &self.target_session {
            builder.arg("-t").arg(session);
        }
    }
}

impl<B: Backend> Cmd for ListClients<'_, B> {
    /// What is told of each client.
    type Output = Vec<String>;

    fn handle(process: CmdProcess) -> Result<Vec<String>, TmuxError> {
        whole::listed(process, "the clients")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn list_clients_of_a_session_one_per_line() {
        let backend = MockBackend::new().with_stdout("/dev/ttys001\n/dev/ttys004\n");
        let clients = ListClients::new(&backend, "#{client_name}")
            .target_session("=work:")
            .execute()
            .unwrap();
        assert_eq!(clients, vec!["/dev/ttys001", "/dev/ttys004"]);
        assert_eq!(
            backend.last_args(),
            vec![
                "list-clients",
                "-F",
                "#{pid}\t#{client_name}\t#{pid}",
                "-t",
                "=work:"
            ]
        );
    }
}
