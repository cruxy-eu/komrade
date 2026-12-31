//! What a client of the control plane is configured with.

use std::path::PathBuf;
use std::time::Duration;

use komrade_control_api::Token;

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
    /// for the daemon to take a new live stream, for it to take the [goodbye](crate::ByteWriter::close) of a client that
    /// followed the bytes of a subject, and for a [snapshot](crate::ControlClient::snapshot) alone.
    /// A stream that is open waits for its next message as long as it takes, unless
    /// [`silence_limit`](Self::silence_limit) says otherwise.
    pub request_timeout: Duration,
    /// Default: `None`, which waits as long as it takes.
    ///
    /// How long an open live stream may bring nothing at all, no message and no ping, while its caller waits for the
    /// next one. The stream of a feature then ends as [unanswered](crate::StreamError::Unanswered), and that of a subject
    /// as [unreachable](crate::SubjectStreamError::Unreachable): the daemon hangs with its socket open.
    /// The daemon pings every 15 seconds by default, so a limit is longer than that.
    pub silence_limit: Option<Duration>,
    /// Default: 64 MiB.
    ///
    /// The most bytes of one message of a live stream. What a feature sends stays far below it, so this is a guard. A
    /// stream that brings a longer one ends as [too large](crate::SubjectStreamError::TooLarge): opened again, it would
    /// bring the same.
    pub largest_message: usize,
    /// Default: `None`, which asks as the user of the machine.
    ///
    /// What proves who asks, sent with every operation and every stream. A session asks with its own.
    pub token: Option<Token>,
}

impl ControlClientConfiguration {
    /// The most bytes of one message of a live stream, until someone sets it.
    pub const LARGEST_MESSAGE: usize = 64 * 1024 * 1024;

    /// The defaults, for a client of the daemon that listens on `socket`.
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: socket.into(),
            request_timeout: Duration::from_secs(30),
            silence_limit: None,
            largest_message: Self::LARGEST_MESSAGE,
            token: None,
        }
    }
}
