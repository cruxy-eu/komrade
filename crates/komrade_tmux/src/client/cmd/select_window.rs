use super::*;

/// select-window [-lnpT] [-t target-window]
/// (alias: selectw)
/// Select the window at target-window.
pub struct SelectWindow<'b, B: Backend> {
    backend: &'b B,
    target: Option<WindowId>,
    last: bool,
    next: bool,
    previous: bool,
}

impl<'b, B: Backend> SelectWindow<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            target: None,
            last: false,
            next: false,
            previous: false,
        }
    }

    pub fn target(mut self, target: WindowId) -> Self {
        self.target = Some(target);
        self
    }

    pub fn last(mut self) -> Self {
        self.last = true;
        self
    }

    pub fn next(mut self) -> Self {
        self.next = true;
        self
    }

    pub fn previous(mut self) -> Self {
        self.previous = true;
        self
    }
}

impl<B: Backend> HasBackend for SelectWindow<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for SelectWindow<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("select-window");
        if self.last {
            builder.arg("-l");
        }
        if self.next {
            builder.arg("-n");
        }
        if self.previous {
            builder.arg("-p");
        }
        if let Some(target) = &self.target {
            builder.arg("-t").arg(&target.to_string());
        }
    }
}

impl<B: Backend> Cmd for SelectWindow<'_, B> {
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
    fn test_select_window_target() {
        let backend = MockBackend::new().with_stdout("");
        let id = WindowId::new("@1").unwrap();
        let _: () = SelectWindow::new(&backend).target(id).execute().unwrap();
        assert_eq!(backend.last_args(), vec!["select-window", "-t", "@1"]);
    }

    #[test]
    fn test_select_window_last() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = SelectWindow::new(&backend).last().execute().unwrap();
        assert_eq!(backend.last_args(), vec!["select-window", "-l"]);
    }

    #[test]
    fn test_select_window_next() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = SelectWindow::new(&backend).next().execute().unwrap();
        assert_eq!(backend.last_args(), vec!["select-window", "-n"]);
    }

    #[test]
    fn test_select_window_previous() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = SelectWindow::new(&backend).previous().execute().unwrap();
        assert_eq!(backend.last_args(), vec!["select-window", "-p"]);
    }
}
