//! The control plane a daemon serves on its Unix socket, the features it mounts there,
//! and the composition root of their events: the bus it is handed, and the one function that routes them.

use std::sync::Arc;

use axum::Router;
use exn::ResultExt;
use komrade_control_api::RunId;
use komrade_control_server::{ControlPlane, ControlServerConfiguration, ControlStreams};
use komrade_events::{Bus, ReceiveError, Subscription};
use komrade_review::{Checkout, ReviewEvent};
use komrade_review_server::{ReviewContext, ReviewEvents, ReviewServer};

/// What the fleet states, until the sessions feature does: the daemon and `komrade-dev` make it themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FleetEvent {
    /// The checkouts of the fleet, the whole set.
    CheckoutsChanged { checkouts: Vec<Checkout> },
}

/// Every event that the daemon's bus carries: what each feature states, under the feature's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureEvent {
    Fleet(FleetEvent),
    Review(ReviewEvent),
}

/// Why the control plane was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ControlError {
    /// The event bus gave no subscription, so no event would be routed.
    #[error("the event bus cannot be reached")]
    BusUnreachable,
    /// A feature could not be mounted on the control plane.
    #[error("the feature `{feature}` could not be mounted")]
    NotMounted { feature: &'static str },
}

/// The control plane of a daemon: the features it mounts, which it serves on its Unix socket alone.
///
/// The TCP listener has no authentication, and review holds my reviews, so no feature is served there.
pub struct Control {
    plane: ControlPlane,
}

/// A control plane that mounts no feature, with the default configuration.
impl Default for Control {
    fn default() -> Self {
        Self::new(ControlServerConfiguration::default())
    }
}

impl Control {
    /// A control plane that mounts no feature: a request to one is answered with `501 Not Implemented`.
    pub fn new(configuration: ControlServerConfiguration) -> Self {
        Self {
            plane: ControlPlane::new(configuration),
        }
    }

    /// A control plane that mounts review over `context`, with its events routed over `bus`.
    ///
    /// Review's events go on the bus, and every event of the bus is [routed](route) from the moment this returns:
    /// an event published after it reaches the feature that it is routed to.
    ///
    /// # Errors
    ///
    /// [`ControlError::BusUnreachable`] when the bus gives no subscription,
    /// and [`ControlError::NotMounted`] when review cannot be mounted.
    pub async fn with_review<C, B>(
        configuration: ControlServerConfiguration,
        context: C,
        bus: B,
    ) -> exn::Result<Self, ControlError>
    where
        C: ReviewContext,
        B: Bus<Event = FeatureEvent>,
    {
        let bus = Arc::new(bus);
        let subscription = bus
            .subscribe()
            .await
            .or_raise(|| ControlError::BusUnreachable)?;
        let run = RunId::from_random_bits(rand::random());
        let (review, events) = ReviewServer::start(context, run);
        let mut plane = ControlPlane::new(configuration);
        plane
            .mount(review.clone())
            .or_raise(|| ControlError::NotMounted { feature: "review" })?;
        tokio::spawn(put_on_bus(events, Arc::clone(&bus)));
        tokio::spawn(follow_bus(subscription, review));
        Ok(Self { plane })
    }

    /// The routes of the mounted features, for the router of the Unix socket, and what ends their live streams.
    pub(crate) fn into_router(self) -> (Router, ControlStreams) {
        self.plane.into_router()
    }
}

/// Which input of which feature each event becomes.
///
/// It names every event: a new one does not compile until it is routed here, even when it goes nowhere.
fn route(event: FeatureEvent, review: &ReviewServer) {
    match event {
        FeatureEvent::Fleet(FleetEvent::CheckoutsChanged { checkouts }) => {
            review.checkouts_changed(checkouts);
        }
        // For whoever comes: the factory of a change, a notification.
        FeatureEvent::Review(
            ReviewEvent::ChangeAppeared { .. }
            | ReviewEvent::ChangeMoved { .. }
            | ReviewEvent::PullRequestChanged { .. }
            | ReviewEvent::ChangeLeft { .. },
        ) => {}
    }
}

