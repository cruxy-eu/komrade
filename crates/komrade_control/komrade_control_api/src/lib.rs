//! The control plane as types that every feature shares.
//!
//! The control plane is the API between a daemon and the clients of its machine:
//! `docs/specs/architecture/control-plane.md` describes it.
//! A daemon mounts features on it, and each feature brings its own operations, errors and live state, as types of
//! its own `api` crate. This crate holds what is the same for all of them, and knows no feature.
//!
//! | Type | Is |
//! |---|---|
//! | [`Feature`] | A feature, as the types that travel for it. |
//! | [`Operation`] | One request to a feature, with its answer and its error. |
//! | [`AnyOperation`] | Any operation of one feature, as one value. |
//! | [`OperationRequest`], [`RequestedOperation`] | A request as it travels, and the name of its operation. |
//! | [`Actor`], [`Token`] | Who asks, and what proves it. |
//! | [`RequestError`] | Why a request got neither the answer nor the error of its operation. |
//! | [`StreamMessage`], [`Snapshot`], [`Change`] | The live stream of a feature, and of each of its subjects. |
//! | [`Subject`], [`SUBJECT_NOT_KNOWN`] | One kind of thing of a feature that a client looks at closely, with what names it and its own live state. |
//! | [`ByteSubject`], [`FollowerMessage`], [`AttachMessage`] | One kind of thing of a feature that a client reads bytes from and writes bytes to, and what travels next to the bytes. |
//! | [`Revision`], [`RunId`] | Which state of a feature someone saw, and the run of the daemon that gave it. |
//!
//! # Over the network
//!
//! | Request | Answer |
//! |---|---|
//! | `POST /api/<feature>/operations` with an [`OperationRequest`] | `200` with the answer, `422` with the error of the operation, `400` or `501` with a [`RequestError`]. |
//! | `GET /api/<feature>/stream`, a WebSocket | A [`StreamMessage`] per text frame. `501` with a [`RequestError`] for a feature that is not mounted. |
//! | `GET /api/<feature>/subjects/<kind>/stream?<name>`, a WebSocket | A [`StreamMessage`] per text frame, of the [`Subject`] that the query names. `501` with a [`RequestError`] for a kind that is not served, `400` for a query that is no name of the kind, and a close frame with [`SUBJECT_NOT_KNOWN`] for a subject that the feature does not know. |
//! | `GET /api/<feature>/subjects/<kind>/bytes?<name>`, a WebSocket | The bytes of the [`ByteSubject`] that the query names, as binary frames both ways, with a [`FollowerMessage`] or an [`AttachMessage`] per text frame. It is refused, and ends for a subject that is not known, as the stream of a [`Subject`] is. |
//!
//! A request that brings a [`Token`], in the header `Authorization` after `Bearer`, comes from whom the token proves. One
//! whose token does not hold is answered with `401` and a [`RequestError`], whatever it asks. One without is mine.
//!
//! Every body and every text frame is the JSON form of a type of this crate, or of a feature's `api` crate.
//! The name of a subject is the one thing that travels in a URL: it is the form that `serde_urlencoded` gives it.
//!
//! ```
//! use komrade_control_api::{Operation, OperationRequest, Revision, RunId, Snapshot, StreamMessage};
//! # use komrade_control_api::{AnyOperation, Feature};
//! # use serde::{Deserialize, Serialize};
//! #
//! # struct Notes;
//! # impl Feature for Notes {
//! #     const NAME: &'static str = "notes";
//! #     type Operation = NoteOperation;
//! #     type State = Vec<String>;
//! #     type Change = String;
//! # }
//! # #[derive(Deserialize)]
//! # #[serde(tag = "operation", rename_all = "kebab-case")]
//! # enum NoteOperation { AddNote(AddNote) }
//! # impl AnyOperation for NoteOperation { const NAMES: &'static [&'static str] = &["add-note"]; }
//! # #[derive(Debug, thiserror::Error, Serialize, Deserialize)]
//! # enum AddNoteError {}
//!
//! #[derive(Serialize, Deserialize)]
//! struct AddNote {
//!     text: String,
//! }
//!
//! impl Operation for AddNote {
//!     type Feature = Notes;
//!     const NAME: &'static str = "add-note";
//!     type Answer = Revision;
//!     type Error = AddNoteError;
//! }
//!
//! let add = AddNote { text: "first".to_owned() };
//! let request = serde_json::to_value(OperationRequest::new(&add))?;
//! assert_eq!(request, serde_json::json!({ "operation": "add-note", "text": "first" }));
//!
//! let snapshot: StreamMessage<Vec<String>, String> = serde_json::from_value(serde_json::json!({
//!     "message": "snapshot", "run": "9f86d081884c7d65", "revision": 41, "state": ["first"],
//! }))?;
//! assert_eq!(
//!     snapshot,
//!     StreamMessage::Snapshot(Snapshot {
//!         run: RunId::from_random_bits(0x9f86_d081_884c_7d65),
//!         revision: Revision::new(41),
//!         state: vec!["first".to_owned()],
//!     })
//! );
//! # Ok::<(), serde_json::Error>(())
//! ```

mod actor;
mod bytes;
mod operation;
mod request;
mod revision;
mod stream;
mod subject;

pub use actor::{Actor, Token, TokenError};
pub use bytes::{AttachMessage, BYTES_PER_FRAME, ByteSubject, FollowerMessage};
pub use operation::{AnyOperation, Feature, Operation, OperationRequest, RequestedOperation};
pub use request::RequestError;
pub use revision::{Revision, RunId, RunIdError};
pub use stream::{Change, Snapshot, StreamMessage};
pub use subject::{SUBJECT_NOT_KNOWN, Subject};
