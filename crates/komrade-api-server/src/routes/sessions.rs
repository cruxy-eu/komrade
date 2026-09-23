use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use komrade_api_spec::SessionSummary;
use serde::Deserialize;

use crate::ops::SessionsOps;
use crate::{ServerError, ServerOps};

#[derive(Debug, Default, Deserialize)]
pub struct RemoveQuery {
    #[serde(default)]
    pub force: bool,
}

/// `GET /api/sessions` — list all sessions.
pub async fn list<S: ServerOps>(
    State(ops): State<Arc<S>>,
) -> Result<Json<Vec<SessionSummary>>, ServerError> {
    let sessions = ops.sessions().list().await?;
    Ok(Json(sessions))
}

/// `POST /api/sessions/{id}/open` — open the session in the user's terminal.
pub async fn open<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Path(id): Path<String>,
) -> Result<(), ServerError> {
    ops.sessions().open(id).await
}

/// `DELETE /api/sessions/{id}?force=` — remove the session.
pub async fn remove<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Path(id): Path<String>,
    Query(query): Query<RemoveQuery>,
) -> Result<(), ServerError> {
    ops.sessions().remove(id, query.force).await
}

#[cfg(test)]
mod tests {
    use crate::{TestOps, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use komrade_api_spec::SessionSummary;
    use std::sync::Arc;
    use tower::ServiceExt;

    #[tokio::test]
    async fn sessions_returns_json_list() {
        let app = router(Arc::new(TestOps::default()));
        let resp = app
            .oneshot(Request::get("/api/sessions").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let sessions: Vec<SessionSummary> = serde_json::from_slice(&body).unwrap();
        assert!(sessions.is_empty());
    }
}
