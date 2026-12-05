//! The live stream of a feature or of one of its subjects: a snapshot, then every change, and a resync when a client
//! fell behind.

use serde::{Deserialize, Serialize};

use crate::{Revision, RunId};

/// One message of the live stream of a feature, or of one of its [subjects](crate::Subject), from the control plane
/// to a client.
///
/// | Message | Carries |
/// |---|---|
/// | [`Snapshot`](Self::Snapshot) | The whole state, with its revision and the run. It is the first message, and comes once. |
/// | [`Change`](Self::Change) | What one thing is now, with the revision that the change left. |
/// | [`Resync`](Self::Resync) | The whole state again, with its revision and the run. It comes when the client fell behind. |
///
/// A message is a state, not a difference: applying a change again changes nothing.
/// The later revision is the newer state, so a client drops a change whose revision is not later than the one it
/// holds. A message that names another run is another daemon, and the client drops what it held.
///
/// With `serde`, a message is a map whose `message` key says which one it is:
/// `{ "message": "change", "revision": 42, "change": { "change": "repository-changed" } }`.
/// A client ignores a key it does not know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "message", rename_all = "kebab-case")]
pub enum StreamMessage<S, C> {
    /// The whole state, which comes first, and once.
    Snapshot(Snapshot<S>),
    /// What one thing of the state is now.
    Change(Change<C>),
    /// The whole state again: the client fell behind, and replaces what it held.
    Resync(Snapshot<S>),
}

/// The whole live state of a feature, at a revision of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot<S> {
    /// The run of the daemon. Every revision of the stream means something in it, and in no other.
    pub run: RunId,
    /// The revision that the state is at: the one of the last change it holds.
    pub revision: Revision,
    pub state: S,
}

/// What one thing of the live state of a feature is now, with the revision that the change left.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change<C> {
    pub revision: Revision,
    pub change: C,
}
