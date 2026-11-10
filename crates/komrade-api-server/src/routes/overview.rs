use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use komrade_api_spec::Overview;

use crate::ops::OverviewOps;
use crate::{ServerError, ServerOps};

/// `GET /api/overview` — the machine's sessions and workspace worktrees.
pub async fn get<S: ServerOps>(State(ops): State<Arc<S>>) -> Result<Json<Overview>, ServerError> {
    let overview = ops.overview().get().await?;
    Ok(Json(overview))
}

#[cfg(test)]
mod tests {
    use crate::{TestOps, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use komrade_api_spec::Overview;
    use std::sync::Arc;
    use tower::ServiceExt;

    #[tokio::test]
    async fn overview_returns_sessions_and_worktrees() {
        let app = router(Arc::new(TestOps::default()));
        let resp = app
            .oneshot(Request::get("/api/overview").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let overview: Overview = serde_json::from_slice(&body).unwrap();
        assert!(overview.sessions.is_empty());
        assert!(overview.worktrees.is_empty());
    }
}
