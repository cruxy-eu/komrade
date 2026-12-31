//! Why an operation got no answer of its own, and why a live stream did not open or ended:
//! the one of a feature, and the one of a subject.

/// Why a [`ControlClient`](crate::ControlClient) was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ControlClientError {
    /// The client of HTTP could not be made on this system.
    #[error("the client of the control plane could not be made")]
    Unavailable,
}

/// Why an operation got no answer of its own: neither its answer nor its error.
///
/// An operation that the daemon answered returns its own error instead, as itself, so a caller decides on it:
/// see [`ControlClient::send`](crate::ControlClient::send). A failure of the transport is never a refusal.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    /// No daemon listens, so nothing was asked.
    #[error("the daemon is unreachable")]
    Unreachable,
    /// No answer came: the connection broke,
    /// or the [request timeout](crate::ControlClientConfiguration::request_timeout) passed.
    /// The daemon may have done the operation, or do it still.
    #[error(
        "the daemon gave no answer, and may have done the operation `{operation}` of `{feature}`"
    )]
    Unanswered {
        feature: &'static str,
        operation: &'static str,
    },
    /// The daemon does not serve the operation yet: it does not mount the feature, or the feature does not know the
    /// operation. The daemon is older than the client.
    #[error("the daemon does not serve the operation `{operation}` of `{feature}` yet")]
    NotServed {
        feature: &'static str,
        operation: &'static str,
    },
    /// The daemon could not read the request, and did nothing. `reason` is what it said.
    #[error("the daemon did not read the request: {reason}")]
    NotRead { reason: String },
    /// The [token](crate::ControlClientConfiguration::token) of the client does not hold, so nothing was done. `reason` is
    /// what the daemon said.
    #[error("the daemon does not know who asks: {reason}")]
    NotProven { reason: String },
    /// The daemon answered what the client cannot read: no answer of the operation.
    #[error("the daemon answered what the client cannot read")]
    Unreadable,
    /// The daemon mounts the feature, and the feature is not running, so the operation may not have been done. Or the
    /// daemon cannot find out now whether the [token](crate::ControlClientConfiguration::token) of the client holds, so
    /// nothing was done: that is no [`NotProven`](Self::NotProven).
    #[error("the feature `{feature}` of the daemon is not running")]
    Unavailable { feature: &'static str },
}

/// Why the live stream of a feature did not open, or why it ended.
///
/// A stream that ended does not reconnect: a caller [follows](crate::ControlClient::follow) the feature again,
/// and the new stream starts with a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StreamError {
    /// No daemon listens.
    #[error("the live stream is unreachable")]
    Unreachable,
    /// The stream did not open within the [request timeout](crate::ControlClientConfiguration::request_timeout),
    /// a [snapshot](crate::ControlClient::snapshot) did not come within it, the stream broke without a close frame,
    /// or it brought nothing for the [silence limit](crate::ControlClientConfiguration::silence_limit).
    #[error("the daemon did not answer on the live stream")]
    Unanswered,
    /// The daemon does not mount the feature. The daemon is older than the client.
    #[error("the daemon does not serve the feature `{feature}`")]
    NotServed { feature: &'static str },
    /// The [token](crate::ControlClientConfiguration::token) of the client does not hold.
    #[error("the daemon does not know who asks")]
    NotProven,
    /// The live state is not for whoever the client asks as.
    #[error("the live stream is not for who asks")]
    NotAllowed,
    /// The daemon stops.
    #[error("the daemon stopped")]
    Stopped,
    /// The daemon ended the stream for another reason, which `reason` says: the feature could not give a snapshot.
    #[error("the daemon closed the live stream: {reason}")]
    Closed { reason: String },
    /// The daemon sent a message above the [limit](crate::ControlClientConfiguration::largest_message) of the client.
    #[error("the live stream sent a message that is too large")]
    TooLarge,
    /// The daemon sent a message that the client cannot read: the daemon is of another version than the client.
    #[error(
        "the live stream sent what the client cannot read, so the daemon is of another version"
    )]
    Unreadable,
}

/// Why the client sent nothing to a subject whose bytes it follows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WriteError {
    /// The stream is over. Its [reader](crate::ByteReader::next) says why.
    #[error("the stream of the subject is over")]
    Over,
}

/// Why the stream of a subject did not open, or why it ended: the one of its live state, or the one of its bytes.
///
/// A stream that ended does not reconnect: a caller [follows](crate::ControlClient::follow_subject) the subject
/// again, and the new stream starts with a snapshot. The bytes of a subject start with what a new attach gives.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubjectStreamError {
    /// The stream did not open within the [request timeout](crate::ControlClientConfiguration::request_timeout),
    /// it broke without a close frame, or it brought nothing for the
    /// [silence limit](crate::ControlClientConfiguration::silence_limit).
    #[error("the stream of the subject is unreachable")]
    Unreachable,
    /// The daemon serves no stream for that kind of subject: it does not mount the feature, or the feature does not
    /// serve the kind. The daemon is older than the client.
    #[error(
        "the daemon serves no stream of a subject of the kind `{kind}` of the feature `{feature}`"
    )]
    NotServed {
        feature: &'static str,
        kind: &'static str,
    },
    /// The [token](crate::ControlClientConfiguration::token) of the client does not hold.
    #[error("the daemon does not know who asks")]
    NotProven,
    /// The subject is not for whoever the client asks as.
    #[error("the stream of the subject is not for who asks")]
    NotAllowed,
    /// The feature does not know the subject that the stream was opened for.
    /// The stream opened, and ended before its snapshot.
    #[error("the feature does not know the subject")]
    NotKnown,
    /// The daemon stops.
    #[error("the daemon stopped")]
    Stopped,
    /// The daemon ended the stream for another reason, which `reason` says: the feature could not give a snapshot,
    /// or could not attach to the subject.
    #[error("the daemon closed the stream of the subject: {reason}")]
    Closed { reason: String },
    /// The daemon sent a message above the [limit](crate::ControlClientConfiguration::largest_message) of the client.
    #[error("the stream of the subject sent a message that is too large")]
    TooLarge,
    /// The daemon could not read the name of the subject or what the client sent, or it sent a message that the client cannot read:
    /// the daemon is of another version than the client.
    #[error("the daemon and the client do not read each other, so they are of different versions")]
    Unreadable,
}
