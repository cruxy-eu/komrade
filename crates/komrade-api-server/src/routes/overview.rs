use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use komrade_api_spec::{Overview, RefreshOverviewRequest};

use crate::ops::OverviewOps;
use crate::{ServerError, ServerOps};

/// `GET /api/overview` — the machine's sessions and workspace worktrees.
pub async fn get<S: ServerOps>(State(ops): State<Arc<S>>) -> Result<Json<Overview>, ServerError> {
    let overview = ops.overview().get().await?;
    Ok(Json(overview))
}

/// `POST /api/overview/refresh` — look at the machine now; returns the
/// overview after that.
pub async fn refresh<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Json(request): Json<RefreshOverviewRequest>,
) -> Result<Json<Overview>, ServerError> {
    let overview = ops.overview().refresh(request).await?;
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
        assert!(overview.projects.is_empty());
        assert!(overview.ungrouped.is_empty());
    }

    #[tokio::test]
    async fn refresh_returns_the_overview() {
        let app = router(Arc::new(TestOps::default()));
        let resp = app
            .oneshot(
                Request::post("/api/overview/refresh")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"worktrees":["/work/app"]}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let overview: Overview = serde_json::from_slice(&body).unwrap();
        assert!(overview.projects.is_empty());
    }
}
