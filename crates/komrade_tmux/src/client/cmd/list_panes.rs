use std::io::Read;

use super::*;

/// `list-panes -s -F <format> -t <session>`: a line for each pane of a session, in all of its windows.
pub struct ListPanes<'b, B: Backend> {
    backend: &'b B,
    session: String,
    format: String,
}

impl<'b, B: Backend> ListPanes<'b, B> {
    pub fn new(backend: &'b B, session: &str, format: &str) -> Self {
        Self {
            backend,
            session: session.to_owned(),
            format: format.to_owned(),
        }
    }
}

impl<B: Backend> HasBackend for ListPanes<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for ListPanes<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("list-panes").arg("-s");
        builder.arg("-F").arg(&self.format);
        builder.arg("-t").arg(&self.session);
    }
}

impl<B: Backend> Cmd for ListPanes<'_, B> {
    type Output = String;

    fn handle(mut process: CmdProcess) -> Result<String, TmuxError> {
        let mut listed = String::new();
        process.stdout.read_to_string(&mut listed)?;
        if let Some(mut child) = process.child
            && !child.wait()?.success()
        {
            let mut said = String::new();
            process.stderr.read_to_string(&mut said)?;
            return Err(TmuxError::CommandError(said));
        }
        Ok(listed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn the_panes_of_every_window_of_the_session_are_asked_for() {
        let backend = MockBackend::new().with_stdout("%1\n%2\n");
        let listed = ListPanes::new(&backend, "=notes:", "#{pane_id}").execute();
        assert_eq!(listed.unwrap(), "%1\n%2\n");
        let asked = ["list-panes", "-s", "-F", "#{pane_id}", "-t", "=notes:"];
        assert_eq!(backend.last_args(), asked);
    }
}
