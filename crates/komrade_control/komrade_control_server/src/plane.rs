//! The features that a control server serves, and the kinds of subject of each, behind shapes that know no feature.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Bytes;
use axum::extract::ws::WebSocket;
use komrade_control_api::{
    Actor, AnyOperation, ByteSubject, Feature, RequestError, RequestedOperation, Subject,
};
use serde::de::DeserializeOwned;

use crate::byte_stream;
use crate::feature::{MayFollow, MeIs, Outcome, Reply};
use crate::proof::{AnyProofs, NoProofs, Proofs};
use crate::server::Ending;
use crate::stream::{self, FeatureStream, StreamContext, SubjectStream};
use crate::{
    ByteSubjectServer, ControlServerConfiguration, FeatureServer, MountError, MountSubjectError,
    SubjectServer,
};

/// Mounted kinds of subject, each under the name of its feature and its kind.
pub(crate) type Kinds = BTreeMap<(&'static str, &'static str), Arc<dyn MountedKind>>;

/// The features that a control server serves, and what it is configured with.
///
/// The daemon mounts each feature once, with each kind of subject that the feature serves a stream of,
/// and hands the plane to [`ControlServer::start`](crate::ControlServer::start).
/// A request to a feature or to a kind of subject that is not mounted is answered with `501 Not Implemented`.
///
/// ```
/// use komrade_control_server::{ControlPlane, ControlServerConfiguration};
///
/// let plane = ControlPlane::new(ControlServerConfiguration::default());
/// assert_eq!(plane.features().count(), 0);
/// ```
pub struct ControlPlane {
    pub(crate) configuration: ControlServerConfiguration,
    pub(crate) features: BTreeMap<&'static str, Arc<dyn Mounted>>,
    /// The kinds of subject that are mounted, each under the name of its feature and its kind.
    pub(crate) subjects: Kinds,
    /// The kinds of subject whose bytes are mounted, in the same way.
    pub(crate) byte_subjects: Kinds,
    pub(crate) proofs: Arc<dyn AnyProofs>,
}

impl ControlPlane {
    /// A plane that serves no feature yet.
    pub fn new(configuration: ControlServerConfiguration) -> Self {
        Self {
            configuration,
            features: BTreeMap::new(),
            subjects: BTreeMap::new(),
            byte_subjects: BTreeMap::new(),
            proofs: Arc::new(NoProofs),
        }
    }

    /// Has `proofs` say who shows a token, in place of what did before. Until then every request with one is refused.
    pub fn prove_with(&mut self, proofs: impl Proofs) {
        self.proofs = Arc::new(proofs);
    }

    /// Mounts `feature`, under the [name](Feature::NAME) of its feature.
    ///
    /// # Errors
    ///
    /// [`MountError::Taken`] when a feature of that name is mounted already,
    /// and [`MountError::Malformed`] when the name is no segment of a path.
    pub fn mount<F: FeatureServer>(&mut self, feature: F) -> Result<(), MountError> {
        let name = <F::Feature as Feature>::NAME;
        if !is_segment(name) {
            return Err(MountError::Malformed { feature: name });
        }
        if self.features.contains_key(name) {
            return Err(MountError::Taken { feature: name });
        }
        let mounted = MountedFeature {
            feature,
            followers: Mutex::new(0),
        };
        self.features.insert(name, Arc::new(mounted));
        Ok(())
    }

    /// Mounts the streams of one kind of subject, under the name of its feature and its
    /// [kind](Subject::KIND): `GET /api/<feature>/subjects/<kind>/stream`.
    ///
    /// A feature mounts each kind of subject it serves, next to [itself](Self::mount).
    ///
    /// # Errors
    ///
    /// [`MountSubjectError::Taken`] when that kind of that feature is mounted already,
    /// and [`MountSubjectError::Malformed`] when the name of the feature or the kind is no segment of a path.
    pub fn mount_subject<S: SubjectServer>(
        &mut self,
        subjects: S,
    ) -> Result<(), MountSubjectError> {
        let mounted = MountedSubjects {
            server: subjects,
            followers: Mutex::new(BTreeMap::new()),
        };
        mount_kind(
            &mut self.subjects,
            <<S::Subject as Subject>::Feature as Feature>::NAME,
            <S::Subject as Subject>::KIND,
            mounted,
        )
    }

    /// Mounts the bytes of one kind of subject, under the name of its feature and its
    /// [kind](ByteSubject::KIND): `GET /api/<feature>/subjects/<kind>/bytes`.
    ///
    /// # Errors
    ///
    /// As [`mount_subject`](Self::mount_subject) says, among the kinds that are mounted with their bytes.
    pub fn mount_byte_subject<S: ByteSubjectServer>(
        &mut self,
        subjects: S,
    ) -> Result<(), MountSubjectError> {
        mount_kind(
            &mut self.byte_subjects,
            <<S::Subject as ByteSubject>::Feature as Feature>::NAME,
            <S::Subject as ByteSubject>::KIND,
            MountedByteSubjects { server: subjects },
        )
    }

