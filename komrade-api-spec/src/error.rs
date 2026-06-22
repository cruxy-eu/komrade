use serde::{Deserialize, Serialize};

/// Standard error envelope returned by the API for non-success responses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_response_roundtrip() {
        let resp = ErrorResponse {
            error: "not_found".to_string(),
            message: "Resource not found".to_string(),
        };
        let json = serde_json::to_string(&resp).unwrap();
        let back: ErrorResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(back, resp);
    }
}
