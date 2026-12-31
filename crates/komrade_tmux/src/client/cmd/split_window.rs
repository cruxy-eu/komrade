use super::literal::literal;
use super::*;
use std::io::{BufRead, BufReader, Read};

/// split-window [-bdfhIPvZ] [-c start-directory] [-e environment]
///              [-F format] [-l size] [-t target-pane] [shell-command]
/// (alias: splitw)
/// Create a new pane by splitting target-pane.
pub struct SplitWindow<'b, B: Backend> {
    backend: &'b B,
    target: Option<String>,
    horizontal: bool,
    vertical: bool,
    start_directory: Option<String>,
    size: Option<String>,
    full: bool,
    before: bool,
    detached: bool,
    format: Option<String>,
    print: bool,
}

pub struct SplitWindowOutput {
    pub line: Option<String>,
}

impl<'b, B: Backend> SplitWindow<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            target: None,
            horizontal: false,
            vertical: false,
            start_directory: None,
            size: None,
            full: false,
            before: false,
            detached: false,
            format: None,
            print: false,
        }
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }

    pub fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }

    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }

    pub fn start_directory(mut self, dir: &str) -> Self {
        self.start_directory = Some(dir.to_string());
        self
    }

    pub fn size(mut self, size: &str) -> Self {
        self.size = Some(size.to_string());
        self
    }

    pub fn full(mut self) -> Self {
        self.full = true;
        self
    }

    pub fn before(mut self) -> Self {
        self.before = true;
        self
    }

    pub fn detached(mut self) -> Self {
        self.detached = true;
        self
    }

    pub fn format(mut self, format: &str) -> Self {
        self.format = Some(format.to_string());
        self
    }

    pub fn print(mut self) -> Self {
        self.print = true;
        self
    }
}

impl<B: Backend> HasBackend for SplitWindow<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for SplitWindow<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("split-window");
        if self.horizontal {
            builder.arg("-h");
        }
        if self.vertical {
            builder.arg("-v");
        }
        if self.full {
            builder.arg("-f");
        }
        if self.before {
            builder.arg("-b");
        }
        if self.detached {
            builder.arg("-d");
        }
        if self.print {
            builder.arg("-P");
        }
        if let Some(dir) = &self.start_directory {
            builder.arg("-c").arg(&literal(dir));
        }
        if let Some(size) = &self.size {
            builder.arg("-l").arg(size);
        }
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
        if let Some(format) = &self.format {
            builder.arg("-F").arg(format);
        }
    }
}

impl<B: Backend> Cmd for SplitWindow<'_, B> {
    type Output = SplitWindowOutput;

    fn handle(mut process: CmdProcess) -> Result<SplitWindowOutput, TmuxError> {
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

        Ok(SplitWindowOutput { line })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_split_window_horizontal() {
        let backend = MockBackend::new().with_stdout("");
        let _ = SplitWindow::new(&backend).horizontal().execute().unwrap();
        assert_eq!(backend.last_args(), vec!["split-window", "-h"]);
    }

    #[test]
    fn test_split_window_with_size() {
        let backend = MockBackend::new().with_stdout("");
        let _ = SplitWindow::new(&backend)
            .vertical()
            .size("50%")
            .execute()
            .unwrap();
        assert_eq!(backend.last_args(), vec!["split-window", "-v", "-l", "50%"]);
    }

    #[test]
    fn test_split_window_with_format_and_print() {
        let backend = MockBackend::new().with_stdout("%1\n");
        let output = SplitWindow::new(&backend)
            .print()
            .format("#{pane_id}")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["split-window", "-P", "-F", "#{pane_id}"]
        );
        assert_eq!(output.line, Some("%1".to_string()));
    }
}
