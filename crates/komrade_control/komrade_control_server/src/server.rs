//! The routes of the operations and of the live streams of every feature, and a server that serves them alone.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::{ConnectInfo, Path, RawQuery, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Router, middleware};
use komrade_control_api::{Actor, BYTES_PER_FRAME, RequestError};
use serde::Serialize;
use tokio::net::UnixListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::feature::{MeIs, Outcome, WhenStopped};
use crate::plane::{Answer, Mounted, MountedKind};
use crate::proof::{self, AnyProofs, Peer};
use crate::stream::StreamContext;
use crate::{ControlPlane, RequestSizeLimit};

/// The path of the operations of a feature that is not mounted.
const UNMOUNTED_OPERATIONS: &str = "/api/{feature}/operations";

/// The path of the live stream of a feature that is not mounted.
const UNMOUNTED_STREAM: &str = "/api/{feature}/stream";

/// The path of the stream of a subject of a kind that is not mounted.
const UNMOUNTED_SUBJECT_STREAM: &str = "/api/{feature}/subjects/{kind}/stream";

/// The path of the bytes of a subject of a kind that is not mounted with any.
const UNMOUNTED_SUBJECT_BYTES: &str = "/api/{feature}/subjects/{kind}/bytes";

/// When a server that stops waits no more for the operations that are carried out.
#[derive(Clone)]
pub(crate) struct Ending {
    stopping: watch::Receiver<bool>,
    out_of_time: watch::Receiver<bool>,
}

