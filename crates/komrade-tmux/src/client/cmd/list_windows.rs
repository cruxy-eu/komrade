use super::*;
use std::io::{BufRead, BufReader, Read};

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
    format: Option<String>,
    target_window: Option<WindowId>,
    target_session: Option<String>,
}

pub struct ListWindowsOutput {
    pub lines: Vec<String>,
}

impl<'b, B: Backend> ListWindows<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            all: false,
            format: None,
            target_window: None,
            target_session: None,
        }
    }

    pub fn format(mut self, format: &str) -> Self {
        self.format = Some(format.to_string());
        self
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
        if let Some(format) = &self.format {
            builder.arg("-F").arg(format);
        }
        if let Some(target_window) = &self.target_window {
            builder.arg("-t").arg(&target_window.to_string());
        }
        if let Some(session) = &self.target_session {
            builder.arg("-t").arg(session);
        }
    }
}

impl<B: Backend> Cmd for ListWindows<'_, B> {
    type Output = ListWindowsOutput;

    fn handle(mut process: CmdProcess) -> Result<ListWindowsOutput, TmuxError> {
        let reader = BufReader::new(&mut process.stdout);
        let mut output = ListWindowsOutput { lines: Vec::new() };

        for line in reader.lines() {
            let line = line?;
            if !line.is_empty() {
                output.lines.push(line);
            }
        }

        if let Some(mut child) = process.child {
            let status = child.wait()?;
            if !status.success() {
                let mut err = String::new();
                process.stderr.read_to_string(&mut err)?;
                return Err(TmuxError::CommandError(err));
            }
        }

        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_list_windows_default() {
        let backend = MockBackend::new().with_stdout("window1\nwindow2\n");
        let output = ListWindows::new(&backend).execute().unwrap();
        assert_eq!(output.lines, vec!["window1", "window2"]);
        assert_eq!(backend.last_args(), vec!["list-windows"]);
    }

    #[test]
    fn test_list_windows_all() {
        let backend = MockBackend::new().with_stdout("");
        let _ = ListWindows::new(&backend).all().execute().unwrap();
        assert_eq!(backend.last_args(), vec!["list-windows", "-a"]);
    }

    #[test]
    fn test_list_windows_with_format_and_target() {
        let backend = MockBackend::new().with_stdout("");
        let id = WindowId::new("@1").unwrap();
        let _ = ListWindows::new(&backend)
            .format("#{window_id}")
            .target(id)
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["list-windows", "-F", "#{window_id}", "-t", "@1"]
        );
    }

    #[test]
    fn test_list_windows_empty_output() {
        let backend = MockBackend::new().with_stdout("");
        let output = ListWindows::new(&backend).execute().unwrap();
        assert!(output.lines.is_empty());
    }
}
