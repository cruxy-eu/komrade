use std::process::Stdio;

use super::Backend;
use super::cmd::{Args, CmdBuilder, CmdProcess, CommandBuilder};
use crate::prelude::*;

pub struct RawBackend {
    bin: String,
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
        }
    }
}

impl Backend for RawBackend {
    fn call<A: Args>(&self, args: &A) -> Result<CmdProcess, TmuxError> {
        let mut builder = CommandBuilder::new(&self.bin);
        builder.with(args);

        let mut child = builder
            .build()
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();

        Ok(CmdProcess {
            stdout: Box::new(stdout),
            stderr: Box::new(stderr),
            child: Some(child),
        })
    }
}
