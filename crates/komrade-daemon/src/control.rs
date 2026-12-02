//! The control plane a daemon serves on its Unix socket, the features it mounts there,
//! and the composition root of their events: the bus it is handed, and the one function that routes them.

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use chrono::{DateTime, Utc};
use exn::ResultExt;
use komrade_control_api::RunId;
use komrade_control_server::{ControlPlane, ControlServerConfiguration, ControlStreams};
use komrade_events::{Bus, ReceiveError, Subscription};
use komrade_kernel::{Repository, SessionId};
use komrade_review::{BranchName, Checkout, ProjectLabel, ReviewEvent};
use komrade_review_server::{ReviewContext, ReviewEvents, ReviewServer};

/// What the sessions in tmux state, until a sessions feature crate does:
/// [`CheckoutReporter`](crate::CheckoutReporter) states it for `komrade daemon`, and `komrade-dev` states its seeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionsEvent {
    /// Every worktree of this machine that has a branch of a repository checked out, as they were at `as_of`.
    ///
    /// It is the whole set, so it can be taken twice,
    /// and whoever takes it leaves out a set that is older than the one it holds.
    CheckoutsChanged {
        as_of: DateTime<Utc>,
        checkouts: Vec<SessionCheckout>,
    },
}

/// A worktree with a branch of a repository checked out, in the words of the sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCheckout {
    pub worktree: PathBuf,
    /// The repository that the remote of its clone names.
    pub repository: Repository,
    pub branch: String,
    /// What the worktree is called in its project, when it is in one.
    pub project: Option<String>,
    /// The sessions that live in it.
    pub sessions: Vec<SessionId>,
    /// The branch a session of it was started from, when one is known.
    pub started_from: Option<String>,
}

/// Every event that the daemon's bus carries: what each feature states, under the feature's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureEvent {
    Sessions(SessionsEvent),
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
        FeatureEvent::Sessions(SessionsEvent::CheckoutsChanged { as_of, checkouts }) => {
            review.checkouts_changed(as_of, checkouts.into_iter().filter_map(checkout).collect());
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

/// Review's checkout of a session's worktree. A branch that is no branch name is no checkout.
fn checkout(checkout: SessionCheckout) -> Option<Checkout> {
    let branch = match BranchName::new(&checkout.branch) {
        Ok(branch) => branch,
        Err(error) => {
            tracing::warn!(worktree = %checkout.worktree.display(), %error, "a session's branch is no checkout");
            return None;
        }
    };
    Some(Checkout {
        worktree: checkout.worktree,
        repository: checkout.repository,
        branch,
        project: checkout.project.as_deref().map(ProjectLabel::new),
        sessions: checkout.sessions,
        started_from: checkout
            .started_from
            .and_then(|started_from| BranchName::new(&started_from).ok()),
    })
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

    use chrono::TimeZone;
    use komrade_control_api::StreamMessage;
    use komrade_control_client::{ControlClient, ControlClientConfiguration};
    use komrade_events::MemoryBus;
    use komrade_review::{
        ChangeId, Checks, CommitId, Concern, FetchSource, ForgeHost, PullRequestNumber,
        PullRequestSummary,
    };
    use komrade_review_client::ReviewClient;
    use komrade_review_memory::MemoryFeed;
    use tokio::net::UnixListener;

    use super::*;

    const WIDGETS: &str = "example.com/acme/widgets";
    const BRANCH: &str = "feature/one";
    const NUMBER: u64 = 1;
    const SESSION: &str = "a1b2c3d4";

    /// One forge in memory.
    struct Memory {
        forges: BTreeMap<ForgeHost, MemoryFeed>,
    }

    impl ReviewContext for Memory {
        type Forge = MemoryFeed;

        fn forges(&self) -> &BTreeMap<ForgeHost, MemoryFeed> {
            &self.forges
        }
    }

    fn nine_o_clock() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
    }

    /// The worktree of the session [`SESSION`], which has `branch` of `widgets` checked out.
    fn session_checkout(branch: &str) -> SessionCheckout {
        SessionCheckout {
            worktree: PathBuf::from("/work/widgets/one"),
            repository: WIDGETS.parse().unwrap(),
            branch: branch.to_owned(),
            project: Some("acme/widgets/one".to_owned()),
            sessions: vec![SessionId::from(SESSION)],
            started_from: Some("main".to_owned()),
        }
    }

    /// An open pull request of `widgets` that I opened, from [`BRANCH`].
    fn pull_request() -> PullRequestSummary {
        PullRequestSummary {
            repository: WIDGETS.parse().unwrap(),
            number: PullRequestNumber::new(NUMBER).unwrap(),
            title: "the first change".into(),
            author: "someone".into(),
            draft: false,
            head: BranchName::new(BRANCH).unwrap(),
            head_commit: CommitId::new(&"1".repeat(40)).unwrap(),
            base: BranchName::new("main").unwrap(),
            from_fork: false,
            checks: Checks::default(),
            updated_at: nine_o_clock(),
            url: format!("https://{WIDGETS}/pull/{NUMBER}"),
            concern: Some(Concern::OpenedByMe),
            fetch: FetchSource {
                address: format!("https://{WIDGETS}.git"),
                head_ref: format!("refs/pull/{NUMBER}/head"),
            },
        }
    }

    #[tokio::test]
    async fn the_checkouts_on_the_bus_make_the_rows_and_review_s_events_go_on_the_bus() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let forge = ForgeHost::of(&pull_request().repository);
        let memory = Memory {
            forges: BTreeMap::from([(forge.clone(), MemoryFeed::new(forge, [pull_request()]))]),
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
        let stated = FeatureEvent::Sessions(SessionsEvent::CheckoutsChanged {
            as_of: nine_o_clock(),
            checkouts: vec![session_checkout(BRANCH)],
        });

        bus.publish(stated.clone()).await.unwrap();
        let mut stream = client.follow().await.unwrap();
        let StreamMessage::Snapshot(snapshot) = stream.next().await.unwrap() else {
            panic!("the stream starts with a snapshot");
        };
        let mut inbox = snapshot.state;
        let attached = |inbox: &komrade_review_client::Inbox| {
            let row = inbox.repositories.first()?.stacks.first()?;
            Some((row.branch.clone(), row.pull_request.as_ref()?.number))
        };
        while attached(&inbox).is_none() {
            let StreamMessage::Change(change) = stream.next().await.unwrap() else {
                panic!("only changes follow the snapshot");
            };
            inbox.apply(change.change);
        }

        assert_eq!(attached(&inbox), Some((BRANCH.to_owned(), NUMBER)));
        assert_eq!(heard.next().await.unwrap(), stated);
        assert_eq!(
            heard.next().await.unwrap(),
            FeatureEvent::Review(ReviewEvent::ChangeAppeared {
                change: ChangeId {
                    repository: WIDGETS.parse().unwrap(),
                    branch: BranchName::new(BRANCH).unwrap(),
                }
            })
        );
    }

    #[test]
    fn a_session_s_worktree_is_a_checkout_of_review_unless_its_branch_is_no_branch_name() {
        let mapped = checkout(session_checkout(BRANCH)).unwrap();

        assert_eq!(
            mapped,
            Checkout {
                worktree: PathBuf::from("/work/widgets/one"),
                repository: WIDGETS.parse().unwrap(),
                branch: BranchName::new(BRANCH).unwrap(),
                project: Some(ProjectLabel::new("acme/widgets/one")),
                sessions: vec![SessionId::from(SESSION)],
                started_from: Some(BranchName::new("main").unwrap()),
            }
        );
        assert_eq!(checkout(session_checkout("no branch")), None);
    }
}
