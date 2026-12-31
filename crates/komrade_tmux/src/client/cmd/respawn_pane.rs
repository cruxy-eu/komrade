use super::literal::literal;
use super::*;

/// respawn-pane [-k] [-c start-directory] [-t target-pane] [shell-command]
/// (alias: respawnp)
/// Reactivate a pane in which the command has exited, or with -k kill the
/// running command first, and run `shell-command` in it.
pub struct RespawnPane<'b, B: Backend> {
    backend: &'b B,
    target: WindowId,
    kill: bool,
    start_directory: Option<String>,
    shell_command: Option<String>,
}

impl<'b, B: Backend> RespawnPane<'b, B> {
    pub fn new(backend: &'b B, target: WindowId) -> Self {
        Self {
            backend,
            target,
            kill: false,
            start_directory: None,
            shell_command: None,
        }
    }

    /// Kill the pane's current command first (`-k`).
    pub fn kill(mut self) -> Self {
        self.kill = true;
        self
    }

    pub fn start_directory(mut self, dir: &str) -> Self {
        self.start_directory = Some(dir.to_string());
        self
    }

    pub fn shell_command(mut self, command: &str) -> Self {
        self.shell_command = Some(command.to_string());
        self
    }
}

impl<B: Backend> HasBackend for RespawnPane<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for RespawnPane<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("respawn-pane");
        if self.kill {
            builder.arg("-k");
        }
        if let Some(dir) = &self.start_directory {
            builder.arg("-c").arg(&literal(dir));
        }
        builder.arg("-t").arg(&self.target.to_string());
        if let Some(command) = &self.shell_command {
            builder.arg(command);
        }
    }
}

impl<B: Backend> Cmd for RespawnPane<'_, B> {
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
    fn respawn_pane_kills_and_runs_the_command() {
        let backend = MockBackend::new();
        RespawnPane::new(&backend, WindowId::new("@3").unwrap())
            .kill()
            .start_directory("/work")
            .shell_command("cargo test")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec![
                "respawn-pane",
                "-k",
                "-c",
                "/work",
                "-t",
                "@3",
                "cargo test"
            ]
        );
    }
}
