//! Why a feature or a kind of subject was not mounted, why one gave no snapshot, and why a value of the
//! configuration is not one.

/// Why a feature was not [mounted](crate::ControlPlane::mount).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MountError {
    /// Another feature of that name is mounted already.
    #[error("a feature named `{feature}` is mounted already")]
    Taken { feature: &'static str },
    /// The name is no segment of a path: it holds more than lowercase letters, digits and `-`, or nothing.
    #[error("a feature name is lowercase letters, digits and `-`, and not `{feature}`")]
    Malformed { feature: &'static str },
}

/// Why a kind of subject was not [mounted](crate::ControlPlane::mount_subject).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MountSubjectError {
    /// That kind of subject of that feature is mounted already.
    #[error("the subjects of the kind `{kind}` of the feature `{feature}` are mounted already")]
    Taken {
        feature: &'static str,
        kind: &'static str,
    },
    /// The name of the feature or the kind is no segment of a path:
    /// it holds more than lowercase letters, digits and `-`, or nothing.
    #[error(
        "the name of a feature and a kind of subject are lowercase letters, digits and `-`, and not `{feature}` and `{kind}`"
    )]
    Malformed {
        feature: &'static str,
        kind: &'static str,
    },
}

/// Why a feature gave no [snapshot](crate::SubjectServer::snapshot) of the live state of one subject.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubjectSnapshotError {
    /// The feature does not know the subject.
    /// The server ends the stream with a close frame that says so.
    #[error("the feature does not know the subject")]
    NotKnown,
    /// The feature knows the subject, and cannot say what its state is now.
    /// The server ends the stream with `1011 Internal Error`, and logs what caused it.
    #[error("the feature cannot give a snapshot of the live state of the subject")]
    Unavailable,
}

/// Why a feature did not [attach](crate::ByteSubjectServer::attach) a follower to the bytes of one subject.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AttachError<E> {
    /// The feature does not know the subject.
    /// The server ends the stream with a close frame that says so.
    #[error("the feature does not know the subject")]
    UnknownSubject,
    /// The feature knows the subject, which has no bytes any more.
    /// The follower gets `end`, as it does when that happens while it is attached.
    #[error("the subject has no bytes any more")]
    Ended { end: E },
    /// The attach failed, and `reason` says why.
    /// The server ends the stream with `1011 Internal Error`, and logs the reason.
    #[error("the feature cannot attach to the subject: {reason}")]
    Unavailable { reason: String },
}

/// Why a feature gave no [snapshot](crate::FeatureServer::snapshot) of its live state.
///
/// The server ends the stream with `1011 Internal Error`, and logs what caused it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SnapshotError {
    /// The feature cannot say what its state is now.
    #[error("the feature cannot give a snapshot of its live state")]
    Unavailable,
}

/// Why a number of changes is no [`StreamBacklog`](crate::StreamBacklog).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StreamBacklogError {
    /// A backlog of no change would keep nothing for a follower.
    #[error("a stream backlog holds at least one change")]
    Zero,
}

/// Why a number of bytes is no [`RequestSizeLimit`](crate::RequestSizeLimit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RequestSizeLimitError {
    /// A limit of zero bytes would read no request.
    #[error("a request size limit is at least one byte")]
    Zero,
}

/// Why a time span is no [`PingInterval`](crate::PingInterval).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PingIntervalError {
    /// The server cannot ping all the time.
    #[error("a ping interval is longer than no time at all")]
    Zero,
}
