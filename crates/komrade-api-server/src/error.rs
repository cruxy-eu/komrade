use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use komrade_api_spec::ErrorResponse;

/// An error produced while serving an API request.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct ServerError {
    status: StatusCode,
    message: String,
}

impl ServerError {
    /// An error with an explicit status and message.
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    /// A 500 Internal Server Error carrying `message`.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

impl IntoResponse for ServerError {
    fn into_response(self) -> Response {
        let body = ErrorResponse {
            error: self
                .status
                .canonical_reason()
                .unwrap_or("error")
                .to_string(),
            message: self.message,
        };
        (self.status, Json(body)).into_response()
    }
}
