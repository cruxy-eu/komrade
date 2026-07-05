use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use komrade_api_spec::ListIssuesResponse;

use crate::ops::IssuesOps;
use crate::{ServerError, ServerOps};

/// `GET /api/issues` — list all issues.
pub async fn list<S: ServerOps>(
    State(ops): State<Arc<S>>,
) -> Result<Json<ListIssuesResponse>, ServerError> {
    let issues = ops.issues().list().await?;
    Ok(Json(ListIssuesResponse { issues }))
}

#[cfg(test)]
mod tests {
    use crate::{TestOps, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use komrade_api_spec::ListIssuesResponse;
    use std::sync::Arc;
    use tower::ServiceExt;

    #[tokio::test]
    async fn issues_returns_wrapped_list() {
        let app = router(Arc::new(TestOps::default()));
        let resp = app
            .oneshot(Request::get("/api/issues").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let response: ListIssuesResponse = serde_json::from_slice(&body).unwrap();
        assert!(response.issues.is_empty());
    }
}
