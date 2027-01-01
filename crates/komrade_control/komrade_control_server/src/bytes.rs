//! What a feature gives the control server to serve the bytes of one kind of subject.

use komrade_control_api::ByteSubject;

use crate::AttachError;

/// What [`ByteSubjectServer::attach`] returns: the two halves of an attach, or why there is none.
pub type AttachResult<S> = Result<
    Attached<<S as ByteSubjectServer>::Output, <S as ByteSubjectServer>::Input>,
    AttachError<<<S as ByteSubjectServer>::Subject as ByteSubject>::End>,
>;

/// What a feature gives the control server to serve the bytes of every subject of one kind: a way to attach to one.
///
/// The server attaches once for each follower, when the follower said its first view, and shares nothing between two.
/// It then moves the bytes of the [output](ByteOutput) to the follower, and what the follower sends to the
/// [input](ByteInput), each at its own pace: one that waits never holds up the other.
/// It lets go of both halves when the follower is gone, when the output ended and when the server stops, and that is
/// how the feature hears that nobody is attached any more: the `Drop` of the halves ends the attach.
/// A follower that goes away while the input still waits is noticed when the server next writes to it, at the next bytes
/// or the next ping.
/// The server does not wait for a half that is waiting itself: it lets go of the future of [`ByteOutput::next`] with the half.
/// Two halves may share one handle, which then ends the attach when the second one is dropped.
///
/// A feature's `server` crate implements this, once for each kind of subject with bytes, and
/// [mounts](crate::ControlPlane::mount_byte_subject) each.
pub trait ByteSubjectServer: Send + Sync + 'static {
    /// The kind of subject, as the types that travel for it.
    type Subject: ByteSubject;
    /// Where the bytes of one attach come from.
    type Output: ByteOutput<End = <Self::Subject as ByteSubject>::End>;
    /// Where the bytes of the follower of one attach go.
    type Input: ByteInput<View = <Self::Subject as ByteSubject>::View>;

    /// Attaches one follower, which looks at `subject` as `view` says.
    ///
    /// The follower waits meanwhile. The server lets go of the future when it stops, and when the attach takes longer than
    /// the [attach timeout](crate::ControlServerConfiguration::attach_timeout): it tells the follower that it failed.
    ///
    /// # Errors
    ///
    /// [`AttachError::UnknownSubject`] when the feature knows no such subject,
    /// [`AttachError::Ended`] when the subject has no bytes any more,
    /// and [`AttachError::Unavailable`] when the attach failed.
    fn attach(
        &self,
        subject: &<Self::Subject as ByteSubject>::Name,
        view: <Self::Subject as ByteSubject>::View,
    ) -> impl Future<Output = AttachResult<Self>> + Send
    where
        Self: Sized;
}

/// The two halves of the attach of one follower. The server uses both at once.
#[derive(Debug)]
pub struct Attached<O, I> {
    pub output: O,
    pub input: I,
}

/// What an attach gives next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output<E> {
    /// The next bytes, as many as there are.
    Bytes(Vec<u8>),
    /// There are no more bytes, and this is why.
    Ended(E),
}

/// Where the bytes of one attach come from.
pub trait ByteOutput: Send + 'static {
    /// Why there are no more bytes.
    type End;

    /// The next bytes, or the end. Waits until there are any.
    ///
    /// The server asks again only when the follower took what came before.
    /// An implementation that reads no further than it is asked holds its source back at the pace of the follower,
    /// and one that reads ahead bounds what it keeps.
    /// The server lets go of the future only together with the attach.
    fn next(&mut self) -> impl Future<Output = Output<Self::End>> + Send;
}

/// Where the bytes of the follower of one attach go.
///
/// The server hands over what the follower sent in its order, and nothing more until the call before returned: an
/// implementation that waits holds the follower back.
/// An attach that takes nothing any more drops what it is handed, and its [output](ByteOutput::next) says why it ended.
/// The server lets go of a future only together with the attach.
pub trait ByteInput: Send + 'static {
    /// How the follower looks at the subject.
    type View;

    /// Takes the next bytes of the follower, all of them.
    fn write(&mut self, bytes: &[u8]) -> impl Future<Output = ()> + Send;

    /// The follower looks at the subject as `view` says from now on.
    fn change_view(&mut self, view: Self::View) -> impl Future<Output = ()> + Send;
}
