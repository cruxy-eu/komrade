#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("API error (HTTP {status}): {message}")]
    Api { status: u16, message: String },

    #[error(transparent)]
    Request(#[from] reqwest::Error),
}
