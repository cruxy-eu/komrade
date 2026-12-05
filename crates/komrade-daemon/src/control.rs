//! The control plane a daemon serves on its Unix socket, the features it mounts there,
//! and the composition root of their events: the bus it is handed, and the one function that routes them.

use std::sync::Arc;

use axum::Router;
use exn::ResultExt;
use komrade_control_api::RunId;
use komrade_control_server::{ControlPlane, ControlServerConfiguration, ControlStreams};
use komrade_events::{Bus, ReceiveError, Subscription};
use komrade_review::ReviewEvent;
use komrade_review_server::{ReviewContext, ReviewEvents, ReviewServer};

/// Every event that the daemon's bus carries: what each feature states, under the feature's name.
///
/// Review is the one feature that states any today.
/// What review shows comes to it through its own contracts, a source of rows and the feeds of forges, and not over the bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureEvent {
    Review(ReviewEvent),
}

/// Why the control plane was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ControlError {
    /// The event bus gave no subscription, so no event would be routed.
    #[error("the event bus cannot be reached")]
    BusUnreachable,
    /// A feature, or the streams of its subjects, could not be mounted on the control plane.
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

    /// A control plane that mounts review over `context`, with the stream of each of its changes,
    /// and with its events routed over `bus`.
    ///
    /// Review's events go on the bus, and every event of the bus is [routed](route) from the moment this returns.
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
        let not_mounted = || ControlError::NotMounted { feature: "review" };
        let mut plane = ControlPlane::new(configuration);
        plane.mount(review.clone()).or_raise(not_mounted)?;
        plane.mount_subject(review).or_raise(not_mounted)?;
        tokio::spawn(put_on_bus(events, Arc::clone(&bus)));
        tokio::spawn(follow_bus(subscription));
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
fn route(event: FeatureEvent) {
    match event {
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
async fn follow_bus<S: Subscription<Event = FeatureEvent>>(mut subscription: S) {
    loop {
        match subscription.next().await {
            Ok(event) => route(event),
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
    use std::path::PathBuf;

    use chrono::TimeZone;
    use komrade_control_api::StreamMessage;
    use komrade_control_client::{ControlClient, ControlClientConfiguration};
    use komrade_events::MemoryBus;
    use komrade_review::{
        Attachment, BranchName, ChangeId, ForgeHost, RowId, RowsStated, SourceId, StatedRow,
    };
    use komrade_review_client::{ChangeName, ReviewClient};
    use komrade_review_memory::{MemoryClones, MemoryFeed, MemoryRows};
    use komrade_review_server::Titled;
    use tokio::net::UnixListener;

    use super::*;

    const WIDGETS: &str = "example.com/acme/widgets";
    const BRANCH: &str = "feature/one";
    const ROW: &str = "worktree:/work/widgets/one";

    /// One source of rows and no forge, in memory.
    struct Memory {
        row_sources: BTreeMap<SourceId, Titled<MemoryRows>>,
        forges: BTreeMap<ForgeHost, Titled<MemoryFeed>>,
        clones: MemoryClones,
    }

    impl ReviewContext for Memory {
        type Rows = MemoryRows;
        type Forge = MemoryFeed;
        type Clones = MemoryClones;

        fn clones(&self) -> &MemoryClones {
            &self.clones
        }

        fn row_sources(&self) -> &BTreeMap<SourceId, Titled<MemoryRows>> {
            &self.row_sources
        }

        fn forges(&self) -> &BTreeMap<ForgeHost, Titled<MemoryFeed>> {
            &self.forges
        }
    }

    /// The change of [`BRANCH`] of `widgets`.
    fn change() -> ChangeId {
        ChangeId {
            repository: WIDGETS.parse().unwrap(),
            branch: BranchName::new(BRANCH).unwrap(),
        }
    }

    #[tokio::test]
    async fn a_follower_gets_the_rows_of_the_source_and_a_change_of_them_and_review_s_events_go_on_the_bus()
     {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let worktree = StatedRow {
            attachments: vec![
                Attachment::Worktree {
                    path: PathBuf::from("/work/widgets/one"),
                },
                Attachment::Branch {
                    change: change(),
                    base: None,
                },
            ],
            ..StatedRow::new(RowId::new(ROW), "one")
        };
        let rows = MemoryRows::new(RowsStated {
            as_of: chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap(),
            rows: vec![worktree],
        });
        let memory = Memory {
            row_sources: BTreeMap::from([(
                SourceId::new("sessions"),
                Titled::new("Sessions", rows),
            )]),
            forges: BTreeMap::new(),
            clones: MemoryClones::default(),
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
        while inbox.groups.is_empty() {
            let StreamMessage::Change(change) = stream.next().await.unwrap() else {
                panic!("only changes follow the snapshot");
            };
            inbox.apply(change.change);
        }

        assert_eq!(inbox.groups[0].rows[0].id, ROW);
        assert_eq!(
            heard.next().await.unwrap(),
            FeatureEvent::Review(ReviewEvent::ChangeAppeared { change: change() })
        );

        let name = ChangeName {
            repository: WIDGETS.parse().unwrap(),
            branch: BRANCH.to_owned(),
        };
        let mut of_the_change = client.follow_change(&name).await.unwrap();
        let StreamMessage::Snapshot(snapshot) = of_the_change.next().await.unwrap() else {
            panic!("the stream of a change starts with a snapshot");
        };
        assert_eq!(snapshot.state.summary.pull_request, None);
    }
}
