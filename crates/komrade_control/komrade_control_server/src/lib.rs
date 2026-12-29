//! The HTTP and WebSocket plumbing of the control plane, in front of any feature.
//!
//! The control plane is the API between a daemon and the clients of its machine:
//! `docs/specs/architecture/control-plane.md` describes it, and `komrade_control_api` holds what travels.
//! This crate serves it. It knows no feature: a feature [mounts](ControlPlane::mount) itself by giving the server
//! what [`FeatureServer`] asks for, and the server never looks into an operation, a state or a change.
//!
//! | Type | Is |
//! |---|---|
//! | [`ControlPlane`] | The features that are mounted, and what the server is configured with. Its [router](ControlPlane::into_router) is what the daemon merges into the router of its Unix socket. |
//! | [`ControlStreams`] | What ends the live streams of that router. |
//! | [`ControlServer`] | A server of the control plane alone on a socket of its own, for tests. |
//! | [`FeatureServer`], [`Reply`], [`Publisher`] | What a feature gives to be mounted: how it carries out an operation, its live state, and its count of followers. |
//! | [`SubjectServer`], [`SubjectPublisher`] | What a feature gives to have the streams of one kind of [subject](komrade_control_api::Subject) served: the live state of each subject, and the count of its followers. |
//! | [`ByteSubjectServer`], [`Attached`], [`ByteOutput`], [`ByteInput`] | What a feature gives to have the bytes of one kind of [subject](komrade_control_api::ByteSubject) served, both ways: an attach for each follower. |
//! | [`Proofs`] | What the daemon gives to have the token of a request checked: who asks, or why the token proves nothing. |
//! | [`ControlServerConfiguration`], [`StreamBacklog`], [`RequestSizeLimit`], [`PingInterval`] | What the server is configured with. |
//!
//! # What the server does
//!
//! | Request | Answer |
//! |---|---|
//! | `POST /api/<feature>/operations` | `200` with the answer of the operation, `422` with its error, `400` with a `RequestError::Unreadable` for a body that is too large or no operation the feature knows the shape of, `501` with a `RequestError::NotServed` for an operation that the feature does not serve, and `503` with a `RequestError::Unavailable` when the feature replies [`Reply::unavailable`] or closed its [`Publisher`]. |
//! | `GET /api/<feature>/stream`, a WebSocket | The snapshot, then every change, and a resync when the follower fell behind its [backlog](ControlServerConfiguration::backlog). |
//! | `GET /api/<feature>/subjects/<kind>/stream?<name>`, a WebSocket | The same, for the one subject that the query names: its snapshot, then every change of it, and a resync. `400` with a `RequestError::Unreadable` and no upgrade for a query that is no name of the kind, and a close frame with the code `SUBJECT_NOT_KNOWN` for a subject that the feature does not know. |
//! | `GET /api/<feature>/subjects/<kind>/bytes?<name>`, a WebSocket | The bytes of the subject that the query names, both ways, and why they ended. The follower says its view first. A query that is no name is refused in the same way. |
//! | Any of them, for a feature or a kind of subject that is not mounted | `501` with a `RequestError::NotServed`, and no upgrade. |
//!
//! - **Who asks is checked before anything else.** A request with a token that does not hold is answered with `401` and
//!   a `RequestError::NotProven`, and one whose token cannot be checked now with `503` and a `RequestError::NotChecked`.
//!   Neither reaches a feature. A feature gets the actor with every operation, and says of
//!   each whether its live state is for them.
//! - **The snapshot comes first.** The server follows the feature's [`Publisher`] before it takes the snapshot,
//!   so no change falls between the two, and drops every change that the snapshot holds already.
//! - **A follower that falls behind gets a resync.** Its backlog is dropped, and the stream goes on from a new
//!   snapshot.
//! - **The server pings every follower**, at the [interval](ControlServerConfiguration::ping_interval) of its
//!   configuration. A follower that answers no ping, or takes no message for as long, is gone, and the server ends
//!   its stream.
//! - **The server counts the followers of each feature**, and tells the feature whenever the count changes.
//! - **A subject is followed by itself.** Each subject has its own followers, its own count of them and its own
//!   revisions, and each of its followers a backlog: a follower of one subject that falls behind gets a resync of
//!   that subject, and no other stream hears of it.
//! - **Each follower of the bytes of a subject has an attach of its own**, which the server lets go of when the follower
//!   is gone. No byte is dropped: the server asks the attach for more only once the follower took what came before, and
//!   reads on from the follower only once the attach took that.
//! - **The server ends a stream with a close frame**, whose code says why:
//!
//!   | Code | Why |
//!   |---|---|
//!   | `1000` | The bytes of the subject ended, and the message before said why. |
//!   | `1001` | The server stops. |
//!   | `1002` | The follower of bytes sent what the server cannot read. |
//!   | `1011` | The feature cannot give a snapshot, cannot attach to the subject, or does not run any more. |
//!   | `4404`, `SUBJECT_NOT_KNOWN` | The feature does not know the subject. |
//! - **A feature that does not run any more closes its publishers**, with the [`Closing`] that its task holds:
//!   no follower is left with a state that nobody keeps current. In a release build a panic ends the whole daemon
//!   (`panic = "abort"`), so only a task that ends without one closes them there.
//!
//! # Errors
//!
//! | What fails | Error |
//! |---|---|
//! | [`ControlPlane::mount`], [`ControlPlane::mount_subject`], [`ControlPlane::mount_byte_subject`] | [`MountError`], and [`MountSubjectError`] for the other two |
//! | [`FeatureServer::snapshot`], [`SubjectServer::snapshot`] | [`SnapshotError`], [`SubjectSnapshotError`] |
//! | [`ByteSubjectServer::attach`] | [`AttachError`] |
//! | [`StreamBacklog::new`], [`RequestSizeLimit::new`], [`PingInterval::new`] | [`StreamBacklogError`], [`RequestSizeLimitError`], [`PingIntervalError`] |
//!
//! # IO
//!
//! This crate is part of the IO edge: it is async, it runs on Tokio, and it serves a Unix socket.
//! What it decides about a backlog, the revision a follower has and whether a follower still answers is sans-IO
//! code, and so are its configuration and its errors.

mod backlog;
mod byte_stream;
mod bytes;
mod configuration;
mod error;
mod feature;
mod liveness;
mod plane;
mod proof;
mod publisher;
mod server;
mod stream;
mod subject;

pub use bytes::{AttachResult, Attached, ByteInput, ByteOutput, ByteSubjectServer, Output};
pub use configuration::{
    ControlServerConfiguration, PingInterval, RequestSizeLimit, StreamBacklog,
};
pub use error::{
    AttachError, MountError, MountSubjectError, PingIntervalError, RequestSizeLimitError,
    SnapshotError, StreamBacklogError, SubjectSnapshotError,
};
pub use feature::{FeatureServer, MayFollow, MeIs, Reply, SnapshotResult, WhenStopped};
pub use plane::ControlPlane;
pub use proof::{NotProven, Peer, Proofs};
pub use publisher::{Closing, Publisher, SubjectPublisher};
pub use server::{ControlServer, ControlStreams};
pub use subject::{SubjectServer, SubjectSnapshotResult};
