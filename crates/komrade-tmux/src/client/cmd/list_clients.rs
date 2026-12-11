use super::*;
use std::io::{BufRead, BufReader, Read};

/// list-clients [-F format] [-t target-session]
/// (alias: lsc)
/// List the clients attached to the server, or to the target session.
pub struct ListClients<'b, B: Backend> {
    backend: &'b B,
    format: Option<String>,
    target_session: Option<String>,
}

impl<'b, B: Backend> ListClients<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            format: None,
            target_session: None,
        }
    }

    pub fn format(mut self, format: &str) -> Self {
        self.format = Some(format.to_string());
        self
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
        if let Some(format) = &self.format {
            builder.arg("-F").arg(format);
        }
        if let Some(session) = &self.target_session {
            builder.arg("-t").arg(session);
        }
    }
}

impl<B: Backend> Cmd for ListClients<'_, B> {
    /// One line per client.
    type Output = Vec<String>;

    fn handle(mut process: CmdProcess) -> Result<Vec<String>, TmuxError> {
        let mut lines = Vec::new();
        for line in BufReader::new(&mut process.stdout).lines() {
            let line = line?;
            if !line.is_empty() {
                lines.push(line);
            }
        }
        if let Some(mut child) = process.child
            && !child.wait()?.success()
        {
            let mut err = String::new();
            process.stderr.read_to_string(&mut err)?;
            return Err(TmuxError::CommandError(err));
        }
        Ok(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn list_clients_of_a_session_one_per_line() {
        let backend = MockBackend::new().with_stdout("/dev/ttys001\n/dev/ttys004\n");
        let clients = ListClients::new(&backend)
            .format("#{client_name}")
            .target_session("=work:")
            .execute()
            .unwrap();
        assert_eq!(clients, vec!["/dev/ttys001", "/dev/ttys004"]);
        assert_eq!(
            backend.last_args(),
            vec!["list-clients", "-F", "#{client_name}", "-t", "=work:"]
        );
    }
}
