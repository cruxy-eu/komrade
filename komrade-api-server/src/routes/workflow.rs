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
