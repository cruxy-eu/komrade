//! What a tmux that hangs is asked: one thing, until it answers.
//!
//! A command that is given up stays in the queue of the server, which has room for 128 on macOS. Once that is full, macOS
//! refuses a connection as if no server ran, and a `tmux new-session`, mine as well, then starts a second server in its
//! place. So one question waits there for as long as it takes, and no other command is sent meanwhile. It ends when tmux
//! answers, and also when the server is gone.

use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::cmd::{Args, CmdBuilder};

/// Asks something that starts no server.
pub(super) struct Question;

impl Args for Question {
    fn apply<C: CmdBuilder>(&self, builder: &mut C) {
        builder.arg("list-sessions");
    }
}

/// Whether tmux hangs, as far as its last command says.
#[derive(Debug, Clone, Default)]
pub struct Hangs(Arc<State>);

#[derive(Debug, Default)]
struct State {
    hangs: Mutex<bool>,
    is_over: Condvar,
}

impl State {
    fn hangs(&self) -> MutexGuard<'_, bool> {
        self.hangs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Hangs {
    /// Waits until tmux may be asked, for `within` at most, and says whether it may.
    pub(super) fn ended(&self, within: Duration) -> bool {
        let waited = self
            .0
            .is_over
            .wait_timeout_while(self.0.hangs(), within, |hangs| *hangs);
        !*waited.unwrap_or_else(PoisonError::into_inner).0
    }

    /// tmux did not answer: `question` waits until it does, unless another one waits already.
    pub(super) fn began(&self, mut question: Command) -> std::io::Result<()> {
        let mut hangs = self.0.hangs();
        if *hangs {
            return Ok(());
        }
        let mut question = question
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let state = Arc::clone(&self.0);
        std::thread::Builder::new().spawn(move || {
            if let Err(error) = question.wait() {
                tracing::warn!(%error, "whether tmux answers again is not known");
            }
            *state.hangs() = false;
            state.is_over.notify_all();
        })?;
        *hangs = true;
        Ok(())
    }
}
