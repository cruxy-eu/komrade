use std::path::PathBuf;
use std::process::Command;

use super::Backend;
use super::cmd::{Args, CmdBuilder, CommandBuilder};

pub struct RawBackend {
    bin: String,
    /// The socket of a server of its own. The default server without one.
    socket: Option<PathBuf>,
}

impl Default for RawBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl RawBackend {
    pub fn new() -> Self {
        RawBackend {
            bin: "tmux".to_string(),
            socket: None,
        }
    }

    /// tmux on a server of its own, at `socket`, which reads no configuration of the user.
    pub fn on_socket(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: Some(socket.into()),
            ..Self::new()
        }
    }
}

impl Backend for RawBackend {
    fn command<A: Args>(&self, args: &A) -> Command {
        let mut builder = CommandBuilder::new(&self.bin);
        if let Some(socket) = &self.socket {
            builder.arg("-S").arg(&socket.to_string_lossy());
            builder.arg("-f").arg("/dev/null");
        }
        builder.with(args);
        builder.build()
    }
}
