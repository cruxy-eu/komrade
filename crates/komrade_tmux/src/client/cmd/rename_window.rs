use super::literal::literal;
use super::*;

/// rename-window [-t target-window] new-name
/// (alias: renamew)
/// Rename the current window, or the window at target-window, to new-name.
pub struct RenameWindow<'b, B: Backend> {
    backend: &'b B,
    target: Option<WindowId>,
    name: String,
}

impl<'b, B: Backend> RenameWindow<'b, B> {
    pub fn new(backend: &'b B, name: &str) -> Self {
        Self {
            backend,
            target: None,
            name: name.to_string(),
        }
    }

    pub fn target(mut self, target: WindowId) -> Self {
        self.target = Some(target);
        self
    }
}

impl<B: Backend> HasBackend for RenameWindow<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for RenameWindow<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("rename-window");
        if let Some(target) = &self.target {
            builder.arg("-t").arg(&target.to_string());
        }
        builder.arg(&literal(&self.name));
    }
}

impl<B: Backend> Cmd for RenameWindow<'_, B> {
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
    fn test_rename_window_name_only() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = RenameWindow::new(&backend, "new-name").execute().unwrap();
        assert_eq!(backend.last_args(), vec!["rename-window", "new-name"]);
    }

    #[test]
    fn test_rename_window_with_target() {
        let backend = MockBackend::new().with_stdout("");
        let id = WindowId::new("@1").unwrap();
        let _: () = RenameWindow::new(&backend, "new-name")
            .target(id)
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["rename-window", "-t", "@1", "new-name"]
        );
    }
}
