//! The terminals of this machine, over a PTY backend: tmux sessions on the default server in production.
//!
//! [`PtyTerminals`] fills [`Terminals`] of `komrade_session`. It translates, and decides nothing.

use std::collections::BTreeMap;
use std::path::PathBuf;

use komrade_pty::{Pty, PtyBackend, PtyName};
use komrade_session::{
    AnnounceError, EndTerminalError, ListTerminalsError, RenameTerminalError, Runs,
    SendClientsError, Show, ShowTerminalError, StartTerminal, StartTerminalError, TerminalName,
    Terminals,
};

/// The terminals of a PTY backend, or none when the machine has no backend.
#[derive(Debug)]
pub struct PtyTerminals<'a, B: PtyBackend> {
    backend: Option<&'a B>,
}

/// What a call says when the machine has no terminal runtime.
const NO_RUNTIME: &str = "this machine has no terminal runtime";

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

impl<B: PtyBackend> Terminals for PtyTerminals<'_, B> {
    async fn live(&self) -> Result<BTreeMap<TerminalName, PathBuf>, ListTerminalsError> {
        let Some(backend) = self.backend else {
            return Ok(BTreeMap::new());
        };
        let alive = backend.alive().map_err(|error| ListTerminalsError {
            reason: error.to_string(),
        })?;
        Ok(alive
            .into_iter()
            .map(|pty| (terminal_name(&pty.name), pty.directory))
            .collect())
    }

    async fn start(&self, start: &StartTerminal) -> Result<(), StartTerminalError> {
        let failed = |reason: String| StartTerminalError {
            name: start.name.clone(),
            reason,
        };
        let backend = self.backend.ok_or_else(|| failed(NO_RUNTIME.to_owned()))?;
        let name = pty_name(&start.name);
        let started = match &start.runs {
            Runs::Shell => backend.spawn_shell(&name, &start.directory),
            Runs::Command { command } => backend.spawn(command, &name, &start.directory),
        };
        started.map(drop).map_err(|error| failed(error.to_string()))
    }

    async fn show(&self, name: &TerminalName, how: Show) -> Result<(), ShowTerminalError> {
        let failed = |reason: String| ShowTerminalError {
            name: name.clone(),
            reason,
        };
        let pty = self.pty(name).map_err(failed)?;
        let shown = match how {
            Show::Switch => pty.switch_to(),
            Show::Attach => pty.attach(),
        };
        shown.map_err(|error| failed(error.to_string()))
    }

    async fn rename(
        &self,
        from: &TerminalName,
        to: &TerminalName,
    ) -> Result<(), RenameTerminalError> {
        let failed = |reason: String| RenameTerminalError {
            from: from.clone(),
            to: to.clone(),
            reason,
        };
        let pty = self.pty(from).map_err(failed)?;
        pty.rename(&pty_name(to))
            .map_err(|error| failed(error.to_string()))
    }

    async fn send_clients(
        &self,
        from: &TerminalName,
        to: &TerminalName,
    ) -> Result<(), SendClientsError> {
        let failed = |reason: String| SendClientsError {
            from: from.clone(),
            to: to.clone(),
            reason,
        };
        let pty = self.pty(from).map_err(failed)?;
        pty.send_clients_to(&pty_name(to))
            .map_err(|error| failed(error.to_string()))
    }

    async fn announce(&self, name: &TerminalName, lines: &[String]) -> Result<(), AnnounceError> {
        let failed = |reason: String| AnnounceError {
            name: name.clone(),
            reason,
        };
        let pty = self.pty(name).map_err(failed)?;
        pty.announce(lines)
            .map_err(|error| failed(error.to_string()))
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
