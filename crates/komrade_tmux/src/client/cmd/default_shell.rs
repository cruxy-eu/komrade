use super::*;

/// start-server ; show-options -g -v default-shell ; show-options -g -v default-command
/// Ask which shell tmux starts in a new pane. It starts the server when there is none, as `new-session` does.
pub struct AskDefaultShell<'b, B: Backend> {
    backend: &'b B,
}

/// Which shell tmux starts in a new pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultShell {
    /// `default-shell`: the path of the shell that runs every command, as a login shell when there is none.
    pub shell: String,
    /// `default-command`: what that shell runs in a pane without a command, when it is set.
    pub command: Option<String>,
}

impl<'b, B: Backend> AskDefaultShell<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self { backend }
    }
}

impl<B: Backend> HasBackend for AskDefaultShell<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for AskDefaultShell<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("start-server");
        for option in ["default-shell", "default-command"] {
            let show = ShowOptions::new(self.backend).global().value_only();
            builder.arg(";").with(&show.option(option));
        }
    }
}

impl<B: Backend> Cmd for AskDefaultShell<'_, B> {
    type Output = DefaultShell;
    const WAITS_FOR: WaitsFor = WaitsFor::TmuxThatStarts;

    fn handle(mut process: CmdProcess) -> Result<DefaultShell, TmuxError> {
        let mut printed = String::new();
        let read = process.stdout.read_to_string(&mut printed);
        read.map_err(|error| not_read(error.to_string()))?;
        succeeded(process)?;
        let mut lines = printed.lines().map(str::trim).filter(|it| !it.is_empty());
        let shell = lines
            .next()
            .ok_or_else(|| not_read("tmux does not say which shell it starts".to_owned()))?;
        Ok(DefaultShell {
            shell: shell.to_owned(),
            command: lines.next().map(str::to_owned),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn the_shell_of_a_new_pane_is_what_both_options_say() {
        for (said, command) in [
            ("/bin/zsh\n\n", None),
            ("/bin/zsh\n/usr/bin/fish -l\n", Some("/usr/bin/fish -l")),
        ] {
            let backend = MockBackend::new().with_stdout(said);
            let found = AskDefaultShell::new(&backend).execute().unwrap();
            assert_eq!(found.shell, "/bin/zsh");
            assert_eq!(found.command.as_deref(), command);
            assert_eq!(
                backend.last_args().join(" "),
                "start-server ; show-options -g -v default-shell ; show-options -g -v default-command"
            );
        }
        assert!(AskDefaultShell::new(&MockBackend::new()).execute().is_err());
    }
}
