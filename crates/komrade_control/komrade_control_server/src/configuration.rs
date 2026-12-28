//! What a control server is configured with.
//!
//! A property is a public field, and its type only holds values that the property allows.

use std::fmt;
use std::time::Duration;

use crate::error::{PingIntervalError, RequestSizeLimitError, StreamBacklogError};

/// What a [`ControlServer`](crate::ControlServer) is configured with.
///
/// ```
/// use komrade_control_server::{ControlServerConfiguration, StreamBacklog, StreamBacklogError};
///
/// let mut configuration = ControlServerConfiguration::default();
/// assert_eq!(configuration.backlog, StreamBacklog::DEFAULT);
///
/// configuration.backlog = StreamBacklog::new(64)?;
/// # Ok::<(), StreamBacklogError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlServerConfiguration {
    /// `control.backlog`. Default: 256 changes.
    ///
    /// How many changes the server keeps for a follower that falls behind.
    /// A follower that falls further behind gets a resync instead of the changes it missed.
    pub backlog: StreamBacklog,
    /// Default: 1 MiB.
    ///
    /// The largest body of a request that the server reads.
    /// A larger one gets a `400` with a [`RequestError::Unreadable`](komrade_control_api::RequestError::Unreadable).
    pub request_limit: RequestSizeLimit,
    /// Default: 15 seconds.
    ///
    /// How often the server pings every follower, to learn whether it is still there.
    /// A follower that answered no ping since the one before, or that takes no message for as long, has gone silent:
    /// the server ends its stream, and it no longer counts.
    /// A follower of bytes that was told why its stream ended has as long to close the connection.
    pub ping_interval: PingInterval,
    /// Default: 15 seconds.
    ///
    /// How long a new follower of the bytes of a subject may take to say its view,
    /// and how long the feature may take after that to [attach](crate::ByteSubjectServer::attach) it.
    /// Nothing is read from the follower while it is attached, so this is also how long an attach that hangs can
    /// outlive a follower that went away.
    pub attach_timeout: Duration,
    /// Default: 5 seconds.
    ///
    /// How long [`stop`](crate::ControlServer::stop) waits for the requests that are being answered.
    pub stop_timeout: Duration,
}

impl Default for ControlServerConfiguration {
    fn default() -> Self {
        Self {
            backlog: StreamBacklog::DEFAULT,
            request_limit: RequestSizeLimit::DEFAULT,
            ping_interval: PingInterval::DEFAULT,
            attach_timeout: Duration::from_secs(15),
            stop_timeout: Duration::from_secs(5),
        }
    }
}

/// How many changes a control server keeps for a follower that falls behind: at least one.
///
/// ```
/// use komrade_control_server::{StreamBacklog, StreamBacklogError};
///
/// let backlog = StreamBacklog::new(64)?;
/// assert_eq!(backlog.changes(), 64);
/// assert_eq!(backlog.to_string(), "64 changes");
/// assert_eq!(StreamBacklog::new(0), Err(StreamBacklogError::Zero));
/// # Ok::<(), StreamBacklogError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StreamBacklog(usize);

impl StreamBacklog {
    /// The default backlog: 256 changes.
    pub const DEFAULT: Self = Self(256);

    /// # Errors
    ///
    /// [`StreamBacklogError::Zero`] when `changes` is zero: no change would be kept.
    pub const fn new(changes: usize) -> Result<Self, StreamBacklogError> {
        if changes == 0 {
            return Err(StreamBacklogError::Zero);
        }
        Ok(Self(changes))
    }

    pub const fn changes(self) -> usize {
        self.0
    }
}

/// Writes the number of changes: `256 changes`.
impl fmt::Display for StreamBacklog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} changes", self.0)
    }
}

/// The largest body of a request that a control server reads, in bytes: at least one.
///
/// ```
/// use komrade_control_server::{RequestSizeLimit, RequestSizeLimitError};
///
/// let limit = RequestSizeLimit::new(65_536)?;
/// assert_eq!(limit.bytes(), 65_536);
/// assert_eq!(limit.to_string(), "65536 bytes");
/// assert_eq!(RequestSizeLimit::new(0), Err(RequestSizeLimitError::Zero));
/// # Ok::<(), RequestSizeLimitError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestSizeLimit(usize);

impl RequestSizeLimit {
    /// The default limit: 1 MiB.
    pub const DEFAULT: Self = Self(1 << 20);

    /// # Errors
    ///
    /// [`RequestSizeLimitError::Zero`] when `bytes` is zero: no request would be read.
    pub const fn new(bytes: usize) -> Result<Self, RequestSizeLimitError> {
        if bytes == 0 {
            return Err(RequestSizeLimitError::Zero);
        }
        Ok(Self(bytes))
    }

    pub const fn bytes(self) -> usize {
        self.0
    }
}

/// Writes the number of bytes: `1048576 bytes`.
impl fmt::Display for RequestSizeLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

/// How often a control server pings every follower: longer than no time at all.
///
/// ```
/// use std::time::Duration;
///
/// use komrade_control_server::{PingInterval, PingIntervalError};
///
/// let interval = PingInterval::new(Duration::from_secs(5))?;
/// assert_eq!(interval.span(), Duration::from_secs(5));
/// assert_eq!(PingInterval::new(Duration::ZERO), Err(PingIntervalError::Zero));
/// # Ok::<(), PingIntervalError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PingInterval(Duration);

impl PingInterval {
    /// The default interval: 15 seconds, so a follower that went away without a word is gone within half a minute.
    pub const DEFAULT: Self = Self(Duration::from_secs(15));

    /// # Errors
    ///
    /// [`PingIntervalError::Zero`] when `span` is no time at all.
    pub const fn new(span: Duration) -> Result<Self, PingIntervalError> {
        if span.is_zero() {
            return Err(PingIntervalError::Zero);
        }
        Ok(Self(span))
    }

    pub const fn span(self) -> Duration {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_valid_values() {
        assert_eq!(
            StreamBacklog::new(StreamBacklog::DEFAULT.changes()),
            Ok(StreamBacklog::DEFAULT)
        );
        assert_eq!(
            RequestSizeLimit::new(RequestSizeLimit::DEFAULT.bytes()),
            Ok(RequestSizeLimit::DEFAULT)
        );
        assert_eq!(
            PingInterval::new(PingInterval::DEFAULT.span()),
            Ok(PingInterval::DEFAULT)
        );
    }
}