    /// The names of the features it serves.
    pub fn features(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.features.keys().copied()
    }

    /// The kinds of subject it serves the streams of, each with the name of its feature first.
    pub fn subjects(&self) -> impl Iterator<Item = (&'static str, &'static str)> + '_ {
        self.subjects.keys().copied()
    }
}

/// Adds `mounted` to `kinds`, under the name of its feature and its kind.
fn mount_kind(
    kinds: &mut Kinds,
    feature: &'static str,
    kind: &'static str,
    mounted: impl MountedKind + 'static,
) -> Result<(), MountSubjectError> {
    if !is_segment(feature) || !is_segment(kind) {
        return Err(MountSubjectError::Malformed { feature, kind });
    }
    if kinds.contains_key(&(feature, kind)) {
        return Err(MountSubjectError::Taken { feature, kind });
    }
    kinds.insert((feature, kind), Arc::new(mounted));
    Ok(())
}

/// Whether `name` is one segment of a path: lowercase letters, digits and `-`, and at least one.
fn is_segment(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// A boxed future, which a feature of any type returns behind [`Mounted`].
pub(crate) type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What the server answers a request to a feature with.
pub(crate) enum Answer {
    Reply(Reply),
    Refused(RequestError),
}

/// A mounted feature, of whichever type.
pub(crate) trait Mounted: Send + Sync {
    /// Reads the body of a request of `actor` as an operation of the feature, and carries it out.
    fn answer(&self, actor: Actor, body: Bytes, ending: Ending) -> Boxed<'_, Answer>;

    /// Who counts as me for the feature.
    fn me_is(&self) -> MeIs;

    /// Refuses an `actor` whom the live state of the feature is not for.
    fn admit(&self, actor: &Actor) -> Result<(), RequestError>;

    /// Serves the live stream of one follower over `socket`, until one side ends it.
    fn follow(self: Arc<Self>, socket: WebSocket, context: StreamContext) -> Boxed<'static, ()>;
}

/// A feature with the count of its followers.
pub(crate) struct MountedFeature<F> {
    pub(crate) feature: F,
    followers: Mutex<usize>,
}

impl<F: FeatureServer> MountedFeature<F> {
    /// A follower arrived. It counts until the returned guard is dropped.
    pub(crate) fn arrive(self: &Arc<Self>) -> Counted<F> {
        self.count(|followers| followers + 1);
        Counted {
            mounted: Arc::clone(self),
        }
    }

    /// Changes the count, and tells the feature while it holds the count, so the feature hears in order.
    fn count(&self, change: impl FnOnce(usize) -> usize) {
        let mut followers = self
            .followers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *followers = change(*followers);
        self.feature.followers_changed(*followers);
    }
}

/// One follower, which counts while it lives.
pub(crate) struct Counted<F: FeatureServer> {
    mounted: Arc<MountedFeature<F>>,
}

impl<F: FeatureServer> Drop for Counted<F> {
    fn drop(&mut self) {
        self.mounted.count(|followers| followers.saturating_sub(1));
    }
}

impl<F: FeatureServer> Mounted for MountedFeature<F> {
    fn answer(&self, actor: Actor, body: Bytes, ending: Ending) -> Boxed<'_, Answer> {
        Box::pin(async move {
            let feature = <F::Feature as Feature>::NAME;
            let unreadable = |error: serde_json::Error| {
                Answer::Refused(RequestError::Unreadable {
                    reason: error.to_string(),
                })
            };
            let requested = match serde_json::from_slice::<RequestedOperation>(&body) {
                Ok(requested) => requested,
                Err(error) => return unreadable(error),
            };
            let names = <<F::Feature as Feature>::Operation as AnyOperation>::NAMES;
            if !names.contains(&requested.operation.as_str()) {
                return Answer::Refused(RequestError::NotServed {
                    feature: feature.to_owned(),
                    operation: Some(requested.operation),
                    subject: None,
                });
            }
            let unavailable = || {
                Answer::Refused(RequestError::Unavailable {
                    feature: feature.to_owned(),
                })
            };
            let operation = match serde_json::from_slice(&body) {
                Ok(operation) => operation,
                Err(error) => return unreadable(error),
            };
            let when_stopped = self.feature.when_stopped(&operation);
            let carried_out = async {
                if self.feature.publisher().is_closed() {
                    self.feature.carry_out_closed(actor, operation).await
                } else {
                    self.feature.carry_out(actor, operation).await
                }
            };
            let reply = tokio::select! {
                biased;
                reply = carried_out => reply,
                () = ending.of(when_stopped) => return unavailable(),
            };
            match reply {
                Reply(Outcome::Unavailable) => unavailable(),
                reply => Answer::Reply(reply),
            }
        })
    }

    fn me_is(&self) -> MeIs {
        self.feature.me_is()
    }

    fn admit(&self, actor: &Actor) -> Result<(), RequestError> {
        admitted::<F::Feature>(self.feature.may_follow(actor))
    }

    fn follow(self: Arc<Self>, socket: WebSocket, context: StreamContext) -> Boxed<'static, ()> {
        Box::pin(stream::serve(FeatureStream(self), socket, context))
    }
}

