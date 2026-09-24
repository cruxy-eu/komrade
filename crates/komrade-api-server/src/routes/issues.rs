use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use komrade_api_spec::{
    CreateIssueRequest, DeleteIssueOptions, IssueNumber, IssueSummary, ListIssuesResponse,
    MoveIssueRequest, StartIssueRequest,
};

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

/// `POST /api/issues/start` — start work: an enabled issue in the entry phase.
pub async fn start<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Json(request): Json<StartIssueRequest>,
) -> Result<(StatusCode, Json<IssueSummary>), ServerError> {
    let issue = ops.issues().start(request).await?;
    Ok((StatusCode::CREATED, Json(issue)))
}

/// `POST /api/issues/{number}/move` — move an issue into another phase.
pub async fn move_to<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Path(number): Path<u64>,
    Json(request): Json<MoveIssueRequest>,
) -> Result<StatusCode, ServerError> {
    ops.issues()
        .move_to(IssueNumber::from(number), request.phase)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/issues/{number}/enable` — enable an issue in its phase.
pub async fn enable<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Path(number): Path<u64>,
) -> Result<StatusCode, ServerError> {
    ops.issues()
        .set_enabled(IssueNumber::from(number), true)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/issues/{number}/disable` — disable an issue in its phase.
pub async fn disable<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Path(number): Path<u64>,
) -> Result<StatusCode, ServerError> {
    ops.issues()
        .set_enabled(IssueNumber::from(number), false)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/issues/{number}?remove_worktree=…` — delete an issue.
pub async fn delete<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Path(number): Path<u64>,
    Query(options): Query<DeleteIssueOptions>,
) -> Result<StatusCode, ServerError> {
    ops.issues()
        .delete(IssueNumber::from(number), options)
        .await?;
    Ok(StatusCode::NO_CONTENT)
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

    #[tokio::test]
    async fn start_returns_created() {
        let app = router(Arc::new(TestOps::default()));
        let resp = app
            .oneshot(
                Request::post("/api/issues/start")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"title":"fix the login bug"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let issue: IssueSummary = serde_json::from_slice(&bytes).unwrap();
        assert!(issue.enabled);
    }

    #[tokio::test]
    async fn lifecycle_routes_return_no_content() {
        let requests = [
            Request::post("/api/issues/1/move")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"phase":"coding"}"#))
                .unwrap(),
            Request::post("/api/issues/1/enable")
                .body(Body::empty())
                .unwrap(),
            Request::post("/api/issues/1/disable")
                .body(Body::empty())
                .unwrap(),
            Request::delete("/api/issues/1")
                .body(Body::empty())
                .unwrap(),
            Request::delete("/api/issues/1?remove_worktree=true")
                .body(Body::empty())
                .unwrap(),
        ];
        for request in requests {
            let app = router(Arc::new(TestOps::default()));
            let path = request.uri().path().to_string();
            let resp = app.oneshot(request).await.unwrap();
            assert_eq!(resp.status(), StatusCode::NO_CONTENT, "{path}");
        }
    }
}
