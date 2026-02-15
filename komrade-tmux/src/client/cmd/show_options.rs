use super::*;
use std::io::{BufRead, BufReader, Read};

/// show-options [-AgHpqsvw] [-t target-pane] [option]
/// (alias: show)
/// Show options. With -g show global options.
pub struct ShowOptions<'b, B: Backend> {
    backend: &'b B,
    target: Option<String>,
    option: Option<String>,
    global: bool,
    window: bool,
    value_only: bool,
}

pub struct ShowOptionsOutput {
    pub lines: Vec<String>,
}

impl<'b, B: Backend> ShowOptions<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            target: None,
            option: None,
            global: false,
            window: false,
            value_only: false,
        }
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }

    pub fn option(mut self, option: &str) -> Self {
        self.option = Some(option.to_string());
        self
    }

    pub fn global(mut self) -> Self {
        self.global = true;
        self
    }

    pub fn window(mut self) -> Self {
        self.window = true;
        self
    }

    pub fn value_only(mut self) -> Self {
        self.value_only = true;
        self
    }
}

impl<B: Backend> HasBackend for ShowOptions<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for ShowOptions<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("show-options");
        if self.global {
            builder.arg("-g");
        }
        if self.window {
            builder.arg("-w");
        }
        if self.value_only {
            builder.arg("-v");
        }
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
        if let Some(option) = &self.option {
            builder.arg(option);
        }
    }
}

impl<B: Backend> Cmd for ShowOptions<'_, B> {
    type Output = ShowOptionsOutput;

    fn handle(mut process: CmdProcess) -> Result<ShowOptionsOutput, TmuxError> {
        let reader = BufReader::new(&mut process.stdout);
        let mut output = ShowOptionsOutput { lines: Vec::new() };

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
    fn test_show_options_basic() {
        let backend = MockBackend::new().with_stdout("status on\nbase-index 0\n");
        let output = ShowOptions::new(&backend).execute().unwrap();
        assert_eq!(output.lines, vec!["status on", "base-index 0"]);
        assert_eq!(backend.last_args(), vec!["show-options"]);
    }

    #[test]
    fn test_show_options_with_option_and_value_only() {
        let backend = MockBackend::new().with_stdout("on\n");
        let output = ShowOptions::new(&backend)
            .option("status")
            .value_only()
            .execute()
            .unwrap();
        assert_eq!(output.lines, vec!["on"]);
        assert_eq!(backend.last_args(), vec!["show-options", "-v", "status"]);
    }

    #[test]
    fn test_show_options_global() {
        let backend = MockBackend::new().with_stdout("status on\n");
        let _ = ShowOptions::new(&backend).global().execute().unwrap();
        assert_eq!(backend.last_args(), vec!["show-options", "-g"]);
    }
}
