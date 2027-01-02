//! The terminals of this machine, over a PTY backend: tmux sessions on the default server in production.
//!
//! [`PtyTerminals`] fills [`Terminals`] of `komrade_session`. It translates, and decides nothing.

use std::collections::BTreeMap;

use komrade_pty::{AlivePty, ConnectError, Pty, PtyBackend, PtyName, RenameError, SpawnError};
use komrade_session::{
    AttachTerminalError, EndTerminalError, ListTerminalsError, LiveTerminal, ReadTerminalError,
    RenameTerminalError, Running, RunningError, Runs, SessionId, Sizing, StartTerminal,
    StartTerminalError, StartedBy, TerminalName, TerminalSize, TerminalWindow, Terminals,
};

use crate::attached::{AttachedPty, pty_size, pty_sizing};

/// The terminals of a PTY backend, or none when the machine has no backend.
#[derive(Debug)]
pub struct PtyTerminals<'a, B: PtyBackend> {
    backend: Option<&'a B>,
}

/// What a call says when the machine has no terminal runtime.
pub(crate) const NO_RUNTIME: &str = "this machine has no terminal runtime";

impl<'a, B: PtyBackend> PtyTerminals<'a, B> {
    pub fn new(backend: Option<&'a B>) -> Self {
        Self { backend }
    }

    fn pty(&self, name: &TerminalName) -> Result<B::Pty, String> {
        let backend = self.backend.ok_or_else(|| NO_RUNTIME.to_owned())?;
        backend
            .connect(&pty_name(name))
            .map_err(|error| error.to_string())
    }
}

/// The name of a terminal, as the backend knows it.
pub fn pty_name(name: &TerminalName) -> PtyName {
    PtyName::new(name.as_str())
}

/// The name of a PTY session, as the sessions know it.
pub fn terminal_name(name: &PtyName) -> TerminalName {
    TerminalName::new(name.as_str())
}

/// A PTY session that is alive, as the sessions see it.
fn live_terminal(pty: AlivePty) -> LiveTerminal {
    LiveTerminal {
        directory: pty.directory,
        is_marked: pty.is_marked,
        started_by: match pty.started_by {
            komrade_pty::StartedBy::Komrade => StartedBy::Komrade,
            komrade_pty::StartedBy::NotKnown => StartedBy::NotKnown,
        },
        renamed_for: pty.renamed_for.map(SessionId::from),
        attached: pty.attached,
        last_active: pty.last_active,
        windows: pty
            .windows
            .into_iter()
            .map(|window| TerminalWindow {
                index: window.index,
                name: window.name,
                active: window.active,
            })
            .collect(),
    }
}

