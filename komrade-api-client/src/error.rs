/// Error contract every endpoint's error type implements.
///
/// The shared request helper ([`ApiClient::get`](crate::ApiClient)) is generic
/// over this trait, so each endpoint reports its own specific error type while
/// the transport/decoding plumbing stays in one place.
pub trait ApiError {
    /// Build from a transport- or decoding-level reqwest failure.
    fn from_request(error: reqwest::Error) -> Self;

    /// Build from a non-success API response carrying a status and message.
    fn from_response(status: u16, message: String) -> Self;
}
