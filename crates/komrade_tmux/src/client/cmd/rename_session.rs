use super::literal::literal;
use super::*;

/// rename-session [-t target-session] new-name
/// (alias: rename)
/// Rename the current session, or the one at target-session, to new-name.
pub struct RenameSession<'b, B: Backend> {
    backend: &'b B,
    target: Option<String>,
    name: String,
}

impl<'b, B: Backend> RenameSession<'b, B> {
    pub fn new(backend: &'b B, name: &str) -> Self {
        Self {
            backend,
            target: None,
            name: name.to_string(),
        }
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }
}

impl<B: Backend> HasBackend for RenameSession<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for RenameSession<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("rename-session");
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
        builder.arg(&literal(&self.name));
    }
}

impl<B: Backend> Cmd for RenameSession<'_, B> {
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
    fn it_renames_the_session_that_the_target_names() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = RenameSession::new(&backend, "komrade/fix/claude")
            .target("=fix")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["rename-session", "-t", "=fix", "komrade/fix/claude"]
        );
    }
}
