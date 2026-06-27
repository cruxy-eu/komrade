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
    /// A 500 Internal Server Error carrying `message`.
    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: message.into(),
        }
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
