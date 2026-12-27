//! A client of the control plane, for any feature, over the daemon's Unix socket.
//!
//! The control plane is the API between a daemon and the clients of its machine:
//! `docs/specs/architecture/control-plane.md` describes it, and `komrade_control_api` holds what travels.
//! A feature's `client` crate is a typed facade over this one.
//!
//! | Type | Is |
//! |---|---|
//! | [`ControlClient`] | The client: [`send`](ControlClient::send) takes an operation, [`follow`](ControlClient::follow) opens the live stream of a feature, [`follow_subject`](ControlClient::follow_subject) the one of a subject, and [`follow_bytes`](ControlClient::follow_bytes) attaches to the bytes of one. |
//! | [`ControlClientConfiguration`] | The daemon's socket, and how long the client waits for it. |
//! | [`LiveStream`] | The live stream of one feature. |
//! | [`SubjectStream`] | The live stream of one subject of a feature, open for as long as the client looks at it. |
//! | [`ByteReader`], [`ByteWriter`] | The bytes of one subject of a feature, and the ones that the client sends back. |
//! | [`SendError`], [`StreamError`], [`SubjectStreamError`], [`ControlClientError`] | Why an operation got no answer of its own, why the stream of a feature or of a subject ended, and why a client was not made. |
//! | [`WriteError`] | Why the client sent nothing to a subject whose bytes it follows. |
//!
//! An operation that the daemon answered returns its answer or its own error, each typed by the operation:
//! `send` returns `Result<Result<O::Answer, O::Error>, SendError>`, and the outer one says whether the daemon
//! answered at all.
//!
//! ```no_run
//! use komrade_control_api::Operation;
//! use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError};
//!
//! # async fn send<O: Operation>(operation: O) -> exn::Result<(), SendError> {
//! # let client = ControlClient::new(ControlClientConfiguration::new("/run/user/1000/komrade/daemon.sock"))
//! #     .expect("a client");
//! match client.send(operation).await {
//!     Ok(Ok(answer)) => println!("{answer:?}"),
//!     Ok(Err(refusal)) => println!("the feature refused: {refusal}"),
//!     Err(error) => match &*error {
//!         SendError::NotServed { .. } => println!("the daemon does not serve it yet"),
//!         _ => return Err(error),
//!     },
//! }
//! # Ok(())
//! # }
//! ```
//!
//! # IO
//!
//! This crate is part of the IO edge: it speaks HTTP and WebSocket over a Unix socket, on Tokio.
//! What an answer or a frame means is sans-IO code, and so are its configuration and its errors.

mod bytes;
mod client;
mod configuration;
mod error;
mod exchange;
mod stream;

pub use bytes::{ByteReader, ByteWriter, Received};
pub use client::ControlClient;
pub use configuration::ControlClientConfiguration;
pub use error::{ControlClientError, SendError, StreamError, SubjectStreamError, WriteError};
pub use stream::{LiveStream, SubjectStream};