impl<B: PtyBackend> Terminals for PtyTerminals<'_, B> {
    type Attached = AttachedPty;

    async fn live(&self) -> Result<BTreeMap<TerminalName, LiveTerminal>, ListTerminalsError> {
        let Some(backend) = self.backend else {
            return Ok(BTreeMap::new());
        };
        let alive = backend.alive().map_err(|error| ListTerminalsError {
            reason: error.to_string(),
        })?;
        Ok(alive
            .into_iter()
            .map(|pty| (terminal_name(&pty.name), live_terminal(pty)))
            .collect())
    }

    async fn read(&self, name: &TerminalName) -> Result<String, ReadTerminalError> {
        let not_read = |reason: String| ReadTerminalError::NotRead {
            name: name.clone(),
            reason,
        };
        let backend = self
            .backend
            .ok_or_else(|| not_read(NO_RUNTIME.to_owned()))?;
        let pty = backend
            .connect(&pty_name(name))
            .map_err(|error| match *error {
                ConnectError::NotFound => ReadTerminalError::NotThere { name: name.clone() },
                _ => not_read(error.to_string()),
            })?;
        pty.screen().map_err(|error| not_read(error.to_string()))
    }

    async fn running(&self, name: &TerminalName) -> Result<Running, RunningError> {
        let not_known = |reason: String| RunningError::NotKnown {
            name: name.clone(),
            reason,
        };
        let backend = self
            .backend
            .ok_or_else(|| not_known(NO_RUNTIME.to_owned()))?;
        let pty = backend
            .connect(&pty_name(name))
            .map_err(|error| match *error {
                ConnectError::NotFound => RunningError::NotThere { name: name.clone() },
                _ => not_known(error.to_string()),
            })?;
        let running = pty.running();
        Ok(
            match running.map_err(|error| not_known(error.to_string()))? {
                komrade_pty::Running::Nothing => Running::Nothing,
                komrade_pty::Running::AProgram => Running::AProgram,
            },
        )
    }

    async fn start(&self, start: &StartTerminal) -> Result<(), StartTerminalError> {
        let failed = |reason: String| StartTerminalError::NotStarted {
            name: start.name.clone(),
            reason,
        };
        let backend = self.backend.ok_or_else(|| failed(NO_RUNTIME.to_owned()))?;
        let name = pty_name(&start.name);
        let started = match &start.runs {
            Runs::Shell => backend.spawn_shell(&name, &start.directory),
            Runs::ShellAfter { line } => backend.spawn_shell_after(line, &name, &start.directory),
            Runs::Command { command } => backend.spawn(command, &name, &start.directory),
        };
        started.map(drop).map_err(|error| match &*error {
            SpawnError::NotKnown { reason, .. } => StartTerminalError::Unclear {
                name: start.name.clone(),
                reason: reason.clone(),
            },
            SpawnError::Failed { .. } | SpawnError::ShellFailed { .. } => failed(error.to_string()),
        })
    }

    async fn attach(
        &self,
        name: &TerminalName,
        size: TerminalSize,
        sizing: Sizing,
    ) -> Result<AttachedPty, AttachTerminalError> {
        let not_attached = |reason: String| AttachTerminalError::NotAttached {
            name: name.clone(),
            reason,
        };
        let no_runtime = |reason: String| AttachTerminalError::NoRuntime {
            name: name.clone(),
            reason,
        };
        let backend = self
            .backend
            .ok_or_else(|| no_runtime(NO_RUNTIME.to_owned()))?;
        let pty = backend
            .connect(&pty_name(name))
            .map_err(|error| match *error {
                ConnectError::NotFound => AttachTerminalError::NotThere { name: name.clone() },
                ConnectError::NotInstalled { .. } => no_runtime(error.to_string()),
                ConnectError::NotListed { .. } => not_attached(error.to_string()),
            })?;
        let stream = pty
            .stream(pty_size(size), pty_sizing(sizing))
            .map_err(|error| not_attached(error.to_string()))?;
        AttachedPty::over(stream).map_err(|error| not_attached(error.to_string()))
    }

    async fn rename(
        &self,
        of: &SessionId,
        from: &TerminalName,
        to: &TerminalName,
    ) -> Result<(), RenameTerminalError> {
        let failed = |reason: String| RenameTerminalError::NotRenamed {
            from: from.clone(),
            to: to.clone(),
            reason,
        };
        let unclear = |reason: String| RenameTerminalError::Unclear {
            from: from.clone(),
            to: to.clone(),
            reason,
        };
        let backend = self.backend.ok_or_else(|| failed(NO_RUNTIME.to_owned()))?;
        let pty = backend
            .connect(&pty_name(from))
            .map_err(|error| match *error {
                // It was there when it was listed: a rename from before may have come through since.
                ConnectError::NotFound => unclear(error.to_string()),
                ConnectError::NotListed { .. } | ConnectError::NotInstalled { .. } => {
                    failed(error.to_string())
                }
            })?;
        pty.rename(&pty_name(to), of.as_str())
            .map_err(|error| match &*error {
                RenameError::NotKnown { reason, .. } => unclear(reason.clone()),
                RenameError::NotThere => unclear(error.to_string()),
                RenameError::Failed(_) => failed(error.to_string()),
            })
    }

    async fn end(&self, name: &TerminalName) -> Result<(), EndTerminalError> {
        let failed = |reason: String| EndTerminalError {
            name: name.clone(),
            reason,
        };
        let ended = self
            .pty(name)
            .and_then(|pty| pty.kill().map_err(|error| error.to_string()));
        let Err(reason) = ended else {
            return Ok(());
        };
        // It may have ended by itself since it was listed.
        match self.live().await {
            Ok(live) if !live.contains_key(name) => Ok(()),
            _ => Err(failed(reason)),
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_pty::MockPtyBackend;
    use komrade_session::MemoryTerminals;

    use super::*;

    /// How it ends to rename the terminal `claude` of `terminals` to `login`.
    async fn to_login(terminals: &impl Terminals) -> RenameTerminalError {
        let [from, to] = ["claude", "login"].map(TerminalName::new);
        let id = SessionId::from("a1b2c3d4".to_owned());
        terminals.rename(&id, &from, &to).await.unwrap_err()
    }

    #[tokio::test]
    async fn a_terminal_that_went_since_it_was_listed_may_have_the_new_name() {
        let gone = MockPtyBackend::default();
        let renamed = MockPtyBackend::default().with_alive("login");
        let goes = MockPtyBackend::default().with_alive("claude");
        goes.next_rename_is_too_late();

        for said in [
            to_login(&PtyTerminals::new(Some(&gone))).await,
            to_login(&PtyTerminals::new(Some(&renamed))).await,
            to_login(&PtyTerminals::new(Some(&goes))).await,
            to_login(&MemoryTerminals::new()).await,
            to_login(&MemoryTerminals::with_live([("login", "/work")])).await,
        ] {
            assert!(
                matches!(said, RenameTerminalError::Unclear { .. }),
                "{said}"
            );
        }
    }

    #[tokio::test]
    async fn a_terminal_keeps_its_name_when_another_one_has_the_new_one() {
        let both = [("claude", "/work"), ("login", "/work")];
        let backend = MockPtyBackend::default()
            .with_alive("claude")
            .with_alive("login");

        for said in [
            to_login(&PtyTerminals::new(Some(&backend))).await,
            to_login(&MemoryTerminals::with_live(both)).await,
        ] {
            assert!(
                matches!(said, RenameTerminalError::NotRenamed { .. }),
                "{said}"
            );
        }
    }
}
