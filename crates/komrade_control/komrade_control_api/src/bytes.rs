//! Subjects whose stream carries bytes, both ways, instead of a state.

use std::fmt::Debug;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::Feature;

/// One kind of thing of a feature that a client reads bytes from and writes bytes to, as the types that travel for it.
///
/// The stream of a [`Subject`](crate::Subject) carries states, so a client that falls behind loses changes and gets the
/// whole state again. Some things have no state to send again, only bytes that all count, in their order.
/// Those are subjects of this kind, named in the same way, and their stream differs in this:
///
/// - **Each follower is attached by itself**, with a [view](Self::View) of its own, and shares nothing with another.
/// - **No byte is dropped.** A side that is slow to read holds the other one back.
/// - **It has no snapshot and no revision.** A client that lost its stream follows the subject again, and gets what a
///   new attach starts with.
///
/// A binary frame carries at most [`BYTES_PER_FRAME`] bytes, either way, and means nothing by where it begins or ends.
/// A text frame carries a [`FollowerMessage`] to the daemon, or an [`AttachMessage`] to the client.
///
/// ```
/// use komrade_control_api::{ByteSubject, Feature};
/// # use komrade_control_api::AnyOperation;
/// use serde::{Deserialize, Serialize};
///
/// # struct Printers;
/// # impl Feature for Printers {
/// #     const NAME: &'static str = "printers";
/// #     type Operation = PrinterOperation;
/// #     type State = ();
/// #     type Change = ();
/// # }
/// # #[derive(Deserialize)]
/// # enum PrinterOperation {}
/// # impl AnyOperation for PrinterOperation { const NAMES: &'static [&'static str] = &[]; }
/// #
/// /// The line to one printer.
/// struct Line;
///
/// /// What names a line. It travels as the query of the stream: `?printer=upstairs`.
/// #[derive(Debug, Clone, Serialize, Deserialize)]
/// struct LineName {
///     printer: String,
/// }
///
/// /// How wide the paper of this follower is.
/// #[derive(Debug, Clone, Serialize, Deserialize)]
/// struct Paper {
///     columns: u16,
/// }
///
/// /// Why there is nothing more to read.
/// #[derive(Debug, Clone, Serialize, Deserialize)]
/// #[serde(tag = "reason", rename_all = "kebab-case")]
/// enum LineEnd {
///     SwitchedOff,
/// }
///
/// impl ByteSubject for Line {
///     type Feature = Printers;
///     const KIND: &'static str = "line";
///     type Name = LineName;
///     type View = Paper;
///     type End = LineEnd;
/// }
/// ```
pub trait ByteSubject: 'static {
    /// The feature that serves it.
    type Feature: Feature;
    /// The kind of subject in a path: `line`, as in `/api/printers/subjects/line/bytes`.
    /// Lowercase letters, digits and `-`.
    const KIND: &'static str;
    /// What names one subject of the kind. It travels as the query of the URL, as
    /// [the name of a `Subject`](crate::Subject::Name) does.
    type Name: Debug + Clone + Serialize + DeserializeOwned + Send + Sync + 'static;
    /// How one follower looks at the subject, such as the size of what it draws on.
    /// A follower says it before anything else, and again whenever it changes.
    type View: Debug + Clone + Serialize + DeserializeOwned + Send + Sync + 'static;
    /// Why the subject has no more bytes.
    type End: Debug + Clone + Serialize + DeserializeOwned + Send + Sync + 'static;
}

/// The most bytes that one frame of the stream of a [`ByteSubject`] carries, either way: 64 KiB.
/// More of them travel as several frames.
pub const BYTES_PER_FRAME: usize = 64 * 1024;

/// What a follower of a [`ByteSubject`] says next to its bytes, as a text frame.
///
/// With `serde`, it is a map whose `message` key says which one it is:
/// `{ "message": "view", "view": { "columns": 80 } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "message", rename_all = "kebab-case")]
pub enum FollowerMessage<V> {
    /// How the follower looks at the subject from now on. The first frame of a stream is one, and nothing is attached
    /// before it. It counts from its place among the bytes.
    View { view: V },
}

/// What the daemon says next to the bytes of a [`ByteSubject`], as a text frame.
///
/// With `serde`, it is a map whose `message` key says which one it is:
/// `{ "message": "ended", "end": { "reason": "switched-off" } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "message", rename_all = "kebab-case")]
pub enum AttachMessage<E> {
    /// The subject has no more bytes, and `end` says why. It comes after the last byte, and the stream closes after it.
    Ended { end: E },
}
