use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::State;
use axum::response::Sse;
use axum::response::sse::{Event, KeepAlive};
use futures::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use crate::ServerOps;

/// `GET /api/events` — stream real-time `komrade_api_spec::Event`s over SSE.
pub async fn events<S: ServerOps>(
    State(ops): State<Arc<S>>,
) -> Sse<impl futures::Stream<Item = Result<Event, Infallible>>> {
    let stream = BroadcastStream::new(ops.subscribe()).filter_map(|result| async move {
        // Drop lagged/errored frames; serialize each event as JSON data.
        let event = result.ok()?;
        let data = serde_json::to_string(&event).ok()?;
        Some(Ok(Event::default().data(data)))
    });

    Sse::new(stream).keep_alive(KeepAlive::default())
}
