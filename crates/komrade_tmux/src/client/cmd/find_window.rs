use super::*;
use std::io::{BufRead, BufReader, Read};

/// find-window [-CiNrTZ] [-t target-pane] match-string
/// (alias: findw)
/// Search for a pattern or regular expression in windows.
pub struct FindWindow<'b, B: Backend> {
    backend: &'b B,
    target: Option<String>,
    match_string: String,
    regex: bool,
    content: bool,
    name_only: bool,
    ignore_case: bool,
}

pub struct FindWindowOutput {
    pub lines: Vec<String>,
}

impl<'b, B: Backend> FindWindow<'b, B> {
    pub fn new(backend: &'b B, match_string: &str) -> Self {
        Self {
            backend,
            target: None,
            match_string: match_string.to_string(),
            regex: false,
            content: false,
            name_only: false,
            ignore_case: false,
        }
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }

    pub fn regex(mut self) -> Self {
        self.regex = true;
        self
    }

    pub fn content(mut self) -> Self {
        self.content = true;
        self
    }

    pub fn name_only(mut self) -> Self {
        self.name_only = true;
        self
    }

    pub fn ignore_case(mut self) -> Self {
        self.ignore_case = true;
        self
    }
}

impl<B: Backend> HasBackend for FindWindow<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for FindWindow<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("find-window");
        if self.regex {
            builder.arg("-r");
        }
        if self.content {
            builder.arg("-C");
        }
        if self.name_only {
            builder.arg("-N");
        }
        if self.ignore_case {
            builder.arg("-i");
        }
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
        builder.arg(&self.match_string);
    }
}

impl<B: Backend> Cmd for FindWindow<'_, B> {
    type Output = FindWindowOutput;

    fn handle(mut process: CmdProcess) -> Result<FindWindowOutput, TmuxError> {
        let reader = BufReader::new(&mut process.stdout);
        let mut output = FindWindowOutput { lines: Vec::new() };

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
    fn test_find_window_basic() {
        let backend = MockBackend::new().with_stdout("0: dev\n");
        let output = FindWindow::new(&backend, "dev").execute().unwrap();
        assert_eq!(output.lines, vec!["0: dev"]);
        assert_eq!(backend.last_args(), vec!["find-window", "dev"]);
    }

    #[test]
    fn test_find_window_with_regex() {
        let backend = MockBackend::new().with_stdout("");
        let _ = FindWindow::new(&backend, "dev.*")
            .regex()
            .execute()
            .unwrap();
        assert_eq!(backend.last_args(), vec!["find-window", "-r", "dev.*"]);
    }

    #[test]
    fn test_find_window_with_multiple_flags() {
        let backend = MockBackend::new().with_stdout("");
        let _ = FindWindow::new(&backend, "test")
            .content()
            .name_only()
            .ignore_case()
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["find-window", "-C", "-N", "-i", "test"]
        );
    }
}
