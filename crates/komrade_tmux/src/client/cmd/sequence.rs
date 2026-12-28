use super::*;

/// Several tmux commands in one call: the server handles no key between them, and runs none after one that failed.
pub struct Sequence<'b, B: Backend> {
    backend: &'b B,
    args: Vec<String>,
}

impl<'b, B: Backend> Sequence<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            args: Vec::new(),
        }
    }

    /// The commands as they are now, each word one, with a `;` between two commands.
    pub fn args(&self) -> &[String] {
        &self.args
    }

    pub fn then(mut self, command: &impl Args) -> Self {
        if !self.args.is_empty() {
            self.args.push(";".to_string());
        }
        command.apply(&mut self.args);
        self
    }
}

impl CmdBuilder for Vec<String> {
    fn arg(&mut self, value: &str) -> &mut Self {
        self.push(value.to_string());
        self
    }
}

impl<B: Backend> HasBackend for Sequence<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for Sequence<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        for arg in &self.args {
            builder.arg(arg);
        }
    }
}

impl<B: Backend> Cmd for Sequence<'_, B> {
    type Output = ();

    fn handle(process: CmdProcess) -> Result<(), TmuxError> {
        succeeded(process)
    }
}
