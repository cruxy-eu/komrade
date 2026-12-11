//! A typed client of the sessions on the control plane: one method for each operation.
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

use komrade_control_client::{ControlClient, SendError};

pub use komrade_sessions_api::{OpenSession, OpenSessionError, Opened, SessionId, Sessions};

/// A client of the sessions, over a client of the control plane. A clone shares its connections.
#[derive(Debug, Clone)]
pub struct SessionsClient {
    control: ControlClient,
}

impl SessionsClient {
    pub fn new(control: ControlClient) -> Self {
        Self { control }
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
