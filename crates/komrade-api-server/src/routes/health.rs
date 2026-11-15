use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use komrade_api_spec::{HealthResponse, PollingRequest};

use crate::ServerOps;

/// `GET /api/health`: that the daemon answers, and whether it is active.
/// Asking does not count as activity.
pub async fn health<S: ServerOps>(State(ops): State<Arc<S>>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        activity: ops.activity(),
        github_polling: ops.github_polling(),
    })
}

/// `POST /api/polling`: start or stop polling, or change whether GitHub is
/// polled. Returns the daemon's health after that.
pub async fn set_polling<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Json(request): Json<PollingRequest>,
) -> Json<HealthResponse> {
    ops.set_polling(request);
    health(State(ops)).await
}

#[cfg(test)]
mod tests {
    use crate::{TestOps, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use komrade_api_spec::{DaemonActivity, HealthResponse};
    use std::sync::Arc;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_returns_ok() {
        let app = router(Arc::new(TestOps::default()));
        let resp = app
            .oneshot(Request::get("/api/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let health: HealthResponse = serde_json::from_slice(&body).unwrap();
        assert_eq!(health.status, "ok");
        assert_eq!(health.activity, DaemonActivity::Active);
        assert!(health.github_polling);
    }

    #[tokio::test]
    async fn setting_the_polling_returns_the_health() {
        let app = router(Arc::new(TestOps::default()));
        let resp = app
            .oneshot(
                Request::post("/api/polling")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"github":false}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let health: HealthResponse = serde_json::from_slice(&body).unwrap();
        assert!(!health.github_polling);
    }
}
