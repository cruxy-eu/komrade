//! A client of the control plane, for any feature, over the daemon's Unix socket.
//!
//! The control plane is the API between a daemon and the clients of its machine:
//! `docs/specs/architecture/control-plane.md` describes it, and `komrade_control_api` holds what travels.
//! A feature's `client` crate is a typed facade over this one.
//!
//! | Type | Is |
//! |---|---|
//! | [`ControlClient`] | The client: [`send`](ControlClient::send) takes an operation, and [`follow`](ControlClient::follow) opens a live stream. |
//! | [`ControlClientConfiguration`] | The daemon's socket, and how long the client waits for it. |
//! | [`LiveStream`] | The live stream of one feature. |
//! | [`SendError`], [`StreamError`], [`ControlClientError`] | Why an operation got no answer of its own, why a stream ended, and why a client was not made. |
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

mod client;
mod configuration;
mod error;
mod exchange;
mod stream;

pub use client::ControlClient;
pub use configuration::ControlClientConfiguration;
pub use error::{ControlClientError, SendError, StreamError};
pub use stream::LiveStream;
