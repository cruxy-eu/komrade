use super::literal::literal;
use super::*;

/// new-session [-AdDEPX] [-c start-directory] [-e environment] [-f flags]
///             [-F format] [-n window-name] [-s session-name] [-t group-name]
///             [-x width] [-y height] [shell-command]
/// (alias: new)
/// Create a new session.
pub struct NewSession<'b, B: Backend> {
    backend: &'b B,
    socket: Option<String>,
    detached: bool,
    session_name: Option<String>,
    start_directory: Option<String>,
    shell_command: Option<String>,
    environment: Vec<(String, String)>,
    format: Option<String>,
}

pub struct NewSessionOutput {
    /// What `-P` printed, when that was asked.
    pub line: Option<String>,
}

impl<'b, B: Backend> NewSession<'b, B> {
    pub fn new(backend: &'b B) -> Self {
        Self {
            backend,
            socket: None,
            detached: false,
            session_name: None,
            start_directory: None,
            shell_command: None,
            environment: Vec::new(),
            format: None,
        }
    }

    pub fn socket(mut self, socket: &str) -> Self {
        self.socket = Some(socket.to_string());
        self
    }

    pub fn detached(mut self) -> Self {
        self.detached = true;
        self
    }

    /// Print this about the new session (`-P -F <format>`).
    pub fn print(mut self, format: &str) -> Self {
        self.format = Some(format.to_string());
        self
    }

    pub fn session_name(mut self, name: &str) -> Self {
        self.session_name = Some(name.to_string());
        self
    }

    pub fn start_directory(mut self, dir: &str) -> Self {
        self.start_directory = Some(dir.to_string());
        self
    }

    pub fn shell_command(mut self, cmd: &str) -> Self {
        self.shell_command = Some(cmd.to_string());
        self
    }

    pub fn env(mut self, key: &str, value: &str) -> Self {
        self.environment.push((key.to_string(), value.to_string()));
        self
    }
}

impl<B: Backend> HasBackend for NewSession<'_, B> {
    type B = B;
    fn backend(&self) -> &B {
        self.backend
    }
}

impl<B: Backend> Args for NewSession<'_, B> {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(socket);
        }
        builder.arg("new-session");
        if self.detached {
            builder.arg("-d");
        }
        if let Some(format) = &self.format {
            builder.arg("-P").arg("-F").arg(format);
        }
        if let Some(name) = &self.session_name {
            builder.arg("-s").arg(&literal(name));
        }
        if let Some(dir) = &self.start_directory {
            builder.arg("-c").arg(&literal(dir));
        }
        for (key, value) in &self.environment {
            builder.arg("-e").arg(&format!("{key}={value}"));
        }
        if let Some(cmd) = &self.shell_command {
            builder.arg(cmd);
        }
    }
}

impl<B: Backend> Cmd for NewSession<'_, B> {
    type Output = NewSessionOutput;
    const WAITS_FOR: WaitsFor = WaitsFor::TmuxThatStarts;

    fn handle(mut process: CmdProcess) -> Result<NewSessionOutput, TmuxError> {
        let mut printed = String::new();
        process.stdout.read_to_string(&mut printed)?;
        if let Some(mut child) = process.child {
            let status = child.wait()?;
            if !status.success() {
                let mut err = String::new();
                process.stderr.read_to_string(&mut err)?;
                return Err(TmuxError::CommandError(err));
            }
        }
        let line = printed.lines().next().map(str::trim);
        Ok(NewSessionOutput {
            line: line.filter(|line| !line.is_empty()).map(str::to_string),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::cmd::test_helpers::MockBackend;

    #[test]
    fn test_new_session_detached_with_socket_and_dir() {
        let backend = MockBackend::new().with_stdout("");
        let _ = NewSession::new(&backend)
            .socket("/tmp/tmux-komrade.sock")
            .detached()
            .session_name("my-session")
            .start_directory("/home/user/project")
            .shell_command("bash")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec![
                "-S",
                "/tmp/tmux-komrade.sock",
                "new-session",
                "-d",
                "-s",
                "my-session",
                "-c",
                "/home/user/project",
                "bash",
            ]
        );
    }

    #[test]
    fn test_new_session_prints_what_is_asked_of_it() {
        let backend = MockBackend::new().with_stdout("$3\n");
        let output = NewSession::new(&backend)
            .detached()
            .print("#{session_id}")
            .session_name("dev")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec![
                "new-session",
                "-d",
                "-P",
                "-F",
                "#{session_id}",
                "-s",
                "dev"
            ]
        );
        assert_eq!(output.line.as_deref(), Some("$3"));
    }

    #[test]
    fn test_new_session_with_environment() {
        let backend = MockBackend::new().with_stdout("");
        let _ = NewSession::new(&backend)
            .socket("/tmp/tmux.sock")
            .detached()
            .session_name("dev")
            .env("FOO", "bar")
            .env("BAZ", "qux")
            .shell_command("zsh")
            .execute()
            .unwrap();
        assert_eq!(
            backend.last_args(),
            vec![
                "-S",
                "/tmp/tmux.sock",
                "new-session",
                "-d",
                "-s",
                "dev",
                "-e",
                "FOO=bar",
                "-e",
                "BAZ=qux",
                "zsh",
            ]
        );
    }
}
