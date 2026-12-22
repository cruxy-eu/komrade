//! The control plane a daemon serves on its Unix socket, the features it mounts there,
//! and the composition root of their events: the bus it is handed, and the one function that routes them.

use std::sync::{Arc, OnceLock};

use axum::Router;
use exn::ResultExt;
use komrade_control_api::RunId;
use komrade_control_server::{ControlPlane, ControlServerConfiguration, ControlStreams};
use komrade_events::{Bus, ReceiveError, Subscription};
use komrade_fleet::FleetEvent;
use komrade_fleet_server::{FleetContext, FleetEvents, FleetServer};
use komrade_review::ReviewEvent;
use komrade_review_server::{ReviewContext, ReviewEvents, ReviewServer};
use komrade_sessions_api::Sessions;
use komrade_sessions_server::{SessionsContext, SessionsServer};
use komrade_workspaces::WorkspacesEvent;
use komrade_workspaces_api::Workspaces;
use komrade_workspaces_server::{WorkspacesContext, WorkspacesEvents, WorkspacesServer};

use crate::workspaces::hub_factories;

/// Every event that the daemon's bus carries: what each feature states, under the feature's name.
///
/// Review, the fleet and the workspaces state events today.
/// What review knows comes to it through contracts, a source of rows and the feeds of forges, and not over the bus.
/// The inbox hears review's events before they are put on the bus, in review's own task: the bus may drop one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureEvent {
    Review(ReviewEvent),
    Fleet(FleetEvent),
    Workspaces(Box<WorkspacesEvent>),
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
    /// The run of the daemon, which every feature it mounts states its live state in.
    run: RunId,
    /// The fleet, once it is mounted: the workspaces start with the factories that it knows.
    fleet: Option<FleetServer>,
    /// The workspaces, once they run: the events of the fleet are routed to them.
    workspaces: Arc<OnceLock<WorkspacesServer>>,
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
            run: RunId::from_random_bits(rand::random()),
            fleet: None,
            workspaces: Arc::default(),
        }
    }

    /// A control plane that mounts review over `context`, with the stream of the inbox for each head that counts
    /// and of each of its changes, and with its events routed over `bus`.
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
        let mut control = Self::new(configuration);
        let plane = &mut control.plane;
        let (review, events) = ReviewServer::start(context, control.run);
        let not_mounted = || ControlError::NotMounted { feature: "review" };
        plane.mount(review.clone()).or_raise(not_mounted)?;
        plane
            .mount_subject(review.inboxes())
            .or_raise(not_mounted)?;
        plane.mount_subject(review).or_raise(not_mounted)?;
        tokio::spawn(put_on_bus(events, Arc::clone(&bus)));
        tokio::spawn(follow_bus(subscription, Arc::clone(&control.workspaces)));
        Ok(control)
    }

    /// The same control plane, which also mounts the fleet over `context`, with its events put on `bus`: the bus
    /// that review's events go on, whose events are routed from when review was mounted.
    ///
    /// The fleet loads its directory as it starts, or makes it, with no factory, on the daemon's first start.
    ///
    /// # Errors
    ///
    /// [`ControlError::NotMounted`] when the fleet is mounted already.
    pub fn with_fleet<C, B>(mut self, context: C, bus: B) -> exn::Result<Self, ControlError>
    where
        C: FleetContext,
        B: Bus<Event = FeatureEvent>,
    {
        let (fleet, events) = FleetServer::start(context, self.run);
        self.plane
            .mount(fleet.clone())
            .or_raise(|| ControlError::NotMounted {
                feature: <komrade_fleet_api::Fleet as komrade_control_api::Feature>::NAME,
            })?;
        tokio::spawn(put_fleet_on_bus(events, bus));
        self.fleet = Some(fleet);
        Ok(self)
    }

    /// The same control plane, which also mounts the workspaces over `context`, with their events put on `bus`: the
    /// bus that the fleet's events go on, which tell the workspaces of each change of a factory.
    ///
    /// They start with every factory that this machine is the hub of, so the fleet is mounted first. When the fleet
    /// is not there, or cannot read its directory, the workspaces are mounted and say that they do not run: the
    /// daemon goes on without them.
    ///
    /// # Errors
    ///
    /// [`ControlError::NotMounted`] when the workspaces are mounted already.
    pub async fn with_workspaces<C, B>(
        mut self,
        context: C,
        bus: B,
    ) -> exn::Result<Self, ControlError>
    where
        C: WorkspacesContext,
        B: Bus<Event = FeatureEvent>,
    {
        let directory = match &self.fleet {
            Some(fleet) => fleet.directory().await,
            None => None,
        };
        let workspaces = if let Some(directory) = directory {
            let (workspaces, events) = WorkspacesServer::start(
                context,
                directory.this_machine().clone(),
                hub_factories(&directory),
                self.run,
            );
            tokio::spawn(put_workspaces_on_bus(events, bus));
            self.workspaces.get_or_init(|| workspaces).clone()
        } else {
            tracing::error!(
                "the workspaces do not run: which factories there are is not known, because the fleet does not run"
            );
            WorkspacesServer::unavailable()
        };
        self.plane
            .mount(workspaces)
            .or_raise(|| ControlError::NotMounted {
                feature: <Workspaces as komrade_control_api::Feature>::NAME,
            })?;
        Ok(self)
    }

    /// The same control plane, which also mounts the sessions over `sessions`.
    ///
    /// The sessions state no event yet, so nothing of them goes on the bus.
    ///
    /// # Errors
    ///
    /// [`ControlError::NotMounted`] when the sessions are mounted already.
    pub fn with_sessions<C: SessionsContext>(
        mut self,
        sessions: C,
    ) -> exn::Result<Self, ControlError> {
        let not_mounted = || ControlError::NotMounted {
            feature: <Sessions as komrade_control_api::Feature>::NAME,
        };
        self.plane
            .mount(SessionsServer::new(sessions, self.run))
            .or_raise(not_mounted)?;
        Ok(self)
    }

    /// The routes of the mounted features, for the router of the Unix socket, and what ends their live streams.
    pub(crate) fn into_router(self) -> (Router, ControlStreams) {
        self.plane.into_router()
    }
}

