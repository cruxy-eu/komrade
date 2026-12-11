use super::*;

/// capture-pane -p [-t target-pane]
/// (alias: capturep)
/// Print the visible contents of the target pane; for a session target,
/// its active pane.
pub struct CapturePane<'b, B: Backend> {
    backend: &'b B,
    target: String,
}

impl<'b, B: Backend> CapturePane<'b, B> {
    pub fn new(backend: &'b B, target: &str) -> Self {
        Self {
            backend,
            target: target.to_string(),
        }
    }
}

impl<B: Backend> HasBackend for CapturePane<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for CapturePane<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("capture-pane").arg("-p");
        builder.arg("-t").arg(&self.target);
    }
}

impl<B: Backend> Cmd for CapturePane<'_, B> {
    type Output = String;

    fn handle(mut process: CmdProcess) -> Result<String, TmuxError> {
        let mut contents = String::new();
        process.stdout.read_to_string(&mut contents)?;
        if let Some(mut child) = process.child
            && !child.wait()?.success()
        {
            return Err(TmuxError::CommandFailed);
        }
        Ok(contents)
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::*;
    use super::*;

    #[test]
    fn capture_pane_prints_the_target() {
        let backend = MockBackend::new();
        CapturePane::new(&backend, "=work").execute().unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["capture-pane", "-p", "-t", "=work"]
        );
    }
}
