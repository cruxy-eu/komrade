//! The server: the route of the operations and the route of the live stream of every feature, on one listener.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use komrade_control_api::RequestError;
use serde::Serialize;
use tokio::net::UnixListener;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use crate::feature::Outcome;
use crate::plane::{Answer, Mounted};
use crate::stream::StreamContext;
use crate::{ControlPlane, RequestSizeLimit};

/// The path of the operations of a feature.
const OPERATIONS: &str = "/api/{feature}/operations";

/// The path of the live stream of a feature.
const STREAM: &str = "/api/{feature}/stream";

/// The HTTP and WebSocket server of the control plane, in front of the features of one [`ControlPlane`].
///
/// It serves `POST /api/<feature>/operations` and `GET /api/<feature>/stream` on a Unix socket,
/// as `docs/specs/architecture/control-plane.md` describes them under "Over the network".
/// It runs from [`start`](Self::start) until someone [stops](Self::stop) it.
pub struct ControlServer {
    stop_timeout: Duration,
    stopping: watch::Sender<bool>,
    serving: JoinHandle<()>,
    /// Closes once every stream has ended.
    streams: mpsc::Receiver<()>,
}

/// What every request of one server reaches.
#[derive(Clone)]
struct Shared {
    features: Arc<BTreeMap<&'static str, Arc<dyn Mounted>>>,
    request_limit: RequestSizeLimit,
    stream: StreamContext,
}

impl ControlServer {
    /// Starts serving the features of `plane` on `listener`, on the runtime that the caller runs on.
    ///
    /// Whoever binds the listener decides who may connect: the daemon's socket lets only its user in.
    pub fn start(plane: ControlPlane, listener: UnixListener) -> Self {
        let ControlPlane {
            configuration,
            features,
        } = plane;
        let (stopping, stopped) = watch::channel(false);
        let (serving_streams, streams) = mpsc::channel(1);
        let shared = Shared {
            features: Arc::new(features),
            request_limit: configuration.request_limit,
            stream: StreamContext {
                backlog: configuration.backlog,
                ping_interval: configuration.ping_interval,
                stopping: stopped.clone(),
                _serving: serving_streams,
            },
        };
        let routes = Router::new()
            .route(OPERATIONS, post(operation))
            .route(STREAM, get(stream))
            .with_state(shared);
        let mut until_stopped = stopped;
        let serving = tokio::spawn(async move {
            let serve = axum::serve(listener, routes).with_graceful_shutdown(async move {
                self::stopped(&mut until_stopped).await;
            });
            // The listener fails only when the runtime ends, and the server ends with it.
            let _ = serve.await;
        });
        Self {
            stop_timeout: configuration.stop_timeout,
            stopping,
            serving,
            streams,
        }
    }

    /// Stops the server, and waits until it has stopped.
    ///
    /// The server takes no new request, and every follower gets a close frame with `1001 Going Away`.
    /// The requests that are being answered get their answers, for as long as the
    /// [stop timeout](crate::ControlServerConfiguration::stop_timeout).
    pub async fn stop(self) {
        let Self {
            stop_timeout,
            stopping,
            mut serving,
            mut streams,
        } = self;
        stopping.send_replace(true);
        let stopped = async {
            let _ = (&mut serving).await;
            // Every stream holds a sender, and the channel closes once the last one ended.
            while streams.recv().await.is_some() {}
        };
        if tokio::time::timeout(stop_timeout, stopped).await.is_err() {
            serving.abort();
        }
    }
}

impl fmt::Debug for ControlServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ControlServer").finish_non_exhaustive()
    }
}

/// Answers one request to the operations of a feature.
async fn operation(
    State(shared): State<Shared>,
    Path(feature): Path<String>,
    body: Body,
) -> Response {
    let Some(mounted) = shared.features.get(feature.as_str()) else {
        return not_mounted(feature);
    };
    let answer = match to_bytes(body, shared.request_limit.bytes()).await {
        Ok(body) => mounted.answer(body).await,
        Err(error) => Answer::Refused(RequestError::Unreadable {
            reason: format!(
                "the body was not read, and the server takes {}: {error}",
                shared.request_limit
            ),
        }),
    };
    match answer {
        Answer::Reply(reply) => match reply.0 {
            Outcome::Answered(body) => json(StatusCode::OK, body),
            Outcome::Failed(body) => json(StatusCode::UNPROCESSABLE_ENTITY, body),
            Outcome::Unwritable => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        },
        Answer::Refused(error) => refused(&error),
    }
}

/// Opens the live stream of one follower of a feature.
async fn stream(
    State(shared): State<Shared>,
    Path(feature): Path<String>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    // A feature that is not mounted has no stream, and the request gets no upgrade.
    let Some(mounted) = shared.features.get(feature.as_str()) else {
        return not_mounted(feature);
    };
    let upgrade = match upgrade {
        Ok(upgrade) => upgrade,
        Err(rejection) => return rejection.into_response(),
    };
    let mounted = Arc::clone(mounted);
    upgrade.on_upgrade(move |socket| mounted.follow(socket, shared.stream))
}

/// The answer to a request to a feature that the server does not mount.
fn not_mounted(feature: String) -> Response {
    refused(&RequestError::NotServed {
        feature,
        operation: None,
    })
}

/// A [`RequestError`], with the status that says which one it is.
fn refused(error: &RequestError) -> Response {
    let status = match error {
        RequestError::NotServed { .. } => StatusCode::NOT_IMPLEMENTED,
        RequestError::Unreadable { .. } => StatusCode::BAD_REQUEST,
    };
    json(status, form(error))
}

fn json(status: StatusCode, body: String) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

/// The JSON form of a value that always has one.
fn form(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

/// Waits until the server stops. A server whose stop signal went away stops too.
pub(crate) async fn stopped(stopping: &mut watch::Receiver<bool>) {
    let _ = stopping.wait_for(|stopping| *stopping).await;
}
