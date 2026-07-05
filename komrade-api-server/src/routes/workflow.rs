use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use komrade_api_spec::WorkflowView;

use crate::ops::WorkflowOps;
use crate::{ServerError, ServerOps};

/// `GET /api/workflow` — get the workflow.
pub async fn get<S: ServerOps>(
    State(ops): State<Arc<S>>,
) -> Result<Json<WorkflowView>, ServerError> {
    let workflow = ops.workflow().get().await?;
    Ok(Json(workflow))
}

#[cfg(test)]
mod tests {
    use crate::{TestOps, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use komrade_api_spec::WorkflowView;
    use std::sync::Arc;
    use tower::ServiceExt;

    #[tokio::test]
    async fn workflow_returns_json_view() {
        let app = router(Arc::new(TestOps::default()));
        let resp = app
            .oneshot(Request::get("/api/workflow").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let workflow: WorkflowView = serde_json::from_slice(&body).unwrap();
        assert!(workflow.phases.is_empty());
    }
}
