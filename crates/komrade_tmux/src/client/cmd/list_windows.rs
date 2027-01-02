use super::*;

/// list-windows [-a] [-F format] [-t target-window]
/// (alias: listw)
/// List windows in the current session or target-window.
/// The -a flag lists all windows in all sessions.
/// The -F flag specifies a format string for the output.
/// The -t flag specifies the target-window.
///
/// This command works only if at least one client is attached.
pub struct ListWindows<'b, B: Backend> {
    backend: &'b B,
    all: bool,
    format: String,
    target_window: Option<WindowId>,
    target_session: Option<String>,
}

impl<'b, B: Backend> ListWindows<'b, B> {
    pub fn new(backend: &'b B, format: &str) -> Self {
        Self {
            backend,
            all: false,
            format: whole::framed(format),
            target_window: None,
            target_session: None,
        }
    }

    pub fn target(mut self, target_window: WindowId) -> Self {
        self.target_window = Some(target_window);
        self
    }

    /// List the windows of `session` (`-t <session>`).
    pub fn target_session(mut self, session: &str) -> Self {
        self.target_session = Some(session.to_string());
        self
    }

    pub fn all(mut self) -> Self {
        self.all = true;
        self
    }
}

impl<B: Backend> HasBackend for ListWindows<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for ListWindows<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("list-windows");
        if self.all {
            builder.arg("-a");
        }
        builder.arg("-F").arg(&self.format);
        if let Some(target_window) = &self.target_window {
            builder.arg("-t").arg(&target_window.to_string());
        }
        if let Some(session) = &self.target_session {
            builder.arg("-t").arg(session);
        }
    }
}

impl<B: Backend> Cmd for ListWindows<'_, B> {
    /// What is told of each window.
    type Output = Vec<String>;

    fn handle(process: CmdProcess) -> Result<Vec<String>, TmuxError> {
        whole::listed(process, "the windows")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    const FORMAT: &str = "#{pid}\t#{window_id}\t#{pid}";

    #[test]
    fn the_windows_of_every_session_are_asked_for() {
        let backend = MockBackend::new().with_stdout("@1\n@2\n");
        let listed = ListWindows::new(&backend, "#{window_id}").all().execute();
        assert_eq!(listed.unwrap(), ["@1", "@2"]);
        assert_eq!(backend.last_args(), ["list-windows", "-a", "-F", FORMAT]);
    }

    #[test]
    fn the_windows_at_a_target_are_asked_for() {
        let backend = MockBackend::new();
        let id = WindowId::new("@1").unwrap();
        let listed = ListWindows::new(&backend, "#{window_id}")
            .target(id)
            .execute();
        assert!(listed.unwrap().is_empty());
        assert_eq!(
            backend.last_args(),
            ["list-windows", "-F", FORMAT, "-t", "@1"]
        );
    }
}