fn admitted<F: Feature>(may_follow: MayFollow) -> Result<(), RequestError> {
    match may_follow {
        MayFollow::Yes => Ok(()),
        MayFollow::No => Err(RequestError::NotAllowed {
            feature: F::NAME.to_owned(),
        }),
    }
}

/// Reads `query` as the name of a subject of the kind `kind`.
fn read_name<N: DeserializeOwned>(kind: &str, query: &str) -> Result<N, RequestError> {
    serde_urlencoded::from_str(query).map_err(|error| RequestError::Unreadable {
        reason: format!("the query names no subject of the kind `{kind}`: {error}"),
    })
}

/// The stream of one subject, which is served once its request has become a WebSocket.
pub(crate) type Opening = Box<dyn FnOnce(WebSocket, StreamContext) -> Boxed<'static, ()> + Send>;

/// The mounted streams of one kind of subject, of whichever type.
pub(crate) trait MountedKind: Send + Sync {
    /// Reads `query` as the name of a subject of the kind, and returns what serves the stream of `actor`, a follower of it.
    fn open(self: Arc<Self>, actor: &Actor, query: &str) -> Result<Opening, RequestError>;
}

/// One kind of subject, with the count of the followers of each subject that has any.
pub(crate) struct MountedSubjects<S: SubjectServer> {
    pub(crate) server: S,
    followers: Mutex<BTreeMap<<S::Subject as Subject>::Name, usize>>,
}

impl<S: SubjectServer> MountedSubjects<S> {
    /// A follower of `subject` arrived. It counts until the returned guard is dropped.
    pub(crate) fn arrive(
        self: &Arc<Self>,
        subject: &<S::Subject as Subject>::Name,
    ) -> CountedSubject<S> {
        self.count(subject, |followers| followers + 1);
        CountedSubject {
            mounted: Arc::clone(self),
            subject: subject.clone(),
        }
    }

    /// Changes the count of `subject`, and tells the feature while it holds the counts, so the feature hears in
    /// order.
    fn count(&self, subject: &<S::Subject as Subject>::Name, change: impl FnOnce(usize) -> usize) {
        let mut counts = self
            .followers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let followers = change(counts.get(subject).copied().unwrap_or(0));
        if followers == 0 {
            counts.remove(subject);
        } else {
            counts.insert(subject.clone(), followers);
        }
        self.server.followers_changed(subject, followers);
    }
}

/// One follower of one subject, which counts while it lives.
pub(crate) struct CountedSubject<S: SubjectServer> {
    mounted: Arc<MountedSubjects<S>>,
    subject: <S::Subject as Subject>::Name,
}

impl<S: SubjectServer> Drop for CountedSubject<S> {
    fn drop(&mut self) {
        self.mounted
            .count(&self.subject, |followers| followers.saturating_sub(1));
    }
}

impl<S: SubjectServer> MountedKind for MountedSubjects<S> {
    fn open(self: Arc<Self>, actor: &Actor, query: &str) -> Result<Opening, RequestError> {
        admitted::<<S::Subject as Subject>::Feature>(self.server.may_follow(actor))?;
        let subject = read_name(<S::Subject as Subject>::KIND, query)?;
        Ok(Box::new(move |socket, context| {
            let stream = SubjectStream {
                mounted: self,
                subject,
            };
            Box::pin(stream::serve(stream, socket, context))
        }))
    }
}

/// One kind of subject with bytes. Each follower has an attach of its own, so there is nothing to count.
struct MountedByteSubjects<S> {
    server: S,
}

impl<S: ByteSubjectServer> MountedKind for MountedByteSubjects<S> {
    fn open(self: Arc<Self>, _: &Actor, query: &str) -> Result<Opening, RequestError> {
        let subject = read_name(<S::Subject as ByteSubject>::KIND, query)?;
        Ok(Box::new(move |socket, context| {
            Box::pin(async move {
                byte_stream::serve(&self.server, &subject, socket, context).await;
            })
        }))
    }
}
