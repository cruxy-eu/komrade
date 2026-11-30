//! The features that a control server serves, each behind one shape that knows no feature.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Bytes;
use axum::extract::ws::WebSocket;
use komrade_control_api::{AnyOperation, Feature, RequestError, RequestedOperation};

use crate::feature::{Outcome, Reply};
use crate::stream::{self, StreamContext};
use crate::{ControlServerConfiguration, FeatureServer, MountError};

/// The features that a control server serves, and what it is configured with.
///
/// The daemon mounts each feature once, and hands the plane to [`ControlServer::start`](crate::ControlServer::start).
/// A request to a feature that is not mounted is answered with `501 Not Implemented`.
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
}

impl ControlPlane {
    /// A plane that serves no feature yet.
    pub fn new(configuration: ControlServerConfiguration) -> Self {
        Self {
            configuration,
            features: BTreeMap::new(),
        }
    }

    /// Mounts `feature`, under the [name](Feature::NAME) of its feature.
    ///
    /// # Errors
    ///
    /// [`MountError::Taken`] when a feature of that name is mounted already,
    /// and [`MountError::Malformed`] when the name is no segment of a path.
    pub fn mount<F: FeatureServer>(&mut self, feature: F) -> Result<(), MountError> {
        let name = <F::Feature as Feature>::NAME;
        let well_formed = !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if !well_formed {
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

    /// The names of the features it serves.
    pub fn features(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.features.keys().copied()
    }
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
    /// Reads the body of a request as an operation of the feature, and carries it out.
    fn answer(&self, body: Bytes) -> Boxed<'_, Answer>;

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
    fn answer(&self, body: Bytes) -> Boxed<'_, Answer> {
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
                });
            }
            match serde_json::from_slice(&body) {
                Ok(operation) => match self.feature.carry_out(operation).await {
                    Reply(Outcome::Unavailable) => Answer::Refused(RequestError::Unavailable {
                        feature: feature.to_owned(),
                    }),
                    reply => Answer::Reply(reply),
                },
                Err(error) => unreadable(error),
            }
        })
    }

    fn follow(self: Arc<Self>, socket: WebSocket, context: StreamContext) -> Boxed<'static, ()> {
        Box::pin(stream::serve(self, socket, context))
    }
}
