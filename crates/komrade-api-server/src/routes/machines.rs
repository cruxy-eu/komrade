use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use komrade_api_spec::{AddMachineRequest, MachineSummary, PairResponse};

use crate::ops::MachinesOps;
use crate::{ServerError, ServerOps};

/// `GET /api/machines` — the trusted machines.
pub async fn list<S: ServerOps>(
    State(ops): State<Arc<S>>,
) -> Result<Json<Vec<MachineSummary>>, ServerError> {
    Ok(Json(ops.machines().list().await?))
}

/// `POST /api/pair` — hand out a pairing ticket.
///
/// Not below `/api/machines`, where it would take the place of a machine
/// called `pair`.
pub async fn pair<S: ServerOps>(
    State(ops): State<Arc<S>>,
) -> Result<Json<PairResponse>, ServerError> {
    Ok(Json(ops.machines().pair().await?))
}

/// `POST /api/machines` — pair with the machine that handed out a ticket.
pub async fn add<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Json(request): Json<AddMachineRequest>,
) -> Result<Json<MachineSummary>, ServerError> {
    Ok(Json(ops.machines().add(request).await?))
}

/// `DELETE /api/machines/{name}` — stop trusting a machine.
pub async fn remove<S: ServerOps>(
    State(ops): State<Arc<S>>,
    Path(name): Path<String>,
) -> Result<(), ServerError> {
    ops.machines().remove(name).await
}

#[cfg(test)]
mod tests {
    use crate::{TestOps, public_router, router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use komrade_api_spec::{MachineSummary, PairResponse};
    use std::sync::Arc;
    use tower::ServiceExt;

    async fn body<T: serde::de::DeserializeOwned>(response: axum::response::Response) -> T {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn the_public_api_knows_no_machines() {
        let app = public_router(Arc::new(TestOps::default()));
        let asked = [
            Request::get("/api/machines"),
            Request::post("/api/machines"),
            Request::post("/api/pair"),
            Request::delete("/api/machines/devbox"),
        ];

        for request in asked {
            let response = app
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }
        let health = app
            .oneshot(Request::get("/api/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn machines_are_listed() {
        let app = router(Arc::new(TestOps::default()));

        let response = app
            .oneshot(Request::get("/api/machines").body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let machines: Vec<MachineSummary> = body(response).await;
        assert_eq!(machines[0].name, "devbox");
    }

    #[tokio::test]
    async fn pairing_hands_out_a_ticket() {
        let app = router(Arc::new(TestOps::default()));

        let response = app
            .oneshot(Request::post("/api/pair").body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let pair: PairResponse = body(response).await;
        assert_eq!(pair.ticket, "komradeticket");
    }

    #[tokio::test]
    async fn a_machine_is_added_under_the_name_given() {
        let app = router(Arc::new(TestOps::default()));

        let response = app
            .oneshot(
                Request::post("/api/machines")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"name":"dev1","ticket":"komradeticket"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let machine: MachineSummary = body(response).await;
        assert_eq!(machine.name, "dev1");
    }

    #[tokio::test]
    async fn removing_a_machine_nobody_knows_is_not_found() {
        let app = router(Arc::new(TestOps::default()));

        let known = app
            .clone()
            .oneshot(
                Request::delete("/api/machines/devbox")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let unknown = app
            .oneshot(
                Request::delete("/api/machines/nobody")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(known.status(), StatusCode::OK);
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_machine_called_pair_can_be_removed() {
        let app = router(Arc::new(TestOps::default()));

        let response = app
            .oneshot(
                Request::delete("/api/machines/pair")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