impl Ending {
    /// Waits until an operation is let go of. Without anybody who could say so it never is.
    pub(crate) async fn of(self, when_stopped: WhenStopped) {
        let mut said = match when_stopped {
            WhenStopped::LetsGo => self.stopping,
            WhenStopped::Finishes => self.out_of_time,
        };
        if said.wait_for(|said| *said).await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Who counts as me for one feature and for its subjects, and who can say whom an agent runs.
#[derive(Clone)]
struct Callers {
    me_is: MeIs,
    proofs: Arc<dyn AnyProofs>,
}

impl Callers {
    /// Who asks, as the feature has it.
    async fn known(
        &self,
        actor: Actor,
        peer: Option<Extension<ConnectInfo<Peer>>>,
    ) -> Result<Actor, RequestError> {
        match self.me_is {
            MeIs::WhoeverShowsNoToken => Ok(actor),
            MeIs::NoAgent => {
                let peer = peer.map(|Extension(ConnectInfo(peer))| peer);
                proof::not_run_by_an_agent(self.proofs.as_ref(), actor, peer).await
            }
        }
    }
}

/// What every request of one feature reaches.
#[derive(Clone)]
struct Shared {
    mounted: Arc<dyn Mounted>,
    callers: Callers,
    request_limit: RequestSizeLimit,
    stream: StreamContext,
    ending: Ending,
}

/// What every request for the stream or the bytes of a subject of one kind reaches.
#[derive(Clone)]
struct SharedKind {
    mounted: Arc<dyn MountedKind>,
    callers: Callers,
    stream: StreamContext,
}

impl ControlPlane {
    /// The routes of every mounted feature, for the router that serves the daemon's Unix socket, and the handle that
    /// ends their live streams.
    ///
    /// | Route | For |
    /// |---|---|
    /// | `POST /api/<feature>/operations`, `GET /api/<feature>/stream` | Each mounted feature, by its name: a static path, which wins over a path with a parameter of another router. |
    /// | `GET /api/<feature>/subjects/<kind>/stream` | Each mounted kind of subject, by the name of its feature and its kind. |
    /// | `GET /api/<feature>/subjects/<kind>/bytes` | Each kind of subject that is mounted with its bytes, in the same way. |
    /// | `POST /api/{feature}/operations`, `GET /api/{feature}/stream`, `GET /api/{feature}/subjects/{kind}/stream`, `GET /api/{feature}/subjects/{kind}/bytes` | Any other name: `501` with a `RequestError::NotServed`. |
    ///
    /// A router that already serves a path under `/api/<name>/` with a parameter in the place of `operations` or
    /// `stream`, such as `/api/issues/{number}`, answers a request to an unmounted feature of that name itself.
    ///
    /// The router keeps serving a stream that is open until [`ControlStreams::stop`] ends it:
    /// whoever serves the router stops the streams before it waits for its connections to end.
    pub fn into_router(self) -> (Router, ControlStreams) {
        let ControlPlane {
            configuration,
            features,
            subjects,
            byte_subjects,
            proofs,
        } = self;
        let (stopping, stopped) = watch::channel(false);
        let (out_of_time, is_out_of_time) = watch::channel(false);
        let ending = Ending {
            stopping: stopped.clone(),
            out_of_time: is_out_of_time,
        };
        let open = Arc::new(watch::Sender::new(0));
        let streams = ControlStreams {
            stopping,
            out_of_time,
            open: open.subscribe(),
        };
        let context = StreamContext {
            backlog: configuration.backlog,
            ping_interval: configuration.ping_interval,
            attach_timeout: configuration.attach_timeout,
            stopping: stopped,
            open,
        };
        let mounted_features: Arc<BTreeSet<&'static str>> =
            Arc::new(features.keys().copied().collect());
        let me_is: BTreeMap<&'static str, MeIs> = features
            .iter()
            .map(|(name, mounted)| (*name, mounted.me_is()))
            .collect();
        let callers_of = |feature: &'static str| Callers {
            // A feature that is not mounted does not say, so the stricter one holds for its subjects.
            me_is: me_is.get(feature).copied().unwrap_or(MeIs::NoAgent),
            proofs: Arc::clone(&proofs),
        };
        let unmounted = Router::new()
            .route(UNMOUNTED_OPERATIONS, post(not_mounted))
            .route(UNMOUNTED_STREAM, get(not_mounted))
            .route(
                UNMOUNTED_SUBJECT_STREAM,
                get(kind_not_mounted).with_state(Arc::clone(&mounted_features)),
            )
            .route(
                UNMOUNTED_SUBJECT_BYTES,
                get(kind_not_mounted).with_state(mounted_features),
            );
        let router = features
            .into_iter()
            .fold(unmounted, |router, (name, mounted)| {
                let shared = Shared {
                    mounted,
                    callers: callers_of(name),
                    request_limit: configuration.request_limit,
                    stream: context.clone(),
                    ending: ending.clone(),
                };
                let feature = Router::new()
                    .route(&format!("/api/{name}/operations"), post(operation))
                    .route(&format!("/api/{name}/stream"), get(stream))
                    .with_state(shared);
                router.merge(feature)
            });
        let router =
            byte_subjects
                .into_iter()
                .fold(router, |router, ((feature, kind), mounted)| {
                    let shared = SharedKind {
                        mounted,
                        callers: callers_of(feature),
                        stream: context.clone(),
                    };
                    let subject = Router::new()
                        .route(
                            &format!("/api/{feature}/subjects/{kind}/bytes"),
                            get(subject_bytes),
                        )
                        .with_state(shared);
                    router.merge(subject)
                });
        let router = subjects
            .into_iter()
            .fold(router, |router, ((feature, kind), mounted)| {
                let shared = SharedKind {
                    mounted,
                    callers: callers_of(feature),
                    stream: context.clone(),
                };
                let subject = Router::new()
                    .route(
                        &format!("/api/{feature}/subjects/{kind}/stream"),
                        get(subject_stream),
                    )
                    .with_state(shared);
                router.merge(subject)
            });
        // Around every route, so that no way to a feature is without it.
        let router = router.route_layer(middleware::from_fn_with_state(proofs, proof::check));
        (router, streams)
    }
}

/// What ends the live streams of a control plane's router. Letting go of it ends them too.
pub struct ControlStreams {
    stopping: watch::Sender<bool>,
    out_of_time: watch::Sender<bool>,
    open: watch::Receiver<usize>,
}

impl ControlStreams {
    /// Ends every live stream with `1001 Going Away`, ends every one that opens from now on the same way,
    /// and waits until none is open. Operations that [only wait](WhenStopped::LetsGo) are let go of.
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

/// How long a connection may take to end after its request was let go of.
const LETS_GO_WITHIN: Duration = Duration::from_secs(1);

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
            let serve = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<Peer>(),
            )
            .with_graceful_shutdown(async move {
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
    /// [stop timeout](crate::ControlServerConfiguration::stop_timeout). Those that [only wait](WhenStopped::LetsGo) are
    /// refused at once, and all others after that time, because each connection is a task of its own, and would go on
    /// after the one that accepts them ended.
    pub async fn stop(self) {
        let Self {
            stop_timeout,
            streams,
            stopping,
            mut serving,
        } = self;
        let out_of_time = streams.out_of_time.clone();
        let stopped = async {
            streams.stop().await;
            stopping.send_replace(true);
            let _ = (&mut serving).await;
        };
        if tokio::time::timeout(stop_timeout, stopped).await.is_err() {
            out_of_time.send_replace(true);
            stopping.send_replace(true);
            let _ = tokio::time::timeout(LETS_GO_WITHIN, &mut serving).await;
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
async fn operation(
    State(shared): State<Shared>,
    Extension(actor): Extension<Actor>,
    peer: Option<Extension<ConnectInfo<Peer>>>,
    body: Body,
) -> Response {
    let actor = match shared.callers.known(actor, peer).await {
        Ok(actor) => actor,
        Err(error) => return refused(&error),
    };
    let answer = match to_bytes(body, shared.request_limit.bytes()).await {
        Ok(body) => shared.mounted.answer(actor, body, shared.ending).await,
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
    Extension(actor): Extension<Actor>,
    peer: Option<Extension<ConnectInfo<Peer>>>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let upgrade = match upgrade {
        Ok(upgrade) => upgrade,
        Err(rejection) => return rejection.into_response(),
    };
    let actor = match shared.callers.known(actor, peer).await {
        Ok(actor) => actor,
        Err(error) => return refused(&error),
    };
    let Shared {
        mounted, stream, ..
    } = shared;
    if let Err(error) = mounted.admit(&actor) {
        return refused(&error);
    }
    upgrade.on_upgrade(move |socket| mounted.follow(socket, stream))
}

/// Opens the stream of one follower of the subject that the query names.
async fn subject_stream(
    State(shared): State<SharedKind>,
    Extension(actor): Extension<Actor>,
    peer: Option<Extension<ConnectInfo<Peer>>>,
    RawQuery(query): RawQuery,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let upgrade = match upgrade {
        Ok(upgrade) => upgrade,
        Err(rejection) => return rejection.into_response(),
    };
    open_subject(shared, actor, peer, query, upgrade).await
}

/// Opens the stream of the bytes of the subject that the query names, for one follower.
async fn subject_bytes(
    State(shared): State<SharedKind>,
    Extension(actor): Extension<Actor>,
    peer: Option<Extension<ConnectInfo<Peer>>>,
    RawQuery(query): RawQuery,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    match upgrade {
        Ok(upgrade) => {
            let upgrade = upgrade
                .max_message_size(BYTES_PER_FRAME)
                .max_frame_size(BYTES_PER_FRAME);
            open_subject(shared, actor, peer, query, upgrade).await
        }
        Err(rejection) => rejection.into_response(),
    }
}

/// Upgrades a request of `actor` to the stream of the subject that `query` names. Who asks is found out as for the live
/// stream of the feature.
async fn open_subject(
    shared: SharedKind,
    actor: Actor,
    peer: Option<Extension<ConnectInfo<Peer>>>,
    query: Option<String>,
    upgrade: WebSocketUpgrade,
) -> Response {
    let actor = match shared.callers.known(actor, peer).await {
        Ok(actor) => actor,
        Err(error) => return refused(&error),
    };
    let SharedKind {
        mounted, stream, ..
    } = shared;
    match mounted.open(&actor, query.as_deref().unwrap_or_default()) {
        Ok(opening) => upgrade.on_upgrade(move |socket| opening(socket, stream)),
        Err(error) => refused(&error),
    }
}

/// The answer to a request to a feature that is not mounted. A stream gets no upgrade.
async fn not_mounted(Path(feature): Path<String>) -> Response {
    refused(&RequestError::NotServed {
        feature,
        operation: None,
        subject: None,
    })
}

/// The answer to a request for the stream or the bytes of a subject of a kind that is not mounted: of a feature that
/// is, or of one that is not mounted either.
async fn kind_not_mounted(
    State(features): State<Arc<BTreeSet<&'static str>>>,
    Path((feature, kind)): Path<(String, String)>,
) -> Response {
    let subject = features.contains(feature.as_str()).then_some(kind);
    refused(&RequestError::NotServed {
        feature,
        operation: None,
        subject,
    })
}

/// A [`RequestError`], with the status that says which one it is.
pub(crate) fn refused(error: &RequestError) -> Response {
    let status = match error {
        RequestError::NotServed { .. } => StatusCode::NOT_IMPLEMENTED,
        RequestError::Unreadable { .. } => StatusCode::BAD_REQUEST,
        RequestError::NotProven { .. } => StatusCode::UNAUTHORIZED,
        RequestError::NotAllowed { .. } => StatusCode::FORBIDDEN,
        RequestError::Unavailable { .. } | RequestError::NotChecked { .. } => {
            StatusCode::SERVICE_UNAVAILABLE
        }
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
