use std::time::Duration;

use super::*;

/// run-shell -b -d delay shell-command
/// Have the server run a line of `sh` later, whether this program still runs or not. The line is expanded as a format
/// now. A tmux command (`-C`) would not do: tmux forgets that when the client that it picked for it is gone by then.
pub struct RunLater<'b, B: Backend> {
    backend: &'b B,
    delay: Duration,
    command: String,
}

impl<'b, B: Backend> RunLater<'b, B> {
    pub fn new(backend: &'b B, delay: Duration, command: &str) -> Self {
        Self {
            backend,
            delay,
            command: command.to_string(),
        }
    }
}

impl<B: Backend> HasBackend for RunLater<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for RunLater<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder
            .arg("run-shell")
            .arg("-b")
            .arg("-d")
            .arg(&self.delay.as_secs().to_string())
            .arg(&self.command);
    }
}

impl<B: Backend> Cmd for RunLater<'_, B> {
    type Output = ();

    fn handle(process: CmdProcess) -> Result<(), TmuxError> {
        succeeded(process)
    }
}
