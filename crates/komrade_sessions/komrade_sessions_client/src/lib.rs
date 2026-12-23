//! A typed client of the sessions on the control plane: one method for each operation, and the live state.
//!
//! It re-exports the types of `komrade_sessions_api` that its methods name, so its callers depend on it alone.
//!
//! ```no_run
//! use komrade_control_client::{ControlClient, ControlClientConfiguration};
//! use komrade_sessions_client::{OpenSession, SessionId, SessionsClient};
//!
//! # async fn open() -> Result<(), Box<dyn std::error::Error>> {
//! let control = ControlClient::new(ControlClientConfiguration::new("/run/user/1000/komrade/daemon.sock"))?;
//! let sessions = SessionsClient::new(control);
//! sessions.open_session(OpenSession { id: SessionId::from("a1b2c3d4") }).await??;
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
    EndSession, EndSessionError, KomradeName, OpenSession, OpenSessionError, Opened, Place,
    RenameSession, RenameSessionError, Session, SessionId, SessionList, SessionListChange,
    SessionName, Sessions, StartSession, StartSessionError, Terminal, TerminalState,
    WorkspaceAddress,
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

    /// Ends a session. Its directory stays.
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

    /// Shows a session in the terminal that shows tmux, and brings that terminal to the front.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn open_session(
        &self,
        open: OpenSession,
    ) -> exn::Result<Result<Opened, OpenSessionError>, SendError> {
        self.control.send(open).await
    }
}
