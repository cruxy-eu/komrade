use super::*;
use std::io::Read;

/// display-message -p [-t target-pane] message
/// (alias: display)
/// Print `message`, a format, expanded for the target pane.
pub struct DisplayMessage<'b, B: Backend> {
    backend: &'b B,
    target: Option<String>,
    message: String,
}

impl<'b, B: Backend> DisplayMessage<'b, B> {
    pub fn new(backend: &'b B, message: &str) -> Self {
        Self {
            backend,
            target: None,
            message: message.to_string(),
        }
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }
}

impl<B: Backend> HasBackend for DisplayMessage<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for DisplayMessage<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("display-message").arg("-p");
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
        builder.arg(&self.message);
    }
}

impl<B: Backend> Cmd for DisplayMessage<'_, B> {
    /// The expanded message, without its line end.
    type Output = String;

    fn handle(mut process: CmdProcess) -> Result<String, TmuxError> {
        let mut printed = String::new();
        process.stdout.read_to_string(&mut printed)?;
        if let Some(mut child) = process.child
            && !child.wait()?.success()
        {
            let mut err = String::new();
            process.stderr.read_to_string(&mut err)?;
            return Err(TmuxError::CommandError(err));
        }
        Ok(printed.trim_end_matches('\n').to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn display_message_prints_a_format_for_the_target() {
        let backend = MockBackend::new().with_stdout("gmq/fix-foo\n");
        let printed = DisplayMessage::new(&backend, "#{session_name}")
            .target("%3")
            .execute()
            .unwrap();
        assert_eq!(printed, "gmq/fix-foo");
        assert_eq!(
            backend.last_args(),
            vec!["display-message", "-p", "-t", "%3", "#{session_name}"]
        );
    }
}
