//! The terminals of this machine, over a PTY backend: tmux sessions on the default server in production.
//!
//! [`PtyTerminals`] fills [`Terminals`] of `komrade_session`. It translates, and decides nothing.

use std::collections::BTreeMap;

use komrade_pty::{AlivePty, ConnectError, Pty, PtyBackend, PtyName};
use komrade_session::{
    AnnounceError, AttachTerminalError, EndTerminalError, ListTerminalsError, LiveTerminal,
    ReadTerminalError, RenameTerminalError, Runs, SendClientsError, Show, ShowTerminalError,
    SizeCounts, StartTerminal, StartTerminalError, StartedBy, TerminalName, TerminalSize,
    TerminalWindow, Terminals,
};

use crate::attached::{AttachedPty, pty_size};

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
            Show::SwitchClient { client } => pty.switch_client(client.as_str()),
            Show::Attach => pty.attach(),
        };
        shown.map_err(|error| failed(error.to_string()))
    }

    async fn attach(
        &self,
        name: &TerminalName,
        size: TerminalSize,
        counts: SizeCounts,
    ) -> Result<AttachedPty, AttachTerminalError> {
        let not_attached = |reason: String| AttachTerminalError::NotAttached {
            name: name.clone(),
            reason,
        };
        let backend = self
            .backend
            .ok_or_else(|| not_attached(NO_RUNTIME.to_owned()))?;
        let pty = backend
            .connect(&pty_name(name))
            .map_err(|error| match *error {
                ConnectError::NotFound => AttachTerminalError::NotThere { name: name.clone() },
                _ => not_attached(error.to_string()),
            })?;
        let counts = match counts {
            SizeCounts::Always => komrade_pty::SizeCounts::Always,
            SizeCounts::WhenAlone => komrade_pty::SizeCounts::WhenAlone,
        };
        let stream = pty
            .stream(pty_size(size), counts)
            .map_err(|error| not_attached(error.to_string()))?;
        AttachedPty::over(stream).map_err(|error| not_attached(error.to_string()))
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
