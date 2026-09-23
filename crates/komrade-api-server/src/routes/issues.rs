use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use komrade_api_spec::{CreateIssueRequest, IssueSummary, ListIssuesResponse};

use crate::ops::IssuesOps;
use crate::{ServerError, ServerOps};

/// `GET /api/issues` — list all issues.
pub async fn list<S: ServerOps>(
    State(ops): State<Arc<S>>,
) -> Result<Json<ListIssuesResponse>, ServerError> {
    let issues = ops.issues().list().await?;
    Ok(Json(ListIssuesResponse { issues }))
}

/// `POST /api/issues` — create an issue.
pub async fn create<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Json(request): Json<CreateIssueRequest>,
) -> Result<(StatusCode, Json<IssueSummary>), ServerError> {
    let issue = ops.issues().create(request).await?;
    Ok((StatusCode::CREATED, Json(issue)))
}

#[cfg(test)]
mod tests {
    use crate::{TestOps, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use komrade_api_spec::{IssueSummary, ListIssuesResponse};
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

    #[tokio::test]
    async fn create_issue_returns_created() {
        use komrade_api_spec::IssueSummary;
        let app = router(Arc::new(TestOps::default()));
        let body = serde_json::json!({ "title": "T", "description": "D" }).to_string();
        let resp = app
            .oneshot(
                Request::post("/api/issues")
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let issue: IssueSummary = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(issue.title.as_str(), "T");
    }
}
