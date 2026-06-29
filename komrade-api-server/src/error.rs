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

    /// A 404 Not Found.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    /// A 409 Conflict (request valid but the current state forbids it).
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, message)
    }

    /// A 500 Internal Server Error carrying `message`.
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }

    /// Whether this is a 5xx error (server's fault, worth logging).
    pub fn is_internal(&self) -> bool {
        self.status.is_server_error()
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
