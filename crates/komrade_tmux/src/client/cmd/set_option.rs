use super::*;

/// set-option [-aFgopqsuUw] [-t target-pane] option [value]
/// (alias: set)
/// Set a window/session/server option.
pub struct SetOption<'b, B: Backend> {
    backend: &'b B,
    target: Option<String>,
    option: String,
    value: Option<String>,
    global: bool,
    window: bool,
    server: bool,
    expanded: bool,
    append: bool,
    unset: bool,
}

impl<'b, B: Backend> SetOption<'b, B> {
    pub fn new(backend: &'b B, option: &str) -> Self {
        Self {
            backend,
            target: None,
            option: option.to_string(),
            value: None,
            global: false,
            window: false,
            server: false,
            expanded: false,
            append: false,
            unset: false,
        }
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }

    pub fn value(mut self, value: &str) -> Self {
        self.value = Some(value.to_string());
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

    /// Set an option of the server (`-s`).
    pub fn server(mut self) -> Self {
        self.server = true;
        self
    }

    /// Have tmux read the value as a format, and set what it says (`-F`).
    pub fn expanded(mut self) -> Self {
        self.expanded = true;
        self
    }

    pub fn append(mut self) -> Self {
        self.append = true;
        self
    }

    pub fn unset(mut self) -> Self {
        self.unset = true;
        self
    }
}

impl<B: Backend> HasBackend for SetOption<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for SetOption<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("set-option");
        if self.global {
            builder.arg("-g");
        }
        if self.window {
            builder.arg("-w");
        }
        if self.server {
            builder.arg("-s");
        }
        if self.expanded {
            builder.arg("-F");
        }
        if self.append {
            builder.arg("-a");
        }
        if self.unset {
            builder.arg("-u");
        }
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
        builder.arg(&self.option);
        if let Some(value) = &self.value {
            builder.arg(value);
        }
    }
}

impl<B: Backend> Cmd for SetOption<'_, B> {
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
    fn test_set_option_basic() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = SetOption::new(&backend, "status-style")
            .value("bg=red")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["set-option", "status-style", "bg=red"]
        );
    }

    #[test]
    fn test_set_option_global() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = SetOption::new(&backend, "status-style")
            .global()
            .value("bg=blue")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["set-option", "-g", "status-style", "bg=blue"]
        );
    }

    #[test]
    fn test_set_option_with_target_and_value() {
        let backend = MockBackend::new().with_stdout("");
        let _: () = SetOption::new(&backend, "status-style")
            .target("$1")
            .value("bg=green")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec!["set-option", "-t", "$1", "status-style", "bg=green"]
        );
    }
}
