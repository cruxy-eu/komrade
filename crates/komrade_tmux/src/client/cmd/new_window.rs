use super::literal::literal;
use super::*;
use std::io::{BufRead, BufReader, Read};

/// new-window [-adkPS] [-c start-directory] [-e environment] [-F format]
///            [-n window-name] [-t target-window] [shell-command]
/// (alias: neww)
/// Create a new window.
pub struct NewWindow<'b, B: Backend> {
    backend: &'b B,
    name: Option<String>,
    start_directory: Option<String>,
    target: Option<WindowId>,
    target_session: Option<String>,
    format: Option<String>,
    detached: bool,
    print: bool,
    shell_command: Option<String>,
}

pub struct NewWindowOutput {
    pub line: Option<String>,
}

impl<'b, B: Backend> NewWindow<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            name: None,
            start_directory: None,
            target: None,
            target_session: None,
            format: None,
            detached: false,
            print: false,
            shell_command: None,
        }
    }

    pub fn name(mut self, name: &str) -> Self {
        self.name = Some(name.to_string());
        self
    }

    pub fn start_directory(mut self, dir: &str) -> Self {
        self.start_directory = Some(dir.to_string());
        self
    }

    pub fn target(mut self, target: WindowId) -> Self {
        self.target = Some(target);
        self
    }

    /// Create the window at the next free index of `session`, a target that ends in a colon (`-t <session>:`).
    pub fn target_session(mut self, session: &str) -> Self {
        self.target_session = Some(session.to_string());
        self
    }

    /// Run `command` in the window instead of the default shell.
    pub fn shell_command(mut self, command: &str) -> Self {
        self.shell_command = Some(command.to_string());
        self
    }

    pub fn format(mut self, format: &str) -> Self {
        self.format = Some(format.to_string());
        self
    }

    pub fn detached(mut self) -> Self {
        self.detached = true;
        self
    }

    pub fn print(mut self) -> Self {
        self.print = true;
        self
    }
}

impl<B: Backend> HasBackend for NewWindow<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for NewWindow<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("new-window");
        if self.detached {
            builder.arg("-d");
        }
        if self.print {
            builder.arg("-P");
        }
        if let Some(name) = &self.name {
            builder.arg("-n").arg(&literal(name));
        }
        if let Some(dir) = &self.start_directory {
            builder.arg("-c").arg(&literal(dir));
        }
        if let Some(target) = &self.target {
            builder.arg("-t").arg(&target.to_string());
        }
        if let Some(session) = &self.target_session {
            builder.arg("-t").arg(session);
        }
        if let Some(format) = &self.format {
            builder.arg("-F").arg(format);
        }
        if let Some(command) = &self.shell_command {
            builder.arg(command);
        }
    }
}

impl<B: Backend> Cmd for NewWindow<'_, B> {
    type Output = NewWindowOutput;

    fn handle(mut process: CmdProcess) -> Result<NewWindowOutput, TmuxError> {
        let reader = BufReader::new(&mut process.stdout);
        let line = reader
            .lines()
            .next()
            .and_then(|l| l.ok())
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty());

        if let Some(mut child) = process.child {
            let status = child.wait()?;
            if !status.success() {
                let mut err = String::new();
                process.stderr.read_to_string(&mut err)?;
                return Err(TmuxError::CommandError(err));
            }
        }

        Ok(NewWindowOutput { line })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_new_window_basic() {
        let backend = MockBackend::new().with_stdout("");
        let _ = NewWindow::new(&backend).execute().unwrap();
        assert_eq!(backend.last_args(), vec!["new-window"]);
    }

    #[test]
    fn test_new_window_with_name_and_dir() {
        let backend = MockBackend::new().with_stdout("");
        let _ = NewWindow::new(&backend)
            .name("dev")
            .start_directory("/tmp")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["new-window", "-n", "dev", "-c", "/tmp"]
        );
    }

    #[test]
    fn test_new_window_with_print_and_format() {
        let backend = MockBackend::new().with_stdout("@1:dev\n");
        let output = NewWindow::new(&backend)
            .print()
            .format("#{window_id}:#{window_name}")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["new-window", "-P", "-F", "#{window_id}:#{window_name}"]
        );
        assert_eq!(output.line, Some("@1:dev".to_string()));
    }

    #[test]
    fn test_new_window_empty_output() {
        let backend = MockBackend::new().with_stdout("");
        let output = NewWindow::new(&backend).execute().unwrap();
        assert!(output.line.is_none());
    }
}