/// Which input of which feature each event becomes.
///
/// It names every event: a new one does not compile until it is routed here, even when it goes nowhere.
fn route(event: FeatureEvent, workspaces: Option<&WorkspacesServer>) {
    match event {
        // For whoever comes: the factory of a change, a notification.
        FeatureEvent::Review(
            ReviewEvent::ChangeAppeared { .. }
            | ReviewEvent::ChangeMoved { .. }
            | ReviewEvent::PullRequestChanged { .. }
            | ReviewEvent::PullRequestMerged { .. }
            | ReviewEvent::BaseChanged { .. }
            | ReviewEvent::ChangeLeft { .. }
            | ReviewEvent::ForgeStatusChanged { .. }
            | ReviewEvent::HeadFetched { .. }
            | ReviewEvent::ChangeRead { .. }
            | ReviewEvent::ChangeMarkedUnread { .. },
        ) => {}
        FeatureEvent::Fleet(FleetEvent::DirectoryStated { directory }) => {
            if let Some(workspaces) = workspaces {
                workspaces.state_factories(hub_factories(&directory));
            }
        }
        // For whoever tells me of it: the workspaces take the directory whole, so that a lost event is made up for.
        FeatureEvent::Fleet(
            FleetEvent::FactoryDeclared { .. }
            | FleetEvent::FactoryChanged { .. }
            | FleetEvent::FactoryRemoved { .. },
        ) => {}
        // For the sessions, which start in a workspace that was made and end with it, and for the rows of the inbox.
        FeatureEvent::Workspaces(event) => match *event {
            WorkspacesEvent::WorkspacePlaced { .. }
            | WorkspacesEvent::WorkspaceMade { .. }
            | WorkspacesEvent::WorkspaceArchived { .. }
            | WorkspacesEvent::WorkspaceRemoved { .. }
            | WorkspacesEvent::TreeStated { .. } => {}
        },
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

/// Puts every event of the fleet on the bus, until the fleet is gone.
async fn put_fleet_on_bus<B: Bus<Event = FeatureEvent>>(mut events: FleetEvents, bus: B) {
    while let Some(event) = events.next().await {
        if let Err(error) = bus.publish(FeatureEvent::Fleet(event)).await {
            tracing::warn!(error = ?error, "an event of the fleet did not reach the bus");
        }
    }
}

/// Puts every event of the workspaces on the bus, until they are gone.
async fn put_workspaces_on_bus<B: Bus<Event = FeatureEvent>>(mut events: WorkspacesEvents, bus: B) {
    while let Some(event) = events.next().await {
        if let Err(error) = bus.publish(FeatureEvent::Workspaces(Box::new(event))).await {
            tracing::warn!(error = ?error, "an event of the workspaces did not reach the bus");
        }
    }
}

/// Routes every event of the bus, until the bus is gone: to the `workspaces` from when they run.
async fn follow_bus<S: Subscription<Event = FeatureEvent>>(
    mut subscription: S,
    workspaces: Arc<OnceLock<WorkspacesServer>>,
) {
    loop {
        match subscription.next().await {
            Ok(event) => route(event, workspaces.get()),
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
    use std::path::{Path, PathBuf};

    use chrono::TimeZone;
    use komrade_archive_sqlite::SqliteArchive;
    use komrade_control_api::StreamMessage;
    use komrade_control_client::{ControlClient, ControlClientConfiguration};
    use komrade_events::MemoryBus;
    use komrade_review::{
        BranchName, ChangeId, Checks, CommitId, FetchSource, ForgeHost, PullRequestNumber,
        PullRequestSummary, ReviewStores, SourceId, Timestamp,
    };
    use komrade_review_client::{self as wire, ChangeName, ReviewClient};
    use komrade_review_inbox::{Attachment, RowId, RowsStated, StatedRow};
    use komrade_review_memory::{MemoryClones, MemoryFeed, MemoryRows, MemoryStores};
    use komrade_review_server::Titled;
    use tokio::net::UnixListener;

    use super::*;

    const FORGE: &str = "example.com";
    const WIDGETS: &str = "example.com/acme/widgets";
    const BRANCH: &str = "feature/one";
    const ROW: &str = "worktree:/work/widgets/one";
    const NUMBER: u64 = 1;
    const HEAD: &str = "1111111111111111111111111111111111111111";

    /// One source of rows, the forges of the test and clones, in memory, over the stores `S`.
    struct Memory<S> {
        row_sources: BTreeMap<SourceId, Titled<MemoryRows>>,
        forges: BTreeMap<ForgeHost, Titled<MemoryFeed>>,
        clones: MemoryClones,
        stores: S,
    }

    impl<S: ReviewStores + 'static> ReviewContext for Memory<S> {
        type Rows = MemoryRows;
        type Forge = MemoryFeed;
        type Clones = MemoryClones;
        type Stores = S;

        fn clones(&self) -> &MemoryClones {
            &self.clones
        }

        fn stores(&self) -> &S {
            &self.stores
        }

        fn row_sources(&self) -> &BTreeMap<SourceId, Titled<MemoryRows>> {
            &self.row_sources
        }

        fn forges(&self) -> &BTreeMap<ForgeHost, Titled<MemoryFeed>> {
            &self.forges
        }
    }

    impl<S> Memory<S> {
        /// The worktree of [`BRANCH`] as the one row of the source `sessions`, and these forges, over `stores`.
        fn with_the_worktree(forges: impl IntoIterator<Item = MemoryFeed>, stores: S) -> Self {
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
                as_of: nine(),
                rows: vec![worktree],
            });
            Self {
                row_sources: BTreeMap::from([(
                    SourceId::new("sessions"),
                    Titled::new("Sessions", rows),
                )]),
                forges: forges
                    .into_iter()
                    .map(|feed| (forge(), Titled::new("Example", feed)))
                    .collect(),
                clones: MemoryClones::default(),
                stores,
            }
        }
    }

    fn nine() -> Timestamp {
        chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
    }

    fn forge() -> ForgeHost {
        ForgeHost::new(FORGE).unwrap()
    }

    /// The change of [`BRANCH`] of `widgets`.
    fn change() -> ChangeId {
        ChangeId {
            repository: WIDGETS.parse().unwrap(),
            branch: BranchName::new(BRANCH).unwrap(),
        }
    }

    /// The open pull request [`NUMBER`] of [`BRANCH`], at [`HEAD`].
    fn pull_request() -> PullRequestSummary {
        PullRequestSummary {
            repository: WIDGETS.parse().unwrap(),
            number: PullRequestNumber::new(NUMBER).unwrap(),
            title: format!("change {NUMBER}"),
            author: "someone".to_owned(),
            draft: false,
            head: BranchName::new(BRANCH).unwrap(),
            head_commit: CommitId::new(HEAD).unwrap(),
            base: BranchName::new("main").unwrap(),
            from_fork: false,
            checks: Checks::default(),
            updated_at: nine(),
            url: format!("https://{WIDGETS}/pull/{NUMBER}"),
            concern: None,
            fetch: FetchSource {
                address: format!("https://{WIDGETS}.git"),
                head_ref: format!("refs/pull/{NUMBER}/head"),
            },
            stack: None,
        }
    }

    /// A control plane that is served on a socket, and a client of review on it.
    struct Served {
        client: ReviewClient,
        /// The live streams end when this goes.
        _streams: ControlStreams,
    }

    /// The control plane that mounts review over `memory`, served on `socket`, with its events on `bus`.
    async fn served<S: ReviewStores + 'static>(
        memory: Memory<S>,
        bus: MemoryBus<FeatureEvent>,
        socket: &Path,
    ) -> Served {
        let control = Control::with_review(ControlServerConfiguration::default(), memory, bus)
            .await
            .unwrap();
        let (router, streams) = control.into_router();
        let listener = UnixListener::bind(socket).unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let control =
            ControlClient::new(ControlClientConfiguration::new(socket.to_path_buf())).unwrap();
        Served {
            client: ReviewClient::new(control),
            _streams: streams,
        }
    }

    /// The inbox as a follower of `client` holds it once it is `done`.
    async fn inbox_once(client: &ReviewClient, done: impl Fn(&wire::Inbox) -> bool) -> wire::Inbox {
        let mut stream = client.follow().await.unwrap();
        let StreamMessage::Snapshot(snapshot) = stream.next().await.unwrap() else {
            panic!("the stream starts with a snapshot");
        };
        let mut inbox = snapshot.state;
        while !done(&inbox) {
            let StreamMessage::Change(change) = stream.next().await.unwrap() else {
                panic!("only changes follow the snapshot");
            };
            inbox.apply(change.change);
        }
        inbox
    }

    /// Whether the row [`ROW`] of `inbox` has the pull request [`NUMBER`] attached.
    fn has_the_pull_request(inbox: &wire::Inbox) -> bool {
        let rows = inbox.groups.iter().flat_map(|group| &group.rows);
        rows.flat_map(|row| &row.attachments).any(|attachment| {
            matches!(attachment, wire::Attachment::PullRequest(pull_request) if pull_request.number == NUMBER)
        })
    }

    /// The forge as `inbox` lists it: the second of its sources, after the source of rows.
    fn the_forge(inbox: &wire::Inbox) -> &wire::Source {
        &inbox.sources[1]
    }

    #[tokio::test]
    async fn a_follower_gets_the_rows_of_the_source_and_a_change_of_them_and_review_s_events_go_on_the_bus()
     {
        let dir = tempfile::tempdir().unwrap();
        let memory = Memory::with_the_worktree([], MemoryStores::new());
        let bus = MemoryBus::default();
        let mut heard = bus.subscribe().await.unwrap();
        let served = served(memory, bus.clone(), &dir.path().join("daemon.sock")).await;
        let client = &served.client;

        let inbox = inbox_once(client, |inbox| !inbox.groups.is_empty()).await;

        assert_eq!(inbox.groups[0].rows[0].id, ROW);
        assert_eq!(
            heard.next().await.unwrap(),
            FeatureEvent::Review(ReviewEvent::ChangeAppeared { change: change() })
        );

        let name = ChangeName {
            repository: WIDGETS.parse().unwrap(),
            branch: BRANCH.to_owned(),
            unread: wire::Unread::Pushed,
        };
        let mut of_the_change = client.follow_change(&name).await.unwrap();
        let StreamMessage::Snapshot(snapshot) = of_the_change.next().await.unwrap() else {
            panic!("the stream of a change starts with a snapshot");
        };
        assert_eq!(snapshot.state.summary.pull_request, None);
    }

    #[tokio::test]
    async fn a_run_over_the_archive_of_the_run_before_opens_the_inbox_with_what_its_forge_last_delivered()
     {
        let dir = tempfile::tempdir().unwrap();
        // One process has the database open once, and the tasks of the first run do not end inside this test:
        // the next run is handed the same open archive. That a file opened again holds what was saved
        // is a test of `komrade_archive_sqlite`.
        let archive = SqliteArchive::open(dir.path().join("archive.db"))
            .await
            .unwrap();
        let first_run = Memory::with_the_worktree(
            [MemoryFeed::new(forge(), [pull_request()])],
            archive.clone(),
        );
        let first = served(
            first_run,
            MemoryBus::default(),
            &dir.path().join("first.sock"),
        )
        .await;
        let told = inbox_once(&first.client, has_the_pull_request).await;
        drop(first);
        let a_forge_that_does_not_answer = MemoryFeed::silent(forge());

        let next_run = Memory::with_the_worktree([a_forge_that_does_not_answer], archive);
        let next = served(
            next_run,
            MemoryBus::default(),
            &dir.path().join("next.sock"),
        )
        .await;
        let opened = inbox_once(&next.client, has_the_pull_request).await;

        assert!(matches!(
            the_forge(&told).status,
            wire::SourceStatus::Current { .. }
        ));
        assert_eq!(the_forge(&opened), the_forge(&told));
    }

    /// Sessions that open every one they are asked to.
    struct Opening;

    impl SessionsContext for Opening {
        async fn list(
            &self,
        ) -> Result<komrade_sessions_server::SessionsSeen, komrade_sessions_server::ListSessionsError>
        {
            Ok(komrade_sessions_server::SessionsSeen::default())
        }

        async fn start(
            &self,
            _: komrade_sessions_api::StartSession,
        ) -> Result<komrade_sessions_api::Session, komrade_sessions_api::StartSessionError>
        {
            Err(komrade_sessions_api::StartSessionError::NotStarted {
                reason: "these sessions are only opened".to_owned(),
            })
        }

        async fn rename(
            &self,
            _: komrade_sessions_api::RenameSession,
        ) -> Result<komrade_sessions_api::Session, komrade_sessions_api::RenameSessionError>
        {
            Err(komrade_sessions_api::RenameSessionError::UnknownSession)
        }

        async fn end(
            &self,
            _: komrade_kernel::SessionId,
        ) -> Result<komrade_sessions_api::Session, komrade_sessions_api::EndSessionError> {
            Err(komrade_sessions_api::EndSessionError::UnknownSession)
        }

        async fn open(
            &self,
            _: komrade_kernel::SessionId,
        ) -> Result<komrade_sessions_api::Opened, komrade_sessions_api::OpenSessionError> {
            Ok(komrade_sessions_api::Opened::Shown)
        }
    }

    #[tokio::test]
    async fn the_sessions_are_served_next_to_the_paths_of_todays_api_under_the_same_name() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let control = Control::default().with_sessions(Opening).unwrap();
        let (control, _streams) = control.into_router();
        // The paths of `komrade-api-server` under `/api/sessions`, which the session picker and the CLI use.
        let today = Router::new()
            .route("/api/sessions", axum::routing::get(|| async { "listed" }))
            .route(
                "/api/sessions/{id}",
                axum::routing::delete(|| async { "removed" }),
            )
            .route(
                "/api/sessions/{id}/open",
                axum::routing::post(|| async { "opened" }),
            );
        let router = today.merge(control);
        let answer = |request: Request<Body>| {
            let router = router.clone();
            async move { router.oneshot(request).await.unwrap() }
        };

        let open = answer(
            Request::post("/api/sessions/operations")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{ "operation": "open-session", "id": "a1b2c3d4" }"#,
                ))
                .unwrap(),
        )
        .await;
        let listed = answer(Request::get("/api/sessions").body(Body::empty()).unwrap()).await;
        let removed = answer(
            Request::delete("/api/sessions/a1b2c3d4")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        let opened = answer(
            Request::post("/api/sessions/a1b2c3d4/open")
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(open.status(), StatusCode::OK);
        let body = axum::body::to_bytes(open.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&body[..], br#""shown""#);
        for today in [listed, removed, opened] {
            assert_eq!(today.status(), StatusCode::OK);
        }
    }

    /// The fleet of `laptop`, in memory: its first start makes a directory with no factory.
    #[derive(Default)]
    struct Fleet {
        stores: komrade_fleet::MemoryFleetStores,
        dirs: komrade_fleet::MemoryFactoryDirs,
    }

    impl FleetContext for Fleet {
        type Stores = komrade_fleet::MemoryFleetStores;
        type Dirs = komrade_fleet::MemoryFactoryDirs;

        fn stores(&self) -> &komrade_fleet::MemoryFleetStores {
            &self.stores
        }

        fn dirs(&self) -> &komrade_fleet::MemoryFactoryDirs {
            &self.dirs
        }

        fn workspaces_root(&self) -> komrade_fleet::FactoryDir {
            komrade_fleet::FactoryDir::new("/srv/factories").unwrap()
        }

        fn this_machine(&self) -> komrade_kernel::MachineName {
            komrade_kernel::MachineName::new("laptop").unwrap()
        }
    }

    /// The workspaces of a machine, in memory.
    #[derive(Default)]
    struct InMemory {
        stores: komrade_workspaces::MemoryWorkspaceStores,
        checkouts: komrade_workspaces::MemoryCheckouts,
    }

    impl WorkspacesContext for InMemory {
        type Stores = komrade_workspaces::MemoryWorkspaceStores;
        type Checkouts = komrade_workspaces::MemoryCheckouts;

        fn stores(&self) -> &komrade_workspaces::MemoryWorkspaceStores {
            &self.stores
        }

        fn checkouts(&self) -> &komrade_workspaces::MemoryCheckouts {
            &self.checkouts
        }

        fn branch_naming(&self) -> komrade_workspaces::BranchNaming {
            komrade_workspaces::BranchNaming::default()
        }
    }

    #[tokio::test]
    async fn the_workspaces_hear_of_each_factory_that_the_fleet_gets_and_loses() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let bus = MemoryBus::default();
        let memory = Memory::with_the_worktree([], MemoryStores::new());
        let control =
            Control::with_review(ControlServerConfiguration::default(), memory, bus.clone())
                .await
                .unwrap()
                .with_fleet(Fleet::default(), bus.clone())
                .unwrap()
                .with_workspaces(InMemory::default(), bus)
                .await
                .unwrap();
        let (router, _streams) = control.into_router();
        let listener = UnixListener::bind(&socket).unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let client = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();
        let fleet = komrade_fleet_client::FleetClient::new(client.clone());
        let mut followed = komrade_workspaces_client::WorkspacesClient::new(client)
            .follow()
            .await
            .unwrap();
        let StreamMessage::Snapshot(snapshot) = followed.next().await.unwrap() else {
            panic!("the stream starts with a snapshot");
        };
        let mut tree = snapshot.state;
        let widgets = komrade_kernel::FactoryName::new("widgets").unwrap();

        assert_eq!(tree.factories, []);
        fleet
            .declare_factory(komrade_fleet_client::DeclareFactory {
                name: widgets.clone(),
                aliases: vec![],
                repositories: vec![],
                default_repositories: vec![],
                hub: None,
                directory: None,
            })
            .await
            .unwrap()
            .unwrap();
        while !tree.factories.iter().any(|it| it.name == widgets) {
            let StreamMessage::Change(change) = followed.next().await.unwrap() else {
                panic!("only changes follow the snapshot");
            };
            tree.apply(change.change);
        }
        fleet
            .remove_factory(komrade_fleet_client::RemoveFactory { factory: widgets })
            .await
            .unwrap()
            .unwrap();
        while !tree.factories.is_empty() {
            let StreamMessage::Change(change) = followed.next().await.unwrap() else {
                panic!("only changes follow the snapshot");
            };
            tree.apply(change.change);
        }
    }

    #[tokio::test]
    async fn workspaces_without_a_fleet_do_not_run_and_the_daemon_does() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let control = Control::default()
            .with_workspaces(InMemory::default(), MemoryBus::default())
            .await
            .unwrap();
        let (router, _streams) = control.into_router();
        let listener = UnixListener::bind(&socket).unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let client = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();

        let answer = komrade_workspaces_client::WorkspacesClient::new(client)
            .adopt_worktree(komrade_workspaces_client::AdoptWorktree {
                path: "/git/kp/main".into(),
                name: None,
            })
            .await;

        assert!(
            matches!(
                answer,
                Err(komrade_control_client::SendError::Unavailable { .. })
            ),
            "{answer:?}"
        );
    }

    #[tokio::test]
    async fn the_fleet_is_mounted_next_to_review_and_its_events_go_on_the_bus() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let bus = MemoryBus::default();
        let mut heard = bus.subscribe().await.unwrap();
        let memory = Memory::with_the_worktree([], MemoryStores::new());
        let control =
            Control::with_review(ControlServerConfiguration::default(), memory, bus.clone())
                .await
                .unwrap()
                .with_fleet(Fleet::default(), bus)
                .unwrap();
        let (router, _streams) = control.into_router();
        let listener = UnixListener::bind(&socket).unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let fleet = komrade_fleet_client::FleetClient::new(
            ControlClient::new(ControlClientConfiguration::new(socket)).unwrap(),
        );

        let declared = fleet
            .declare_factory(komrade_fleet_client::DeclareFactory {
                name: komrade_kernel::FactoryName::new("widgets").unwrap(),
                aliases: vec![],
                repositories: vec![WIDGETS.parse().unwrap()],
                default_repositories: vec![],
                hub: None,
                directory: None,
            })
            .await
            .unwrap()
            .unwrap();

        assert_eq!(declared.hub, "laptop");
        loop {
            match heard.next().await.unwrap() {
                FeatureEvent::Fleet(FleetEvent::FactoryDeclared { factory }) => {
                    assert_eq!(factory.name(), "widgets");
                    break;
                }
                FeatureEvent::Review(_) => {}
                other => panic!("no other event: {other:?}"),
            }
        }
    }
}
