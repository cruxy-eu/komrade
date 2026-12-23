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
    /// A stream that is open waits for its next message as long as it takes, unless
    /// [`silence_limit`](Self::silence_limit) says otherwise.
    pub request_timeout: Duration,
    /// Default: `None`, which waits as long as it takes.
    ///
    /// How long an open live stream may bring nothing at all, no message and no ping, while its caller waits for the
    /// next one. The stream then ends as unreachable: the daemon hangs with its socket open.
    /// The daemon pings every 15 seconds by default, so a limit is longer than that.
    pub silence_limit: Option<Duration>,
}

impl ControlClientConfiguration {
    /// The defaults, for a client of the daemon that listens on `socket`.
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: socket.into(),
            request_timeout: Duration::from_secs(30),
            silence_limit: None,
        }
    }
}