/// Puts every event of review on the bus, until review is gone.
async fn put_on_bus<B: Bus<Event = FeatureEvent>>(mut events: ReviewEvents, bus: Arc<B>) {
    while let Some(event) = events.next().await {
        if let Err(error) = bus.publish(FeatureEvent::Review(event)).await {
            tracing::warn!(error = ?error, "an event of review did not reach the bus");
        }
    }
}

/// Routes every event of the bus, until the bus is gone.
async fn follow_bus<S: Subscription<Event = FeatureEvent>>(
    mut subscription: S,
    review: ReviewServer,
) {
    loop {
        match subscription.next().await {
            Ok(event) => route(event, &review),
            Err(error) => match &*error {
                ReceiveError::Missed { .. } => {
                    tracing::warn!(error = ?error, "the routing of events fell behind the bus");
                }
                ReceiveError::Ended => return,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use komrade_control_api::StreamMessage;
    use komrade_control_client::{ControlClient, ControlClientConfiguration};
    use komrade_events::MemoryBus;
    use komrade_kernel::MachineName;
    use komrade_review::{
        BranchName, CheckoutState, CommitId, DiffState, LocalChange, ReviewEvent,
    };
    use komrade_review_client::{Reason, ReviewClient};
    use komrade_review_memory::{MemoryFeed, MemoryLocalChanges};
    use tokio::net::UnixListener;

    use super::*;

    /// Git's side with one worktree, and no forge.
    struct Memory {
        local_changes: MemoryLocalChanges,
        forges: BTreeMap<String, MemoryFeed>,
    }

    impl ReviewContext for Memory {
        type LocalChanges = MemoryLocalChanges;
        type Forge = MemoryFeed;

        fn local_changes(&self) -> &MemoryLocalChanges {
            &self.local_changes
        }

        fn forges(&self) -> &BTreeMap<String, MemoryFeed> {
            &self.forges
        }
    }

    fn checkout() -> Checkout {
        Checkout {
            machine: MachineName::new("laptop").unwrap(),
            worktree: "/work/one".into(),
            repository: "example.com/acme/widgets".parse().unwrap(),
            branch: BranchName::new("feature/one").unwrap(),
            project: None,
            session: None,
            started_from: None,
        }
    }

    #[tokio::test]
    async fn the_fleets_checkouts_on_the_bus_reach_review_and_its_events_come_back_on_it() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let memory = Memory {
            local_changes: MemoryLocalChanges::new([LocalChange {
                checkout: checkout().id(),
                state: CheckoutState {
                    base: BranchName::new("main").unwrap(),
                    head_commit: CommitId::new(&"1".repeat(40)).unwrap(),
                    ahead: 1,
                    unpushed: 1,
                    uncommitted: false,
                    diff: DiffState::new("d1ff").unwrap(),
                },
            }]),
            forges: BTreeMap::new(),
        };
        let bus = MemoryBus::default();
        let mut heard = bus.subscribe().await.unwrap();
        let control =
            Control::with_review(ControlServerConfiguration::default(), memory, bus.clone())
                .await
                .unwrap();
        let (router, _streams) = control.into_router();
        let listener = UnixListener::bind(&socket).unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let client =
            ReviewClient::new(ControlClient::new(ControlClientConfiguration::new(socket)).unwrap());
        let mut stream = client.follow().await.unwrap();
        let StreamMessage::Snapshot(snapshot) = stream.next().await.unwrap() else {
            panic!("the stream starts with a snapshot");
        };
        let mut inbox = snapshot.state;

        let checkouts_changed = FeatureEvent::Fleet(FleetEvent::CheckoutsChanged {
            checkouts: vec![checkout()],
        });
        bus.publish(checkouts_changed.clone()).await.unwrap();

        while inbox.repositories.is_empty() {
            let StreamMessage::Change(change) = stream.next().await.unwrap() else {
                panic!("only changes follow the snapshot");
            };
            inbox.apply(change.change);
        }
        let entry = &inbox.repositories[0].stacks[0];
        assert_eq!(
            (entry.branch.as_str(), entry.reason),
            ("feature/one", Reason::Mine)
        );
        assert_eq!(heard.next().await.unwrap(), checkouts_changed);
        assert_eq!(
            heard.next().await.unwrap(),
            FeatureEvent::Review(ReviewEvent::ChangeAppeared {
                change: checkout().change()
            })
        );
    }
}
