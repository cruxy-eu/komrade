use std::path::PathBuf;
use std::process::Command;

use super::cmd::{Args, CmdBuilder, CommandBuilder};
use super::{Backend, Hangs};

pub struct RawBackend {
    bin: String,
    /// The socket of a server of its own. The default server without one.
    socket: Option<PathBuf>,
    dropped: &'static [&'static str],
    hangs: Hangs,
}

impl RawBackend {
    /// The default server, and commands without the variables `dropped` in their environment.
    pub fn new(dropped: &'static [&'static str]) -> Self {
        RawBackend {
            bin: "tmux".to_string(),
            socket: None,
            dropped,
            hangs: Hangs::default(),
        }
    }

    /// The variables that its commands drop from their environment.
    pub fn dropped(&self) -> &'static [&'static str] {
        self.dropped
    }

    /// tmux on a server of its own, at `socket`, which reads no configuration of the user.
    pub fn on_socket(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: Some(socket.into()),
            ..Self::new(&[])
        }
    }
}

impl Backend for RawBackend {
    fn command<A: Args>(&self, args: &A) -> Command {
        let mut builder = CommandBuilder::new(&self.bin, self.dropped);
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(&socket.to_string_lossy());
            builder.arg("-f").arg("/dev/null");
        }
        builder.with(args);
        builder.build()
    }

    fn hangs(&self) -> &Hangs {
        &self.hangs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NewSession;

    impl Args for NewSession {
        fn apply<C: CmdBuilder>(&self, builder: &mut C) {
            builder.arg("new-session");
        }
    }

    #[test]
    fn a_command_does_not_hand_the_dropped_variables_to_the_server_that_it_may_start() {
        let command = RawBackend::new(&["A_TOKEN", "A_SESSION"]).command(&NewSession);

        let changed: Vec<_> = command.get_envs().collect();
        assert_eq!(
            changed,
            [("A_SESSION".as_ref(), None), ("A_TOKEN".as_ref(), None)]
        );
    }
}
