//! The routes of the operations and of the live stream of every feature, and a server that serves them alone.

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
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::feature::Outcome;
use crate::plane::{Answer, Mounted};
use crate::stream::StreamContext;
use crate::{ControlPlane, RequestSizeLimit};

/// The path of the operations of a feature that is not mounted.
const UNMOUNTED_OPERATIONS: &str = "/api/{feature}/operations";

/// The path of the live stream of a feature that is not mounted.
const UNMOUNTED_STREAM: &str = "/api/{feature}/stream";

/// What every request of one feature reaches.
#[derive(Clone)]
struct Shared {
    mounted: Arc<dyn Mounted>,
    request_limit: RequestSizeLimit,
    stream: StreamContext,
}

impl ControlPlane {
    /// The routes of every mounted feature, for the router that serves the daemon's Unix socket, and the handle that
    /// ends their live streams.
    ///
    /// | Route | For |
    /// |---|---|
    /// | `POST /api/<feature>/operations`, `GET /api/<feature>/stream` | Each mounted feature, by its name: a static path, which wins over a path with a parameter of another router. |
    /// | `POST /api/{feature}/operations`, `GET /api/{feature}/stream` | Any other name: `501` with a `RequestError::NotServed`. |
    ///
    /// A router that already serves a path under `/api/<name>/` with a parameter in the place of `operations` or
    /// `stream`, such as `/api/sessions/{id}`, answers a request to an unmounted feature of that name itself.
    ///
    /// The router keeps serving a stream that is open until [`ControlStreams::stop`] ends it:
    /// whoever serves the router stops the streams before it waits for its connections to end.
    pub fn into_router(self) -> (Router, ControlStreams) {
        let ControlPlane {
            configuration,
            features,
        } = self;
        let (stopping, stopped) = watch::channel(false);
        let open = Arc::new(watch::Sender::new(0));
        let streams = ControlStreams {
            stopping,
            open: open.subscribe(),
        };
        let context = StreamContext {
            backlog: configuration.backlog,
            ping_interval: configuration.ping_interval,
            stopping: stopped,
            open,
        };
        let unmounted = Router::new()
            .route(UNMOUNTED_OPERATIONS, post(not_mounted))
            .route(UNMOUNTED_STREAM, get(not_mounted));
        let router = features
            .into_iter()
            .fold(unmounted, |router, (name, mounted)| {
                let shared = Shared {
                    mounted,
                    request_limit: configuration.request_limit,
                    stream: context.clone(),
                };
                let feature = Router::new()
                    .route(&format!("/api/{name}/operations"), post(operation))
                    .route(&format!("/api/{name}/stream"), get(stream))
                    .with_state(shared);
                router.merge(feature)
            });
        (router, streams)
    }
}

/// What ends the live streams of a control plane's router. Letting go of it ends them too.
pub struct ControlStreams {
    stopping: watch::Sender<bool>,
    open: watch::Receiver<usize>,
}

impl ControlStreams {
    /// Ends every live stream with `1001 Going Away`, ends every one that opens from now on the same way,
    /// and waits until none is open.
    pub async fn stop(mut self) {
        self.stopping.send_replace(true);
        let _ = self.open.wait_for(|open| *open == 0).await;
    }
}

impl fmt::Debug for ControlStreams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ControlStreams")
            .field("open", &*self.open.borrow())
            .finish_non_exhaustive()
    }
}

/// A server of the control plane alone, on a Unix socket of its own: for tests, and for a process that serves
/// nothing else. The daemon merges [`ControlPlane::into_router`] into the router of its socket instead.
pub struct ControlServer {
    stop_timeout: Duration,
    streams: ControlStreams,
    stopping: watch::Sender<bool>,
    serving: JoinHandle<()>,
}

impl ControlServer {
    /// Starts serving the features of `plane` on `listener`, on the runtime that the caller runs on.
    ///
    /// Whoever binds the listener decides who may connect: the daemon's socket lets only its user in.
    pub fn start(plane: ControlPlane, listener: UnixListener) -> Self {
        let stop_timeout = plane.configuration.stop_timeout;
        let (router, streams) = plane.into_router();
        let (stopping, mut stopped) = watch::channel(false);
        let serving = tokio::spawn(async move {
            let serve = axum::serve(listener, router).with_graceful_shutdown(async move {
                let _ = stopped.wait_for(|stopping| *stopping).await;
            });
            // The listener fails only when the runtime ends, and the server ends with it.
            let _ = serve.await;
        });
        Self {
            stop_timeout,
            streams,
            stopping,
            serving,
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
            streams,
            stopping,
            mut serving,
        } = self;
        let stopped = async {
            streams.stop().await;
            stopping.send_replace(true);
            let _ = (&mut serving).await;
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

/// Answers one request to the operations of a mounted feature.
async fn operation(State(shared): State<Shared>, body: Body) -> Response {
    let answer = match to_bytes(body, shared.request_limit.bytes()).await {
        Ok(body) => shared.mounted.answer(body).await,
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
            // The plane answers an unavailable feature with a refusal before it gets here.
            Outcome::Unavailable => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
        Answer::Refused(error) => refused(&error),
    }
}

/// Opens the live stream of one follower of a mounted feature.
async fn stream(
    State(shared): State<Shared>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let upgrade = match upgrade {
        Ok(upgrade) => upgrade,
        Err(rejection) => return rejection.into_response(),
    };
    let Shared {
        mounted, stream, ..
    } = shared;
    upgrade.on_upgrade(move |socket| mounted.follow(socket, stream))
}

/// The answer to a request to a feature that is not mounted. A stream gets no upgrade.
async fn not_mounted(Path(feature): Path<String>) -> Response {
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
        RequestError::Unavailable { .. } => StatusCode::SERVICE_UNAVAILABLE,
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
