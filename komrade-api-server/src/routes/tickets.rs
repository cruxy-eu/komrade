use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use komrade_api_spec::ListTicketsResponse;

use crate::ops::TicketsOps;
use crate::{ServerError, ServerOps};

/// `GET /api/tickets` — list all tickets.
pub async fn list<S: ServerOps>(
    State(ops): State<Arc<S>>,
) -> Result<Json<ListTicketsResponse>, ServerError> {
    let tickets = ops.tickets().list().await?;
    Ok(Json(ListTicketsResponse { tickets }))
}

#[cfg(test)]
mod tests {
    use crate::{TestOps, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use komrade_api_spec::ListTicketsResponse;
    use std::sync::Arc;
    use tower::ServiceExt;

    #[tokio::test]
    async fn tickets_returns_wrapped_list() {
        let app = router(Arc::new(TestOps::default()));
        let resp = app
            .oneshot(Request::get("/api/tickets").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let response: ListTicketsResponse = serde_json::from_slice(&body).unwrap();
        assert!(response.tickets.is_empty());
    }
}
