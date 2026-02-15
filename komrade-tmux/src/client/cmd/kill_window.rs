use super::*;

/// kill-window [-a] [-t target-window]
/// (alias: killw)
/// Kill the current window or the window at target-window.
/// The -a flag kills all but the current window.
pub struct KillWindow<'b, B: Backend> {
    backend: &'b B,
    target: Option<WindowId>,
    all: bool,
}

impl<'b, B: Backend> KillWindow<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            target: None,
            all: false,
        }
    }

    pub fn target(mut self, target: WindowId) -> Self {
        self.target = Some(target);
        self
    }

    pub fn all(mut self) -> Self {
        self.all = true;
        self
    }
}

impl<B: Backend> HasBackend for KillWindow<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for KillWindow<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("kill-window");
        if self.all {
            builder.arg("-a");
        }
        if let Some(target) = &self.target {
            builder.arg("-t").arg(&target.to_string());
        }
    }
}

impl<B: Backend> Cmd for KillWindow<'_, B> {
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
    fn test_kill_window_target() {
        let backend = MockBackend::new().with_stdout("");
        let id = WindowId::new("@1").unwrap();
        let _: () = KillWindow::new(&backend).target(id).execute().unwrap();
        assert_eq!(backend.last_args(), vec!["kill-window", "-t", "@1"]);
    }

    #[test]
    fn test_kill_window_target_and_all() {
        let backend = MockBackend::new().with_stdout("");
        let id = WindowId::new("@1").unwrap();
        let _: () = KillWindow::new(&backend)
            .target(id)
            .all()
            .execute()
            .unwrap();
        assert_eq!(backend.last_args(), vec!["kill-window", "-a", "-t", "@1"]);
    }
}
