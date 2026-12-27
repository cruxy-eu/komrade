//! A typed client of the sessions on the control plane: one method for each operation, and the live state.
//!
//! It re-exports the types of `komrade_sessions_api` that its methods name, so its callers depend on it alone.
//!
//! ```no_run
//! use komrade_control_client::{ControlClient, ControlClientConfiguration};
//! use komrade_sessions_client::{OpenTerminal, SessionId, SessionsClient, TerminalOf};
//!
//! # async fn open() -> Result<(), Box<dyn std::error::Error>> {
//! let control = ControlClient::new(ControlClientConfiguration::new("/run/user/1000/komrade/daemon.sock"))?;
//! let sessions = SessionsClient::new(control);
//! let of = TerminalOf::Session { id: SessionId::from("a1b2c3d4") };
//! sessions.open_terminal(OpenTerminal { of, client: None }).await??;
//! # Ok(())
//! # }
//! ```
//!
//! # IO
//!
//! It does none of its own: it calls `komrade_control_client`.

use komrade_control_client::{ControlClient, LiveStream, SendError, StreamError};

pub use komrade_control_api::StreamMessage;
pub use komrade_sessions_api::{
    Caller, ClientName, ClientNameError, CommandLine, CommandLineError, EndSession,
    EndSessionError, EndSessionWithWorktree, KomradeName, Lobby, NestedRepository, OpenTerminal,
    OpenTerminalError, Opened, Place, PruneSessions, PruneSessionsError, Pruned, ReadTerminal,
    ReadTerminalError, RenameSession, RenameSessionError, Screen, Session, SessionId, SessionList,
    SessionListChange, SessionName, Sessions, StartSession, StartSessionError,
    StartSessionInWorktree, StartShell, StartShellError, StartTerminal, StartTerminalError,
    StartedBy, StartedShell, StartedTerminal, Terminal, TerminalName, TerminalNameError,
    TerminalOf, TerminalOutcome, TerminalState, Timestamp, Window, WorkToLose, WorkspaceAddress,
};

/// A client of the sessions, over a client of the control plane. A clone shares its connections.
#[derive(Debug, Clone)]
pub struct SessionsClient {
    control: ControlClient,
}

impl SessionsClient {
    pub fn new(control: ControlClient) -> Self {
        Self { control }
    }

    /// Follows the sessions of the daemon's machine: the whole list first, then what changes in it.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow`] says.
    pub async fn follow(&self) -> exn::Result<LiveStream<Sessions>, StreamError> {
        self.control.follow().await
    }

    /// The sessions as they are now.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::snapshot`] says: [`StreamError::Unreadable`] when the daemon is from before the list.
    pub async fn list(&self) -> exn::Result<SessionList, StreamError> {
        self.control.snapshot::<Sessions>().await
    }

    /// Starts a session in a directory that is there. Nothing shows it until it is opened.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn start_session(
        &self,
        start: StartSession,
    ) -> exn::Result<Result<Session, StartSessionError>, SendError> {
        self.control.send(start).await
    }

    /// Makes a worktree and starts a session in it. The client of the control plane needs a request timeout as long as
    /// that takes.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn start_session_in_worktree(
        &self,
        start: StartSessionInWorktree,
    ) -> exn::Result<Result<Session, StartSessionError>, SendError> {
        self.control.send(start).await
    }

    /// Removes the worktree that was made for a session, and ends the session. The client of the control plane needs a
    /// request timeout as long as that takes.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn end_session_with_worktree(
        &self,
        end: EndSessionWithWorktree,
    ) -> exn::Result<Result<Session, EndSessionError>, SendError> {
        self.control.send(end).await
    }

    /// Gives a session another name in its place.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn rename_session(
        &self,
        rename: RenameSession,
    ) -> exn::Result<Result<Session, RenameSessionError>, SendError> {
        self.control.send(rename).await
    }

    /// Ends a session. Its directory stays, and a caller who is in it goes to the lobby.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn end_session(
        &self,
        end: EndSession,
    ) -> exn::Result<Result<Session, EndSessionError>, SendError> {
        self.control.send(end).await
    }

    /// Forgets those of the sessions that are named whose directory is gone.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn prune_sessions(
        &self,
        prune: PruneSessions,
    ) -> exn::Result<Result<Pruned, PruneSessionsError>, SendError> {
        self.control.send(prune).await
    }

    /// Starts the tmux session of a session again when it is gone, for a caller that attaches to it itself.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn start_terminal(
        &self,
        start: StartTerminal,
    ) -> exn::Result<Result<StartedTerminal, StartTerminalError>, SendError> {
        self.control.send(start).await
    }

    /// Starts a tmux session with my shell in a directory, which is no session, unless one is there, for a caller that
    /// attaches to it itself.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn start_shell(
        &self,
        start: StartShell,
    ) -> exn::Result<Result<StartedShell, StartShellError>, SendError> {
        self.control.send(start).await
    }

    /// Shows a tmux session in the tmux client that is named, or in the one I used last.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn open_terminal(
        &self,
        open: OpenTerminal,
    ) -> exn::Result<Result<Opened, OpenTerminalError>, SendError> {
        self.control.send(open).await
    }

    /// Reads what is on the screen of a tmux session.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn read_terminal(
        &self,
        read: ReadTerminal,
    ) -> exn::Result<Result<Screen, ReadTerminalError>, SendError> {
        self.control.send(read).await
    }
}
