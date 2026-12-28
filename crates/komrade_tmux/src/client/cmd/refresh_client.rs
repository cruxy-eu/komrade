use super::*;

/// refresh-client [-f flags] [-t target-client]
/// (alias: refresh)
/// Set the flags of a client: a flag after a `!` is taken off.
pub struct RefreshClient<'b, B: Backend> {
    backend: &'b B,
    client: String,
    flags: String,
}

impl<'b, B: Backend> RefreshClient<'b, B> {
    pub fn new(backend: &'b B, client: &str, flags: &str) -> Self {
        Self {
            backend,
            client: client.to_string(),
            flags: flags.to_string(),
        }
    }
}

impl<B: Backend> HasBackend for RefreshClient<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for RefreshClient<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("refresh-client").arg("-t").arg(&self.client);
        builder.arg("-f").arg(&self.flags);
    }
}

impl<B: Backend> Cmd for RefreshClient<'_, B> {
    type Output = ();

    fn handle(mut process: CmdProcess) -> Result<(), TmuxError> {
        if let Some(mut child) = process.child
            && !child.wait()?.success()
        {
            let mut err = String::new();
            process.stderr.read_to_string(&mut err)?;
            return Err(TmuxError::CommandError(err));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn the_flags_of_the_named_client_are_set() {
        let backend = MockBackend::new();
        RefreshClient::new(&backend, "/dev/ttys004", "!ignore-size")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            ["refresh-client", "-t", "/dev/ttys004", "-f", "!ignore-size"]
        );
    }
}
