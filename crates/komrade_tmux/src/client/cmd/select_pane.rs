use super::*;

/// What becomes of the keys that come for a pane. tmux still answers what the program in it asks of the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneInput {
    /// They reach the program in it.
    On,
    /// tmux drops them, those of `send-keys` too.
    Off,
}

/// select-pane -d | -e [-t target-pane]
/// Turn the input of a pane on or off. No other pane becomes the active one.
pub struct SelectPane<'b, B: Backend> {
    backend: &'b B,
    target: Option<String>,
    input: PaneInput,
}

impl<'b, B: Backend> SelectPane<'b, B> {
    pub fn new(backend: &'b B, input: PaneInput) -> Self {
        Self {
            backend,
            target: None,
            input,
        }
    }

    pub fn target(mut self, target: &str) -> Self {
        self.target = Some(target.to_string());
        self
    }
}

impl<B: Backend> HasBackend for SelectPane<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for SelectPane<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("select-pane").arg(match self.input {
            PaneInput::On => "-e",
            PaneInput::Off => "-d",
        });
        if let Some(target) = &self.target {
            builder.arg("-t").arg(target);
        }
    }
}

impl<B: Backend> Cmd for SelectPane<'_, B> {
    type Output = ();

    fn handle(process: CmdProcess) -> Result<(), TmuxError> {
        succeeded(process)
    }
}
