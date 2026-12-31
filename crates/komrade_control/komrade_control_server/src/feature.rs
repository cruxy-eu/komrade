//! What a feature gives the control server to be mounted, and what it answers an operation with.

use std::fmt;

use komrade_control_api::{Actor, Feature, Operation, Snapshot};

use crate::{Publisher, SnapshotError};

/// What [`FeatureServer::snapshot`] returns: the live state of a feature `S`, or why there is none.
///
/// A feature names its snapshot by this alias, and makes its error with `SnapshotError::Unavailable.into()`, so a
/// feature that writes its errors without `exn` names no type of `exn`.
pub type SnapshotResult<S> = exn::Result<Snapshot<S>, SnapshotError>;

/// Whether an actor may follow the live state of a feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MayFollow {
    Yes,
    /// The state is not for them. The server answers `403 Forbidden`, and opens no stream.
    No,
}

/// Who counts as [me](Actor::Me) for a feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeIs {
    /// Whoever can open the socket, and shows no token.
    WhoeverShowsNoToken,
    /// The same, unless an agent of this daemon runs them. They are its session then, also without its token.
    NoAgent,
}

/// What becomes of an operation that is carried out while the server stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhenStopped {
    /// It gets its answer, for as long as the server waits for it.
    Finishes,
    /// It is refused at once as unavailable: it only waits for something, and whoever asked asks again.
    LetsGo,
}

/// The four things a feature gives the control server to be mounted.
///
/// | The feature gives | The control server does with it |
/// |---|---|
/// | [`carry_out`](Self::carry_out) | It reads the body of a `POST` as the feature's operations, hands it over, and writes the answer or the error. |
/// | [`may_follow`](Self::may_follow) | It asks before it opens a stream, and refuses one that is not for who asks. |
/// | [`publisher`](Self::publisher) and [`snapshot`](Self::snapshot) | It follows the publisher, takes the snapshot after that so no change falls between the two, sends both to each follower, keeps the backlogs, and sends a resync when one overflows. |
/// | [`followers_changed`](Self::followers_changed) | It counts the streams, and says so whenever the count changes. |
///
/// The control server never looks into an operation, a state or a change.
/// A feature's `server` crate implements it, and binds the types of its `api` crate to its logic.
pub trait FeatureServer: Send + Sync + 'static {
    /// The feature, as the types that travel for it.
    type Feature: Feature;

    /// Carries out one operation that `actor` asks, and answers with its answer or its error, as [`Reply::of`] writes them.
    /// It takes as long as the operation does.
    fn carry_out(
        &self,
        actor: Actor,
        operation: <Self::Feature as Feature>::Operation,
    ) -> impl Future<Output = Reply> + Send;

    /// Carries out one operation of a feature that closed its [`publisher`](Self::publisher): it does not run any more.
    ///
    /// By default none is, and the server answers `503 Service Unavailable`. A feature that has operations which need
    /// nothing of what ended carries those out here.
    fn carry_out_closed(
        &self,
        _actor: Actor,
        _operation: <Self::Feature as Feature>::Operation,
    ) -> impl Future<Output = Reply> + Send {
        std::future::ready(Reply::unavailable())
    }

    /// What becomes of `operation` when the server stops before it is through.
    fn when_stopped(&self, _operation: &<Self::Feature as Feature>::Operation) -> WhenStopped {
        WhenStopped::Finishes
    }

    /// Who counts as me, for the feature and for its subjects. The server asks before it hands either an [`Actor`].
    fn me_is(&self) -> MeIs {
        MeIs::WhoeverShowsNoToken
    }

    /// Whether the live state is for `actor`. Every feature says so itself, so that none forgets to.
    fn may_follow(&self, actor: &Actor) -> MayFollow;

    /// The whole live state now, with the revision of the last change that it holds, and the run of the daemon.
    ///
    /// # Errors
    ///
    /// [`SnapshotError::Unavailable`] when the feature cannot say what its state is.
    /// The server ends the stream with `1011 Internal Error`.
    fn snapshot(
        &self,
    ) -> impl Future<Output = SnapshotResult<<Self::Feature as Feature>::State>> + Send;

    /// Where the feature publishes every change of its live state. A feature that does not run any more closes it.
    fn publisher(&self) -> &Publisher<<Self::Feature as Feature>::Change>;

    /// The number of followers changed to `followers`: the clients that have the live stream of the feature open.
    ///
    /// The server calls it in the order in which the count changes, and never twice at once.
    /// It does not wait: whatever the feature does about it, it does elsewhere.
    fn followers_changed(&self, followers: usize);
}

/// What a feature answers one operation with: the answer or the error of the operation, in their JSON form.
///
/// The server writes an answer with `200 OK`, and an error with `422 Unprocessable Content`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply(pub(crate) Outcome);

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The operation succeeded, and this is the form of its answer.
    Answered(String),
    /// The operation failed, and this is the form of its error.
    Failed(String),
    /// The answer or the error has no JSON form. The server answers `500 Internal Server Error`.
    Unwritable,
    /// The feature is not running. The server answers `503 Service Unavailable`.
    Unavailable,
}

/// Says how the operation went and never what is in the reply, which may be a token.
impl fmt::Debug for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Answered(_) => "Answered(..)",
            Self::Failed(_) => "Failed(..)",
            Self::Unwritable => "Unwritable",
            Self::Unavailable => "Unavailable",
        })
    }
}

impl Reply {
    /// The reply of a feature that is mounted and is not running, so it cannot answer:
    /// the server answers `503 Service Unavailable` with a `RequestError::Unavailable`.
    pub fn unavailable() -> Self {
        Self(Outcome::Unavailable)
    }

    /// The reply of an operation of the type `O`, which takes only the answer and the error of `O`.
    ///
    /// ```
    /// use komrade_control_api::Operation;
    /// use komrade_control_server::Reply;
    ///
    /// fn reply<O: Operation>(result: Result<O::Answer, O::Error>) -> Reply {
    ///     Reply::of::<O>(result)
    /// }
    /// ```
    pub fn of<O: Operation>(result: Result<O::Answer, O::Error>) -> Self {
        let (written, outcome): (_, fn(String) -> Outcome) = match result {
            Ok(answer) => (serde_json::to_string(&answer), Outcome::Answered),
            Err(error) => (serde_json::to_string(&error), Outcome::Failed),
        };
        match written {
            Ok(text) => Self(outcome(text)),
            Err(error) => {
                tracing::error!(feature = <O::Feature as Feature>::NAME, operation = O::NAME, %error, "the reply has no JSON form");
                Self(Outcome::Unwritable)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_that_is_shown_does_not_say_what_is_in_it() {
        for outcome in [Outcome::Answered, Outcome::Failed] {
            let shown = format!("{:?}", Reply(outcome("a1b2c3d4.5f0c".to_owned())));
            assert!(!shown.contains("5f0c"), "{shown}");
        }
    }
}
