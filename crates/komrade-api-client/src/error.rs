/// Endpoint-specific API error.
///
/// Implemented by each endpoint's error type so the shared request helper can
/// map a non-success response into that endpoint's own variants. Endpoints with
/// no specific errors of their own use an uninhabited type (see
/// [`crate::SessionsError`]); their `from_response` simply never yields a value.
pub trait ApiError: Sized {
    /// Map a non-success response to an endpoint-specific error, or return
    /// `None` to surface it as a generic [`RequestError::Http`].
    fn from_response(status: u16, message: &str) -> Option<Self>;
}

/// Everything a request can fail with.
///
/// The generic variants ([`Transport`](RequestError::Transport),
/// [`Http`](RequestError::Http)) are common to every endpoint and live here
/// once; [`Endpoint`](RequestError::Endpoint) carries the endpoint-specific
/// error `E`.
#[derive(Debug, thiserror::Error)]
pub enum RequestError<E> {
    /// Transport or response-decoding failure (timeout, connection refused,
    /// malformed body).
    #[error(transparent)]
    Transport(#[from] reqwest::Error),

    /// A non-success response the endpoint did not claim as its own.
    #[error("API error (HTTP {status}): {message}")]
    Http { status: u16, message: String },

    /// An endpoint-specific error.
    #[error(transparent)]
    Endpoint(E),
}

/// Build from a non-success response's `(status, message)`: the endpoint claims
/// it via [`ApiError::from_response`], else it falls back to [`RequestError::Http`].
impl<E: ApiError> From<(u16, String)> for RequestError<E> {
    fn from((status, message): (u16, String)) -> Self {
        match E::from_response(status, &message) {
            Some(e) => RequestError::Endpoint(e),
            None => RequestError::Http { status, message },
        }
    }
}
