//! What a feature gives the control server to serve the streams of one kind of subject.

use komrade_control_api::{Actor, Snapshot, Subject};

use crate::{MayFollow, SubjectPublisher, SubjectSnapshotError};

/// The live state of a subject, or why a feature gives none.
pub type SubjectSnapshotResult<S> = exn::Result<Snapshot<S>, SubjectSnapshotError>;

/// The four things a feature gives the control server to serve the stream of every subject of one kind.
///
/// | The feature gives | The control server does with it |
/// |---|---|
/// | [`may_follow`](Self::may_follow) | It asks before it opens a stream, and refuses one that is not for who asks. |
/// | [`publisher`](Self::publisher) and [`snapshot`](Self::snapshot) | For each follower of a subject: it follows the publisher for that subject, takes the snapshot after that so no change falls between the two, sends both, keeps the backlog, and sends a resync when it overflows. |
/// | [`followers_changed`](Self::followers_changed) | It counts the streams of each subject, and says so whenever a count changes. |
///
/// The server reads the name of a subject from the query of the request, and never looks into it, into a state or
/// into a change. A feature's `server` crate implements this next to its
/// [`FeatureServer`](crate::FeatureServer), once for each kind of subject, and
/// [mounts](crate::ControlPlane::mount_subject) each.
pub trait SubjectServer: Send + Sync + 'static {
    /// The kind of subject, as the types that travel for it.
    type Subject: Subject;

    /// Whether the subjects of the kind are for `actor`. Every kind says so itself, so that none forgets to.
    fn may_follow(&self, actor: &Actor) -> MayFollow;

    /// The whole live state of `subject` now, with the revision of the last change of that subject that it holds,
    /// and the run of the daemon.
    ///
    /// The server asks after it [said](Self::followers_changed) that the subject has this follower.
    ///
    /// # Errors
    ///
    /// [`SubjectSnapshotError::NotKnown`] when the feature knows no such subject:
    /// the server ends the stream with a close frame that says so.
    /// [`SubjectSnapshotError::Unavailable`] when the feature cannot say what the state is:
    /// the server ends the stream with `1011 Internal Error`.
    fn snapshot(
        &self,
        subject: &<Self::Subject as Subject>::Name,
    ) -> impl Future<
        Output = exn::Result<Snapshot<<Self::Subject as Subject>::State>, SubjectSnapshotError>,
    > + Send;

    /// Where the feature publishes every change of the live state of each subject of the kind.
    fn publisher(&self) -> &SubjectPublisher<Self::Subject>;

    /// The number of followers of `subject` changed to `followers`: the clients that have its stream open.
    ///
    /// The server calls it in the order in which the counts change, and never twice at once.
    /// It counts a follower before it asks for its snapshot, so it also says so for a subject that the feature does
    /// not know: that follower is gone again once its stream has ended.
    /// It does not wait: whatever the feature does about it, it does elsewhere.
    fn followers_changed(&self, subject: &<Self::Subject as Subject>::Name, followers: usize);
}
