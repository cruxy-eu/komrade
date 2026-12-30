//! Why a request got neither the answer nor the error of its operation.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Why the control plane answered a request with neither the answer nor the error of its operation.
///
/// It is the same for every feature and every operation.
///
/// | Variant | Status |
/// |---|---|
/// | [`NotServed`](Self::NotServed) | `501 Not Implemented` |
/// | [`Unreadable`](Self::Unreadable) | `400 Bad Request` |
/// | [`NotProven`](Self::NotProven) | `401 Unauthorized` |
/// | [`NotAllowed`](Self::NotAllowed) | `403 Forbidden` |
/// | [`Unavailable`](Self::Unavailable), [`NotChecked`](Self::NotChecked) | `503 Service Unavailable` |
///
/// With `serde`, it is a map with an `error` key that names the variant:
/// `{ "error": "not-served", "feature": "review", "operation": "merge" }`.
///
/// ```
/// use komrade_control_api::RequestError;
///
/// let error = RequestError::NotServed { feature: "review".to_owned(), operation: None, subject: None };
/// assert_eq!(error.to_string(), "the daemon does not serve the feature `review`");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
pub enum RequestError {
    /// The daemon does not mount the feature, and `operation` and `subject` are `None`,
    /// or the feature does not serve the operation that `operation` names,
    /// or it serves no stream for the kind of [subject](crate::Subject) that `subject` names.
    NotServed {
        feature: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        operation: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subject: Option<String>,
    },
    /// The body is too large, or it is no operation that the feature knows the shape of.
    /// `reason` says what was wrong with it.
    Unreadable { reason: String },
    /// The request came with a proof of who asks that does not hold, so it reached no feature. `reason` says why, and
    /// never repeats the proof.
    NotProven { reason: String },
    /// The request came with a proof of who asks, and whether that holds cannot be found out now, so it reached no feature.
    /// It says nothing against the proof. `reason` never repeats it.
    NotChecked { reason: String },
    /// It is known who asks, and the live state of the feature is not for them, so the stream did not open.
    NotAllowed { feature: String },
    /// The feature is mounted, and is not running: it took the request and cannot answer it.
    /// The operation may not have been done.
    Unavailable { feature: String },
}

/// Writes what was not served, or why the request was not read.
impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RequestError::NotServed {
                feature,
                operation: Some(operation),
                ..
            } => write!(
                f,
                "the feature `{feature}` does not serve the operation `{operation}`"
            ),
            RequestError::NotServed {
                feature,
                operation: None,
                subject: Some(subject),
            } => write!(
                f,
                "the feature `{feature}` serves no stream of a subject of the kind `{subject}`"
            ),
            RequestError::NotServed {
                feature,
                operation: None,
                subject: None,
            } => write!(f, "the daemon does not serve the feature `{feature}`"),
            RequestError::Unreadable { reason } => write!(f, "the request was not read: {reason}"),
            RequestError::NotProven { reason } => {
                write!(f, "the daemon does not know who asks: {reason}")
            }
            RequestError::NotChecked { reason } => {
                write!(f, "the daemon cannot find out who asks: {reason}")
            }
            RequestError::NotAllowed { feature } => {
                write!(f, "the live state of `{feature}` is not for who asks")
            }
            RequestError::Unavailable { feature } => {
                write!(f, "the feature `{feature}` is not running")
            }
        }
    }
}
