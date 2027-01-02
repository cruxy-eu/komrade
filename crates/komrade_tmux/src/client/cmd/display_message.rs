use super::*;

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
            message: whole::framed(message),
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
    /// The expanded message. It is empty when tmux has nothing to say, as of a target that is not there.
    type Output = String;

    fn handle(process: CmdProcess) -> Result<String, TmuxError> {
        let mut printed = whole::listed(process, "what it was asked")?.into_iter();
        let printed = printed.next();
        printed.ok_or_else(|| not_read("it said nothing".to_owned()))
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
            vec![
                "display-message",
                "-p",
                "-t",
                "%3",
                "#{pid}\t#{session_name}\t#{pid}"
            ]
        );
    }
}
