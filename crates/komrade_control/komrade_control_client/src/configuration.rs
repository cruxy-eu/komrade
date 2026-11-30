//! What a client of the control plane is configured with.

use std::path::PathBuf;
use std::time::Duration;

/// What a [`ControlClient`](crate::ControlClient) is configured with.
///
/// ```
/// use std::time::Duration;
///
/// use komrade_control_client::ControlClientConfiguration;
///
/// let mut configuration = ControlClientConfiguration::new("/run/user/1000/komrade/daemon.sock");
/// assert_eq!(configuration.request_timeout, Duration::from_secs(30));
///
/// configuration.request_timeout = Duration::from_secs(5);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlClientConfiguration {
    /// Required.
    ///
    /// The daemon's Unix socket: `daemon.sock` in komrade's runtime directory.
    pub socket: PathBuf,
    /// Default: 30 seconds.
    ///
    /// How long the client waits for the daemon: for the answer to an operation,
    /// and for the daemon to take a new live stream.
    /// A stream that is open waits for its next message as long as it takes.
    pub request_timeout: Duration,
}

impl ControlClientConfiguration {
    /// The defaults, for a client of the daemon that listens on `socket`.
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: socket.into(),
            request_timeout: Duration::from_secs(30),
        }
    }
}
