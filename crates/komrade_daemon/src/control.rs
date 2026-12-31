//! The control plane a daemon serves on its Unix socket, the features it mounts there,
//! and the composition root of their events: the bus it is handed, and the one function that routes them.

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use axum::Router;
use exn::ResultExt;
use komrade_control_api::RunId;
use komrade_control_server::{ControlPlane, ControlServerConfiguration, ControlStreams};
use komrade_events::{Bus, ReceiveError, Subscription};
use komrade_fleet::{FleetDirectory, FleetEvent};
use komrade_fleet_server::{FleetContext, FleetEvents, FleetServer};
use komrade_journal::{Happened, JournalConfig, JournalStores};
use komrade_journal_server::JournalServer;
use komrade_kernel::{JournalId, MailMark, SessionId};
use komrade_machine::Context;
use komrade_machine::agent_files::AgentFiles;
use komrade_machine::config::ProjectsConfig;
use komrade_machine::dialog_files::DialogFiles;
use komrade_questions::{QuestionStores, QuestionsConfig, QuestionsEvent};
use komrade_questions_server::{QuestionsEvents, QuestionsServer};
use komrade_review::ReviewEvent;
use komrade_review_server::{ReviewContext, ReviewEvents, ReviewServer};
use komrade_session::SessionsEvent;
use komrade_sessions_api::Sessions;
use komrade_sessions_server::{SessionsContext, SessionsHandle, SessionsServer};
use komrade_start_api::Start;
use komrade_walkie_talkie::{Body, WalkieTalkieEvent};
use komrade_walkie_talkie_server::{
    WalkieTalkieContext, WalkieTalkieEvents, WalkieTalkieFeature, WalkieTalkieServer,
};
use komrade_workspaces::{Checkouts, OutsideProjects, WorkspacesEvent};
use komrade_workspaces_api::Workspaces;
use komrade_workspaces_server::{WorkspacesContext, WorkspacesEvents, WorkspacesServer};
use tokio::sync::{mpsc, watch};

use crate::askers::AskersHere;
use crate::checkouts::{Attention, WorkspaceRows};
use crate::configured_projects::InConfiguredProjectsAndSessions;
use crate::couriers::CouriersHere;
use crate::event::FeatureEvent;
use crate::health::PollingHealth;
use crate::journal::Entries;
use crate::left_dialogs::LeftByHooks;
use crate::mail_addresses::AddressesHere;
use crate::repo_codes::RepoCodesFile;
use crate::sessions::MachineSessions;
use crate::start::StartServer;
use crate::upkeep;
use crate::workspaces::{
    ForgesInReview, ServedSessions, SessionsInWorkspaces, WorkspacesInProjects, clones_in,
    first_session, hub_projects, places,
};

/// Why the control plane was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ControlError {
    /// The event bus gave no subscription, so no event would be routed.
    #[error("the event bus cannot be reached")]
    BusUnreachable,
    /// A feature, or the streams of its subjects, could not be mounted on the control plane.
    #[error("the feature `{feature}` could not be mounted")]
    NotMounted { feature: &'static str },
    /// Events are routed from when review is mounted, so the journal would miss the first ones.
    #[error("the journal is mounted before review, and review is mounted already")]
    JournalAfterReview,
    /// A daemon does not run on without what it keeps there.
    #[error("the journal cannot be loaded")]
    JournalNotLoaded,
    /// A daemon that does not know what I answered would write over it.
    #[error("what is kept of the questions cannot be loaded")]
    QuestionsNotLoaded,
}

/// How often it is looked what the hooks of agents left, for what they said while the daemon was too slow.
const LOOKS_FOR_LEFT_EVERY: Duration = Duration::from_secs(30);

async fn take_left(mounted: &Mounted, left: &mut LeftByHooks) {
    if let Some(questions) = mounted.questions.get() {
        let sessions = mounted.served_sessions.get().map(AsRef::as_ref);
        left.take(questions, sessions).await;
    }
}

/// The control plane of a daemon: the features it mounts, which it serves on its Unix socket alone.
///
/// The TCP listener has no authentication, and review holds my reviews, so no feature is served there.
pub struct Control {
    plane: ControlPlane,
    /// The run of the daemon, which every feature it mounts states its live state in.
    run: RunId,
    /// The fleet, once it is mounted: the workspaces start with the projects that it knows.
    fleet: Option<FleetServer>,
    mounted: Arc<Mounted>,
}

/// The features that events are routed to, each from when it runs.
#[derive(Default)]
pub(crate) struct Mounted {
    /// Review, which shows a pull request with the code that a project gives its repository, and which the workspaces
    /// ask what was merged.
    pub(crate) review: OnceLock<ReviewServer>,
    pub(crate) workspaces: OnceLock<WorkspacesServer>,
    /// The fleet, which reads the repositories of a project from the clones that the workspaces find.
    fleet: OnceLock<FleetServer>,
    /// The rows of the inbox, which are the workspaces' where there are any, and which show the sessions.
    rows: OnceLock<WorkspaceRows>,
    /// The projects configured in `[projects]`, whose worktrees are listed where they are in no project.
    configured_projects: OnceLock<ProjectsConfig>,
    /// The sessions that had a record as the daemon started, when every one of them is known.
    recorded_sessions: OnceLock<BTreeSet<SessionId>>,
    /// The file of the codes of the repositories, for scripts.
    repo_codes: OnceLock<RepoCodesFile>,
    pub(crate) sessions: OnceLock<SessionsHandle>,
    pub(crate) served_sessions: OnceLock<Box<dyn ServedSessions>>,
    /// The mail, in which nobody waits for me any more from a workspace that ended.
    pub(crate) mail: OnceLock<WalkieTalkieServer<AddressesHere>>,
    /// What happened, in which every event that is kept has an entry.
    journal: OnceLock<JournalServer>,
    pub(crate) questions: OnceLock<QuestionsServer>,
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
            mounted: Arc::default(),
        }
    }

    /// The same control plane, which also mounts the journal that is kept in `stores`, and records in it what the events
    /// of every feature say.
    ///
    /// Without a journal nothing is recorded.
    ///
    /// # Errors
    ///
    /// [`ControlError::JournalAfterReview`] when review is mounted already, [`ControlError::JournalNotLoaded`] when the
    /// journal is not there after two seconds, and [`ControlError::NotMounted`] when one is mounted already.
    pub async fn with_journal<S>(
        mut self,
        stores: S,
        config: JournalConfig,
    ) -> exn::Result<Self, ControlError>
    where
        S: JournalStores + 'static,
    {
        if self.mounted.review.get().is_some() {
            exn::bail!(ControlError::JournalAfterReview);
        }
        let fresh = random_characters(JournalId::CHARACTERS, JournalId::LENGTH);
        let fresh = JournalId::new(&fresh).expect("an ID is made of those characters");
        let journal = JournalServer::start(stores, config, fresh, self.run)
            .await
            .or_raise(|| ControlError::JournalNotLoaded)?;
        let not_mounted = || ControlError::NotMounted {
            feature: <komrade_journal_api::Journal as komrade_control_api::Feature>::NAME,
        };
        self.plane.mount(journal.clone()).or_raise(not_mounted)?;
        self.mounted.journal.get_or_init(|| journal);
        Ok(self)
    }

    /// The journal, once it is mounted: whoever stops the daemon has it [save](JournalServer::stop) what waits.
    pub fn journal(&self) -> Option<&JournalServer> {
        self.mounted.journal.get()
    }

    /// The same control plane, which also mounts review over `context`, with the stream of the inbox for each head that
    /// counts and of each of its changes, and with its events routed over `bus`.
    ///
    /// Review's events go on the bus, and every event of the bus is [routed](route) from the moment this returns.
    ///
    /// # Errors
    ///
    /// [`ControlError::BusUnreachable`] when the bus gives no subscription,
    /// and [`ControlError::NotMounted`] when review cannot be mounted.
    pub async fn with_review<C, B>(mut self, context: C, bus: B) -> exn::Result<Self, ControlError>
    where
        C: ReviewContext,
        B: Bus<Event = FeatureEvent>,
    {
        let bus = Arc::new(bus);
        let subscription = bus
            .subscribe()
            .await
            .or_raise(|| ControlError::BusUnreachable)?;
        let plane = &mut self.plane;
        let (review, events) = ReviewServer::start(context, self.run, Body::LARGEST);
        let not_mounted = || ControlError::NotMounted { feature: "review" };
        plane.mount(review.clone()).or_raise(not_mounted)?;
        plane
            .mount_subject(review.inboxes())
            .or_raise(not_mounted)?;
        plane.mount_subject(review.clone()).or_raise(not_mounted)?;
        self.mounted.review.get_or_init(|| review);
        tokio::spawn(put_on_bus(events, Arc::clone(&bus)));
        tokio::spawn(follow_bus(subscription, Arc::clone(&self.mounted)));
        Ok(self)
    }

    /// The same control plane, which also mounts the fleet over `context`, with its events put on `bus`: the bus
    /// that review's events go on, whose events are routed from when review was mounted.
    ///
    /// The fleet loads its directory as it starts, or makes it, with no project, on the daemon's first start.
    /// Review is told the codes of the repositories in it, so it is mounted first, and so is the
    /// [file of the codes](Self::with_repo_codes). When the directory cannot be read, that file keeps the codes of the
    /// projects that it had.
    /// The health of the daemon is mounted with it, as a subject.
    /// It asks the workspaces what is left in a project before it removes one, so none is removed while they are not
    /// mounted.
    ///
    /// # Errors
    ///
    /// [`ControlError::NotMounted`] when the fleet is mounted already.
    pub async fn with_fleet<C, B>(mut self, context: C, bus: B) -> exn::Result<Self, ControlError>
    where
        C: FleetContext,
        B: Bus<Event = FeatureEvent>,
    {
        let (fleet, events) = FleetServer::start(
            context,
            WorkspacesInProjects(Arc::clone(&self.mounted)),
            self.run,
        );
        let not_mounted = || ControlError::NotMounted {
            feature: <komrade_fleet_api::Fleet as komrade_control_api::Feature>::NAME,
        };
        self.plane.mount(fleet.clone()).or_raise(not_mounted)?;
        self.plane
            .mount_subject(fleet.health())
            .or_raise(not_mounted)?;
        // Stated before the events of the fleet are routed, so a later directory is not followed by this one.
        if let Some(directory) = fleet.directory().await {
            self.mounted.state_codes(&directory);
        }
        self.mounted.fleet.get_or_init(|| fleet.clone());
        tokio::spawn(put_fleet_on_bus(events, bus));
        self.fleet = Some(fleet);
        Ok(self)
    }

    /// The same control plane, which also mounts the workspaces over `context`, with their events put on `bus`: the
    /// bus that the fleet's events go on, which tell the workspaces of each change of a project.
    ///
    /// They start with every project of the factories that this machine is the hub of, so the fleet is mounted first.
    /// When the fleet
    /// is not there, or cannot read its directory, the workspaces are mounted and say that they do not run: the
    /// daemon goes on without them.
    ///
    /// A workspace ends once its sessions did, so none does while the sessions are not mounted. They are mounted
    /// first: they are told of each workspace from then on.
    ///
    /// With them comes the service that starts one with its first session.
    ///
    /// Review says whether the branch of a worktree was merged, before the end of its workspace is refused for commits
    /// that are on no remote.
    ///
    /// # Errors
    ///
    /// [`ControlError::NotMounted`] when the workspaces are mounted already.
    pub async fn with_workspaces<C, B>(self, context: C, bus: B) -> exn::Result<Self, ControlError>
    where
        C: WorkspacesContext,
        B: Bus<Event = FeatureEvent>,
    {
        let projects = self
            .mounted
            .configured_projects
            .get()
            .cloned()
            .unwrap_or_default();
        let outside = InConfiguredProjectsAndSessions::new(projects, Arc::clone(&self.mounted));
        self.with_workspaces_and(context, outside, bus).await
    }

    /// The same as [`with_workspaces`](Self::with_workspaces), where `outside` says which worktrees are in no project,
    /// and nothing looks for them on the disk.
    ///
    /// # Errors
    ///
    /// [`ControlError::NotMounted`] when the workspaces are mounted already.
    pub async fn with_workspaces_and<C, O, B>(
        mut self,
        context: C,
        outside: O,
        bus: B,
    ) -> exn::Result<Self, ControlError>
    where
        C: WorkspacesContext,
        O: OutsideProjects + 'static,
        B: Bus<Event = FeatureEvent>,
    {
        let directory = match &self.fleet {
            Some(fleet) => fleet.directory().await,
            None => None,
        };
        let workspaces = if let Some(directory) = directory {
            let (workspaces, events) = WorkspacesServer::start(
                context,
                SessionsInWorkspaces(Arc::clone(&self.mounted)),
                ForgesInReview(self.mounted.review.get().cloned()),
                outside,
                directory.this_machine().clone(),
                hub_projects(&directory),
                self.run,
            );
            tokio::spawn(put_workspaces_on_bus(events, bus));
            // Nobody changes a layout before this is served, so none names a session that started since.
            if let Some(recorded) = self.mounted.recorded_sessions.get() {
                workspaces.sessions_recorded(recorded.clone());
            }
            let workspaces = self.mounted.workspaces.get_or_init(|| workspaces).clone();
            if let Some(rows) = self.mounted.rows.get() {
                let mounted = Arc::downgrade(&self.mounted);
                tokio::spawn(search_when_asked(rows.searches(), Weak::clone(&mounted)));
                tokio::spawn(tell_who_looks(rows.attention(), mounted));
            }
            workspaces
        } else {
            tracing::error!(
                "the workspaces do not run: which projects there are is not known, because the fleet does not run"
            );
            WorkspacesServer::unavailable()
        };
        let not_mounted = || ControlError::NotMounted {
            feature: <Workspaces as komrade_control_api::Feature>::NAME,
        };
        let (files, layouts) = (workspaces.files(), workspaces.layouts());
        self.plane.mount(workspaces.clone()).or_raise(not_mounted)?;
        self.plane.mount_subject(workspaces).or_raise(not_mounted)?;
        self.plane.mount_subject(files).or_raise(not_mounted)?;
        self.plane.mount_subject(layouts).or_raise(not_mounted)?;
        let start = StartServer::over(Arc::clone(&self.mounted));
        self.plane
            .mount(start)
            .or_raise(|| ControlError::NotMounted {
                feature: <Start as komrade_control_api::Feature>::NAME,
            })?;
        Ok(self)
    }

    /// The same control plane, which also mounts the sessions over `sessions`, with the terminal of each, and tells
    /// them of the workspaces. They say who shows a token, whichever feature is asked.
    ///
    /// What they say happened goes on the bus [apart from this](Self::with_session_events).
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
        let sessions = SessionsServer::new(sessions, self.run);
        let handle = sessions.handle();
        let served = Box::new(sessions.clone());
        self.plane.mount(sessions.clone()).or_raise(not_mounted)?;
        self.plane.prove_with(sessions.clone());
        self.plane
            .mount_byte_subject(sessions)
            .or_raise(not_mounted)?;
        self.mounted.sessions.get_or_init(|| handle);
        self.mounted.served_sessions.get_or_init(|| served);
        Ok(self)
    }

    /// The same control plane, which also mounts the sessions of this machine, as [`with_sessions`](Self::with_sessions)
    /// does. They ask the workspaces before they remove the worktree of a session: that of a workspace stays.
    ///
    /// # Errors
    ///
    /// [`ControlError::NotMounted`] when the sessions are mounted already.
    pub fn with_machine_sessions<C, K>(
        self,
        sessions: MachineSessions<C, K>,
    ) -> exn::Result<Self, ControlError>
    where
        C: Context + Send + Sync + 'static,
        K: Checkouts + 'static,
    {
        let mounted = Arc::clone(&self.mounted);
        self.with_sessions(sessions.next_to(mounted))
    }

    /// The same control plane, which also mounts the Walkie Talkie over `context`, with its events put on `bus`: the bus
    /// that the events of the others go on.
    ///
    /// Which addresses there are, it asks the fleet, the workspaces and the sessions, so they are mounted first. Without
    /// one of them, it says that no address is known.
    ///
    /// # Errors
    ///
    /// [`ControlError::NotMounted`] when the Walkie Talkie is mounted already.
    pub fn with_walkie_talkie<C, B>(mut self, context: C, bus: B) -> exn::Result<Self, ControlError>
    where
        C: WalkieTalkieContext,
        B: Bus<Event = FeatureEvent>,
    {
        let addresses = AddressesHere {
            fleet: self.fleet.clone(),
            mounted: Arc::clone(&self.mounted),
        };
        let (mail, events) = WalkieTalkieServer::start(context, addresses, random_mark(), self.run);
        let not_mounted = || ControlError::NotMounted {
            feature: <WalkieTalkieFeature as komrade_control_api::Feature>::NAME,
        };
        self.plane.mount(mail.clone()).or_raise(not_mounted)?;
        self.plane
            .mount_subject(mail.clone())
            .or_raise(not_mounted)?;
        self.mounted.mail.get_or_init(|| mail);
        tokio::spawn(put_mail_on_bus(events, bus));
        Ok(self)
    }

    /// The same control plane, which also mounts the questions that agents ask me, with what is kept of them in `stores` and
    /// their events put on `bus`: the bus that the events of the others go on.
    ///
    /// Whether those who asked still do, the sessions say. Without them that is not known, and closes no question.
    ///
    /// # Errors
    ///
    /// [`ControlError::QuestionsNotLoaded`] when what is kept is not there after two seconds, and
    /// [`ControlError::NotMounted`] when they are mounted already.
    pub async fn with_questions<S, B>(
        mut self,
        stores: S,
        config: QuestionsConfig,
        bus: B,
    ) -> exn::Result<Self, ControlError>
    where
        S: QuestionStores + 'static,
        B: Bus<Event = FeatureEvent>,
    {
        let askers = AskersHere {
            mounted: Arc::clone(&self.mounted),
        };
        let couriers = CouriersHere {
            mounted: Arc::clone(&self.mounted),
        };
        let config = QuestionsConfig {
            letter_longest: komrade_walkie_talkie::Body::LARGEST,
            ..config
        };
        let questions = QuestionsServer::start(askers, couriers, stores, config, self.run);
        let (questions, events) = questions
            .await
            .or_raise(|| ControlError::QuestionsNotLoaded)?;
        let not_mounted = || ControlError::NotMounted {
            feature: <komrade_questions_api::Questions as komrade_control_api::Feature>::NAME,
        };
        self.plane.mount(questions.clone()).or_raise(not_mounted)?;
        self.mounted.questions.get_or_init(|| questions);
        tokio::spawn(put_questions_on_bus(events, bus));
        Ok(self)
    }

    /// The same control plane, whose questions know what the hooks of agents left in `dialogs` while no daemon heard them,
    /// before anybody is served, and from then on what they were too slow to hear. A session of which `agents` has nothing
    /// ended.
    pub async fn with_left_dialogs(self, dialogs: DialogFiles, agents: AgentFiles) -> Self {
        let mut left = LeftByHooks::new(dialogs, agents);
        take_left(&self.mounted, &mut left).await;
        let mounted = Arc::clone(&self.mounted);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(LOOKS_FOR_LEFT_EVERY).await;
                take_left(&mounted, &mut left).await;
            }
        });
        self
    }

    /// The questions, once they are mounted: whoever stops the daemon has them [save](QuestionsServer::stop) what waits.
    pub fn questions(&self) -> Option<&QuestionsServer> {
        self.mounted.questions.get()
    }

    /// The same control plane, which puts `events`, what the sessions say happened, on `bus`: the bus that the events
    /// of the others go on. The workspaces close the tab of a session that ended.
    #[must_use]
    pub fn with_session_events<B>(
        self,
        events: mpsc::UnboundedReceiver<SessionsEvent>,
        bus: B,
    ) -> Self
    where
        B: Bus<Event = FeatureEvent>,
    {
        tokio::spawn(put_sessions_on_bus(events, bus));
        self
    }

    /// The same control plane, whose features work while the daemon is active and rest while it is idle, as `health`
    /// says and the menu of the menu bar item sets. Without it they work while somebody looks. It is said once review
    /// is mounted.
    #[must_use]
    pub fn with_upkeep(self, health: &PollingHealth) -> Self {
        if let Some(review) = self.mounted.review.get() {
            upkeep::tell(review, health.polling());
            let mounted = Arc::downgrade(&self.mounted);
            tokio::spawn(upkeep::keep_up(Arc::clone(health.polling()), mounted));
        }
        self
    }

    /// The same control plane, which also tells `rows`, a source of rows of review, of the workspaces, each time they
    /// are others. It is said before the workspaces are mounted: their first tree is one of them.
    #[must_use]
    pub fn with_workspace_rows(self, rows: WorkspaceRows) -> Self {
        self.mounted.rows.get_or_init(|| rows);
        self
    }

    /// The same control plane, whose workspaces also list the worktrees in the projects that are configured in
    /// `[projects]`. It is said before the workspaces are mounted. It leaves with `[projects]`.
    #[must_use]
    pub fn with_configured_projects(self, projects: ProjectsConfig) -> Self {
        self.mounted.configured_projects.get_or_init(|| projects);
        self
    }

    /// The same control plane, whose workspaces show no tab of a session that is not among `recorded`: every session that
    /// has a record as the daemon starts. A session may have ended without them hearing of it. It is said before the
    /// workspaces are mounted, and not at all when one may be missing.
    #[must_use]
    pub fn with_recorded_sessions(self, recorded: BTreeSet<SessionId>) -> Self {
        self.mounted.recorded_sessions.get_or_init(|| recorded);
        self
    }

    /// The same control plane, which also writes the codes that the projects give their repositories to `file`, each
    /// time they are others. It is said before the fleet is mounted: the codes it starts with are the first.
    #[must_use]
    pub fn with_repo_codes(self, file: RepoCodesFile) -> Self {
        self.mounted.repo_codes.get_or_init(|| file);
        self
    }

    /// The routes of the mounted features, for the router of the Unix socket, and what ends their live streams.
    pub(crate) fn into_router(self) -> (Router, ControlStreams) {
        self.plane.into_router()
    }
}

impl Mounted {
    /// Nothing but where the rows are told.
    #[cfg(test)]
    pub(crate) fn with_rows(rows: WorkspaceRows) -> Self {
        Self {
            rows: rows.into(),
            ..Self::default()
        }
    }

    /// Tells the rows that a session is another one, and has the repository that it may live in looked for.
    pub(crate) fn sessions_changed(&self) {
        if let Some(workspaces) = self.workspaces.get() {
            workspaces.search_outside_now();
        }
        if let Some(rows) = self.rows.get() {
            rows.sessions_changed();
        }
    }

    fn record(&self, happened: Option<Happened>) {
        if let (Some(happened), Some(journal)) = (happened, self.journal.get()) {
            journal.record(happened);
        }
    }

    /// Tells whoever shows a repository by its code which codes the projects of `directory` give.
    fn state_codes(&self, directory: &FleetDirectory) {
        if let Some(review) = self.review.get() {
            review.state_codes(directory.codes());
        }
        if let Some(file) = self.repo_codes.get() {
            file.state(directory.codes());
        }
    }
}

/// Which input of which feature each event becomes.
///
/// It names every event: a new one does not compile until it is routed here, even when it goes nowhere.
fn route(event: FeatureEvent, mounted: &Mounted) {
    match event {
        // For whoever comes: the project of a change, a notification.
        FeatureEvent::Review(
            ReviewEvent::ChangeAppeared { .. }
            | ReviewEvent::ChangeMoved { .. }
            | ReviewEvent::PullRequestChanged { .. }
            | ReviewEvent::PullRequestMerged { .. }
            | ReviewEvent::MergeDescribed { .. }
            | ReviewEvent::UnmergedChanged { .. }
            | ReviewEvent::BaseChanged { .. }
            | ReviewEvent::ChangeLeft { .. }
            | ReviewEvent::ForgeStatusChanged { .. }
            | ReviewEvent::ForgeAsked(_)
            | ReviewEvent::HeadFetched { .. }
            | ReviewEvent::ChangeRead { .. }
            | ReviewEvent::ChangeMarkedUnread { .. }
            | ReviewEvent::ChangeSeen { .. }
            | ReviewEvent::ChangeMarkedUnseen { .. }
            | ReviewEvent::FileViewed { .. }
            | ReviewEvent::ChangeReviewed { .. }
            | ReviewEvent::ThreadsAnswered { .. }
            | ReviewEvent::LastVerdictChanged { .. }
            | ReviewEvent::FileMarkedUnviewed { .. },
        ) => {}
        FeatureEvent::Fleet(FleetEvent::DirectoryStated { directory }) => {
            mounted.state_codes(&directory);
            if let Some(workspaces) = mounted.workspaces.get() {
                workspaces.state_projects(hub_projects(&directory));
            }
            if let Some(mail) = mounted.mail.get() {
                mail.addresses_changed();
            }
        }
        // It comes before the directory without it. When it is lost, the clones are workspaces again once their project is
        // declared again.
        FeatureEvent::Fleet(FleetEvent::ProjectRemoved { name }) => {
            if let Some(workspaces) = mounted.workspaces.get() {
                workspaces.project_removed(name);
            }
        }
        // For whoever tells me of it: review and the workspaces take the directory whole, so that a lost event is made up for.
        FeatureEvent::Fleet(
            FleetEvent::FactoryDeclared { .. }
            | FleetEvent::FactoryChanged { .. }
            | FleetEvent::FactoryRemoved { .. }
            | FleetEvent::ProjectDeclared { .. }
            | FleetEvent::ProjectChanged { .. },
        ) => {}
        // When it is lost, the layout of its panes names a session that is not there, which no window shows,
        // and my mailbox says that it waits for my answer until it is worked out again.
        FeatureEvent::Sessions(event) => match *event {
            SessionsEvent::SessionEnded { session, .. } => {
                if let Some(workspaces) = mounted.workspaces.get() {
                    workspaces.session_ended(session.id.clone());
                }
                if let Some(mail) = mounted.mail.get() {
                    mail.session_ended(session.id);
                }
            }
            // For whoever tells me of it: a window follows the sessions themselves.
            SessionsEvent::SessionStarted { .. } => {}
            SessionsEvent::SessionStatusChanged { session, .. } => {
                if let Some(mail) = mounted.mail.get() {
                    mail.agent_changed(session.id);
                }
            }
            // The tree tells of a workspace before the sessions are in it.
            SessionsEvent::ConversationKept { .. }
            | SessionsEvent::MainSessionNamed { .. }
            | SessionsEvent::RecordsReadable
            | SessionsEvent::SessionsPlaced { .. } => {
                if let Some(mail) = mounted.mail.get() {
                    mail.addresses_changed();
                }
            }
        },
        // For whoever comes: who hands an agent its mail.
        FeatureEvent::WalkieTalkie(event) => match *event {
            WalkieTalkieEvent::MessageSent(_)
            | WalkieTalkieEvent::MessageArrived(_)
            | WalkieTalkieEvent::MessageHandedOver { .. } => {}
            // When it is lost, the list names the agent until it looks again, within 30 seconds.
            WalkieTalkieEvent::AgentWentOn { .. } => {
                if let Some(questions) = mounted.questions.get() {
                    questions.agents_changed();
                }
            }
        },
        // For whoever comes: a notification. The decision log hangs on no event, which may be lost: the questions keep it.
        FeatureEvent::Questions(
            QuestionsEvent::QuestionAsked { .. }
            | QuestionsEvent::QuestionAnswered { .. }
            | QuestionsEvent::QuestionOver { .. },
        ) => {}
        FeatureEvent::Workspaces(event) => {
            if let (WorkspacesEvent::TreeStated { tree, .. }, Some(fleet)) =
                (&*event, mounted.fleet.get())
            {
                fleet.clones_stated(clones_in(tree));
            }
            // The rows are told also where no sessions are served.
            if let (WorkspacesEvent::TreeStated { tree, .. }, Some(rows)) =
                (&*event, mounted.rows.get())
            {
                rows.state(tree.clone());
            }
            if let (WorkspacesEvent::TreeStated { .. }, Some(mail)) = (&*event, mounted.mail.get())
            {
                mail.addresses_changed();
            }
            let Some(sessions) = mounted.sessions.get() else {
                return;
            };
            match *event {
                WorkspacesEvent::TreeStated { tree, .. } => sessions.state_places(places(&tree)),
                WorkspacesEvent::WorkspaceMade {
                    workspace,
                    directory,
                    asked_by,
                } => {
                    if let Some(start) = first_session(&workspace, directory) {
                        sessions.start_first(asked_by, start);
                    }
                }
                // Its sessions ended before its worktrees went: these are the ones that were started meanwhile.
                WorkspacesEvent::WorkspaceArchived { workspace, .. }
                | WorkspacesEvent::WorkspaceRemoved { workspace, .. } => {
                    sessions.workspace_ended(workspace.into_parts().address);
                }
                WorkspacesEvent::CheckoutRemoved { path } => sessions.directory_gone(path),
                // For whoever tells me of it: its directory is in the tree, and nothing runs there yet.
                WorkspacesEvent::WorkspacePlaced { .. }
                | WorkspacesEvent::WorkspaceWithdrawn { .. } => {}
            }
        }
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

/// Puts every event of the sessions on the bus, until nobody tells of them any more.
async fn put_sessions_on_bus<B: Bus<Event = FeatureEvent>>(
    mut events: mpsc::UnboundedReceiver<SessionsEvent>,
    bus: B,
) {
    while let Some(event) = events.recv().await {
        if let Err(error) = bus.publish(FeatureEvent::Sessions(Box::new(event))).await {
            tracing::warn!(error = ?error, "an event of the sessions did not reach the bus");
        }
    }
}

/// Puts every event of the mail on the bus, until the mail is gone.
async fn put_mail_on_bus<B: Bus<Event = FeatureEvent>>(mut events: WalkieTalkieEvents, bus: B) {
    while let Some(event) = events.next().await {
        if let Err(error) = bus
            .publish(FeatureEvent::WalkieTalkie(Box::new(event)))
            .await
        {
            tracing::warn!(error = ?error, "an event of the mail did not reach the bus");
        }
    }
}

/// Puts every event of the questions on the bus, until they are gone.
async fn put_questions_on_bus<B: Bus<Event = FeatureEvent>>(mut events: QuestionsEvents, bus: B) {
    while let Some(event) = events.next().await {
        if let Err(error) = bus.publish(FeatureEvent::Questions(event)).await {
            tracing::warn!(error = ?error, "an event of the questions did not reach the bus");
        }
    }
}

/// A mark for the mail of a daemon that kept none yet.
fn random_mark() -> MailMark {
    let mark = random_characters(MailMark::CHARACTERS, MailMark::LENGTH);
    MailMark::new(&mark).expect("a mark is made of those characters")
}

/// So many of `characters`, each of which is one byte.
fn random_characters(characters: &str, length: usize) -> String {
    let characters = characters.as_bytes();
    (0..length)
        .map(|_| char::from(characters[rand::random_range(0..characters.len())]))
        .collect()
}

/// Has the workspaces search each time the rows say that the tree may miss something, until either is gone.
async fn search_when_asked(mut searches: watch::Receiver<()>, mounted: Weak<Mounted>) {
    while searches.changed().await.is_ok() {
        let Some(mounted) = mounted.upgrade() else {
            return;
        };
        if let Some(workspaces) = mounted.workspaces.get() {
            workspaces.search_now();
        }
    }
}

/// Tells the workspaces whether anybody looks at the rows, until either is gone.
async fn tell_who_looks(mut attention: watch::Receiver<Attention>, mounted: Weak<Mounted>) {
    loop {
        let followers = match *attention.borrow_and_update() {
            Attention::Someone => 1,
            Attention::Nobody => 0,
        };
        let Some(mounted) = mounted.upgrade() else {
            return;
        };
        if let Some(workspaces) = mounted.workspaces.get() {
            workspaces.followed_elsewhere(followers);
        }
        drop(mounted);
        if attention.changed().await.is_err() {
            return;
        }
    }
}

/// Records every event of the bus that is kept, and routes it to the features that are `mounted`, until the bus is gone.
async fn follow_bus<S: Subscription<Event = FeatureEvent>>(
    mut subscription: S,
    mounted: Arc<Mounted>,
) {
    let mut entries = Entries::default();
    loop {
        match subscription.next().await {
            Ok(event) => {
                mounted.record(entries.of(&event, mounted.recorded_sessions.get()));
                route(event, &mounted);
            }
            Err(error) => match &*error {
                ReceiveError::Missed { events } => {
                    tracing::warn!(error = ?error, "the routing of events fell behind the bus");
                    mounted.record(Some(entries.missed(*events)));
                    // Any of them may have changed who reads whose mail, or may have ended the turn of an agent.
                    if let Some(mail) = mounted.mail.get() {
                        mail.addresses_changed();
                    }
                }
                ReceiveError::Ended => return,
            },
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use chrono::TimeZone;
    use komrade_archive_sqlite::SqliteArchive;
    use komrade_control_api::{Actor, StreamMessage, Token};
    use komrade_control_client::{ControlClient, ControlClientConfiguration};
    use komrade_control_server::{NotProven, Peer, Proofs};
    use komrade_events::MemoryBus;
    use komrade_journal::MemoryJournalStore;
    use komrade_journal_client::{self as journal_wire, JournalChange, JournalClient};
    use komrade_review::{
        BranchName, ChangeId, Checks, CommitId, FetchSource, ForgeHost, KnownSince, Looked,
        PullRequestNumber, PullRequestSummary, ReviewStores, SourceId, Timestamp,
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
        type Merging = MemoryFeed;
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

        fn merging(&self, host: &ForgeHost) -> Option<&MemoryFeed> {
            self.forges.get(host).map(|forge| &forge.source)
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
                looked: Looked::Everywhere,
                groups: Vec::new(),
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

    /// Review over `rows` and the forge of `host` alone.
    pub(crate) fn review_of(rows: &MemoryRows, host: ForgeHost, feed: &MemoryFeed) -> ReviewServer {
        let rows = Titled::new("Sessions", rows.clone());
        let context = Memory {
            row_sources: BTreeMap::from([(SourceId::new("sessions"), rows)]),
            forges: BTreeMap::from([(host, Titled::new("GitHub", feed.clone()))]),
            clones: MemoryClones::default(),
            stores: MemoryStores::new(),
        };
        ReviewServer::start(context, RunId::from_random_bits(1), Body::LARGEST).0
    }

    /// Review over what is in memory, with this forge.
    pub(crate) fn review_with(feed: MemoryFeed) -> ReviewServer {
        let context = Memory::with_the_worktree([feed], MemoryStores::new());
        ReviewServer::start(context, RunId::from_random_bits(1), Body::LARGEST).0
    }

    pub(crate) fn nine() -> Timestamp {
        chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
    }

    pub(crate) fn forge() -> ForgeHost {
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

    /// No agent runs these tests.
    struct NoAgentAsks;

    impl Proofs for NoAgentAsks {
        async fn prove(&self, _: Token) -> Result<Actor, NotProven> {
            Err(NotProven::DoesNotHold {
                reason: "this daemon gives out no tokens".to_owned(),
            })
        }

        async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
            Ok(None)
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
        serve(
            Control::default().with_review(memory, bus).await.unwrap(),
            socket,
        )
    }

    fn serve(control: Control, socket: &Path) -> Served {
        let (control, streams) = serve_to_me(control, socket);
        Served {
            client: ReviewClient::new(control),
            _streams: streams,
        }
    }

    /// The control plane on `socket`, as the daemon serves it, for whom no agent runs.
    fn serve_to_me(mut control: Control, socket: &Path) -> (ControlClient, ControlStreams) {
        control.plane.prove_with(NoAgentAsks);
        let (router, streams) = control.into_router();
        let listener = UnixListener::bind(socket).unwrap();
        let router = router.into_make_service_with_connect_info::<Peer>();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let client =
            ControlClient::new(ControlClientConfiguration::new(socket.to_path_buf())).unwrap();
        (client, streams)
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

    /// The kinds of the entries that `journal` has once there are `count` after the first, which says that it started.
    async fn kinds_in(journal: &JournalClient, count: usize) -> Vec<journal_wire::Kind> {
        let mut stream = journal.follow().await.unwrap();
        let mut kinds = Vec::new();
        while kinds.len() <= count {
            match stream.next().await.unwrap() {
                StreamMessage::Snapshot(now) | StreamMessage::Resync(now) => {
                    kinds = now.state.entries.into_iter().map(|it| it.kind).collect();
                }
                StreamMessage::Change(change) => match change.change {
                    JournalChange::EntryAdded { entry } => kinds.push(entry.kind),
                    JournalChange::KeepingChanged { .. } => {}
                    JournalChange::Unknown => panic!("this build knows every change"),
                },
            }
        }
        let started = kinds.remove(0);
        assert!(matches!(started, journal_wire::Kind::DaemonStarted { .. }));
        kinds
    }

    fn journal_at(socket: &Path) -> JournalClient {
        let client = ControlClientConfiguration::new(socket.to_path_buf());
        JournalClient::new(ControlClient::new(client).unwrap())
    }

    /// Declares the factory `acme`, the only one, to which a project belongs that names none.
    async fn declare_acme(fleet: &komrade_fleet_client::FleetClient) {
        let declare = komrade_fleet_client::DeclareFactory {
            name: "acme".parse().unwrap(),
            aliases: vec![],
            hub: None,
        };
        fleet.declare_factory(declare).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn no_journal_is_mounted_after_review_whose_first_events_it_would_miss() {
        let memory = Memory::with_the_worktree([], MemoryStores::new());
        let control = Control::default().with_review(memory, MemoryBus::default());

        let after = control
            .await
            .unwrap()
            .with_journal(MemoryJournalStore::new(), JournalConfig::default())
            .await;

        let Err(error) = after else {
            panic!("the journal has no first events")
        };
        assert_eq!(*error, ControlError::JournalAfterReview);
    }

    #[tokio::test]
    async fn the_journal_has_what_happens_and_not_what_was_there_before() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let memory = Memory::with_the_worktree([], MemoryStores::new());
        let bus = MemoryBus::default();
        let control = Control::default()
            .with_journal(MemoryJournalStore::new(), JournalConfig::default())
            .await
            .unwrap();
        let mut heard = bus.subscribe().await.unwrap();
        let control = control.with_review(memory, bus.clone()).await.unwrap();
        let served = serve(control, &socket);
        inbox_once(&served.client, |inbox| !inbox.groups.is_empty()).await;
        let before = FeatureEvent::Review(ReviewEvent::ChangeAppeared {
            change: change(),
            known: KnownSince::BeforeTheStart,
        });
        while heard.next().await.unwrap() != before {}
        let left = ReviewEvent::ChangeLeft { change: change() };
        bus.publish(FeatureEvent::Review(left)).await.unwrap();

        let kinds = kinds_in(&journal_at(&socket), 1).await;

        assert_eq!(kinds, [journal_wire::Kind::ChangeLeft]);
    }

    #[tokio::test]
    async fn an_end_is_an_entry_when_the_session_had_a_record_as_the_daemon_started() {
        use journal_wire::Kind::{ChangeLeft, SessionEnded};

        let ended = komrade_session::Session::builder()
            .id("a1b2c3d4")
            .path("/work/widgets/one")
            .branch("one")
            .created_at(nine())
            .build();
        for (recorded, expected) in [
            (
                BTreeSet::from([ended.id.clone()]),
                vec![SessionEnded, ChangeLeft],
            ),
            (BTreeSet::new(), vec![ChangeLeft]),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let socket = dir.path().join("daemon.sock");
            let bus = MemoryBus::default();
            let control = Control::default()
                .with_journal(MemoryJournalStore::new(), JournalConfig::default())
                .await
                .unwrap()
                .with_recorded_sessions(recorded);
            let subscription = bus.subscribe().await.unwrap();
            tokio::spawn(follow_bus(subscription, Arc::clone(&control.mounted)));
            let _served = serve(control, &socket);

            let end = SessionsEvent::SessionEnded {
                session: ended.clone(),
                address: None,
                asked_by: komrade_kernel::AskedBy::Me,
            };
            let left = ReviewEvent::ChangeLeft { change: change() };
            bus.publish(FeatureEvent::Sessions(Box::new(end)))
                .await
                .unwrap();
            bus.publish(FeatureEvent::Review(left)).await.unwrap();

            let kinds = kinds_in(&journal_at(&socket), expected.len()).await;
            assert_eq!(kinds, expected);
        }
    }

    #[tokio::test]
    async fn events_that_went_by_are_an_entry_with_their_number() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let bus = MemoryBus::new(std::num::NonZeroUsize::MIN);
        let control = Control::default()
            .with_journal(MemoryJournalStore::new(), JournalConfig::default())
            .await
            .unwrap();
        let subscription = bus.subscribe().await.unwrap();
        for _ in 0..3 {
            let left = ReviewEvent::ChangeLeft { change: change() };
            bus.publish(FeatureEvent::Review(left)).await.unwrap();
        }
        tokio::spawn(follow_bus(subscription, Arc::clone(&control.mounted)));
        let _served = serve(control, &socket);

        let kinds = kinds_in(&journal_at(&socket), 2).await;

        let missed = journal_wire::Kind::EventsMissed { events: 2 };
        assert_eq!(kinds, [missed, journal_wire::Kind::ChangeLeft]);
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
            FeatureEvent::Review(ReviewEvent::ChangeAppeared {
                change: change(),
                known: KnownSince::BeforeTheStart,
            })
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

    /// Sessions that open every one they are asked to, and have none in a workspace.
    struct Opening;

    /// No session has a terminal here, so none is ever attached.
    enum NoTerminal {}

    impl komrade_sessions_server::AttachedTerminal for NoTerminal {
        async fn next(&self) -> komrade_control_server::Output<komrade_sessions_api::TerminalEnd> {
            match *self {}
        }

        async fn type_bytes(&self, _: Vec<u8>) {}

        async fn resize(&self, _: komrade_sessions_api::TerminalSize) {}

        async fn set_sizing(&self, _: komrade_sessions_api::Sizing) {}
    }

    impl SessionsContext for Opening {
        type Attached = NoTerminal;

        async fn attach(
            &self,
            _: komrade_kernel::SessionId,
            _: komrade_sessions_api::TerminalView,
        ) -> Result<
            NoTerminal,
            komrade_control_server::AttachError<komrade_sessions_api::TerminalEnd>,
        > {
            Err(komrade_control_server::AttachError::NotKnown)
        }

        async fn list(
            &self,
        ) -> Result<komrade_sessions_server::SessionsSeen, komrade_sessions_server::ListSessionsError>
        {
            Ok(komrade_sessions_server::SessionsSeen::default())
        }

        async fn addresses(
            &self,
        ) -> Result<
            komrade_sessions_server::SessionAddresses,
            komrade_sessions_server::ListSessionsError,
        > {
            Ok(komrade_sessions_server::SessionAddresses::default())
        }

        async fn start(
            &self,
            _: komrade_kernel::AskedBy,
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

        async fn set_main(
            &self,
            _: SessionId,
        ) -> Result<komrade_sessions_api::Session, komrade_sessions_api::SetMainSessionError>
        {
            Err(komrade_sessions_api::SetMainSessionError::UnknownSession)
        }

        async fn end(
            &self,
            _: komrade_kernel::AskedBy,
            _: komrade_sessions_api::EndSession,
        ) -> Result<komrade_sessions_api::Session, komrade_sessions_api::EndSessionError> {
            Err(komrade_sessions_api::EndSessionError::UnknownSession)
        }

        async fn prune(
            &self,
            _: komrade_kernel::AskedBy,
            _: Vec<komrade_kernel::SessionId>,
        ) -> Result<komrade_sessions_api::Pruned, komrade_sessions_api::PruneSessionsError>
        {
            Ok(komrade_sessions_api::Pruned {
                sessions: Vec::new(),
            })
        }

        async fn start_terminal(
            &self,
            _: komrade_kernel::SessionId,
        ) -> Result<komrade_sessions_api::StartedTerminal, komrade_sessions_api::StartTerminalError>
        {
            Err(komrade_sessions_api::StartTerminalError::UnknownSession)
        }

        async fn start_shell(
            &self,
            _: std::path::PathBuf,
        ) -> Result<komrade_sessions_api::StartedShell, komrade_sessions_api::StartShellError>
        {
            Err(komrade_sessions_api::StartShellError::NotStarted {
                reason: "no tmux".to_owned(),
            })
        }

        async fn read_terminal(
            &self,
            _: komrade_sessions_api::TerminalName,
        ) -> Result<komrade_sessions_api::Screen, komrade_sessions_api::ReadTerminalError> {
            Err(komrade_sessions_api::ReadTerminalError::UnknownTerminal)
        }

        async fn state_places(
            &self,
            _: BTreeMap<PathBuf, komrade_sessions_api::Place>,
        ) -> Result<(), komrade_sessions_server::KeepPlacesError> {
            Ok(())
        }

        async fn enroll(
            &self,
            _: komrade_kernel::WorkspaceAddress,
            _: &Path,
        ) -> Result<(), komrade_sessions_server::KeepPlacesError> {
            Ok(())
        }

        async fn keep_places(&self) -> Result<(), komrade_sessions_server::KeepPlacesError> {
            Ok(())
        }

        async fn sessions_of(
            &self,
            _: &komrade_kernel::WorkspaceAddress,
            _: BTreeMap<PathBuf, komrade_sessions_api::Place>,
        ) -> Result<
            Vec<komrade_sessions_server::SessionOfWorkspace>,
            komrade_sessions_server::ListSessionsError,
        > {
            Ok(Vec::new())
        }

        async fn end_all_of(
            &self,
            _: komrade_kernel::AskedBy,
            _: komrade_kernel::WorkspaceAddress,
            _: BTreeMap<PathBuf, komrade_sessions_api::Place>,
            _: Vec<PathBuf>,
            _: komrade_sessions_server::WhileWorking,
            _: Option<komrade_sessions_api::Caller>,
        ) -> Result<(), komrade_sessions_server::EndAllError> {
            Ok(())
        }

        async fn open(
            &self,
            _: komrade_sessions_api::OpenTerminal,
        ) -> Result<komrade_sessions_api::Opened, komrade_sessions_api::OpenTerminalError> {
            Ok(komrade_sessions_api::Opened::Shown)
        }
    }

    #[tokio::test]
    async fn a_session_is_opened_over_the_routes_of_the_control_plane() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let control = Control::default().with_sessions(Opening).unwrap();
        let (router, _streams) = control.into_router();
        let request = Request::post("/api/sessions/operations")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{ "operation": "open-terminal", "of": { "kind": "session", "id": "a1b2c3d4" } }"#,
            ))
            .unwrap();

        let open = router.oneshot(request).await.unwrap();

        assert_eq!(open.status(), StatusCode::OK);
        let body = axum::body::to_bytes(open.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&body[..], br#""shown""#);
    }

    /// The fleet of `laptop`, in memory: its first start makes a directory with no project.
    #[derive(Default)]
    pub(crate) struct Fleet {
        stores: komrade_fleet::MemoryFleetStores,
        dirs: komrade_fleet::MemoryProjectDirs,
        pairing: komrade_fleet::MemoryPairing,
        health: komrade_fleet::MemoryDaemonHealth,
    }

    impl FleetContext for Fleet {
        type Stores = komrade_fleet::MemoryFleetStores;
        type Dirs = komrade_fleet::MemoryProjectDirs;

        fn stores(&self) -> &komrade_fleet::MemoryFleetStores {
            &self.stores
        }

        fn dirs(&self) -> &komrade_fleet::MemoryProjectDirs {
            &self.dirs
        }

        type Pairing = komrade_fleet::MemoryPairing;

        fn pairing(&self) -> &komrade_fleet::MemoryPairing {
            &self.pairing
        }

        type Health = komrade_fleet::MemoryDaemonHealth;

        fn health(&self) -> &komrade_fleet::MemoryDaemonHealth {
            &self.health
        }

        fn workspaces_root(&self) -> komrade_fleet::ProjectDir {
            komrade_fleet::ProjectDir::new("/srv/projects").unwrap()
        }

        fn this_machine(&self) -> komrade_kernel::MachineName {
            komrade_kernel::MachineName::new("laptop").unwrap()
        }

        fn me(&self) -> komrade_kernel::KomradeName {
            komrade_kernel::KomradeName::new("tom").unwrap()
        }
    }

    /// The stores of the workspaces in memory. Whoever holds `removal` holds up the removal of a workspace, and
    /// `removes` says that one waits for it. `saving` and `saves` do the same for one that is kept.
    #[derive(Clone, Default)]
    struct Stores {
        kept: Arc<komrade_workspaces::MemoryWorkspaceStores>,
        removal: Arc<tokio::sync::Mutex<()>>,
        removes: Arc<tokio::sync::Notify>,
        saving: Arc<tokio::sync::Mutex<()>>,
        saves: Arc<tokio::sync::Notify>,
    }

    use komrade_workspaces::{WorkspaceStore, WorkspaceStores};

    impl WorkspaceStores for Stores {
        type WorkspaceStore = Self;
        type LayoutStore = komrade_workspaces::MemoryWorkspaceStore;

        fn workspaces(&self) -> &Self {
            self
        }

        fn layouts(&self) -> &komrade_workspaces::MemoryWorkspaceStore {
            self.kept.layouts()
        }
    }

    impl WorkspaceStore for Stores {
        async fn load(
            &self,
            project: &komrade_kernel::ProjectName,
        ) -> Result<komrade_workspaces::KeptWorkspaces, komrade_workspaces::WorkspaceStoreError>
        {
            self.kept.workspaces().load(project).await
        }

        async fn save(
            &self,
            workspace: &komrade_workspaces::Workspace,
        ) -> Result<(), komrade_workspaces::WorkspaceStoreError> {
            self.saves.notify_one();
            let _not_held = self.saving.lock().await;
            self.kept.workspaces().save(workspace).await
        }

        async fn remove(
            &self,
            address: &komrade_kernel::WorkspaceAddress,
        ) -> Result<(), komrade_workspaces::WorkspaceStoreError> {
            self.removes.notify_one();
            let _not_held = self.removal.lock().await;
            self.kept.workspaces().remove(address).await
        }

        async fn withdraw(
            &self,
            address: &komrade_kernel::WorkspaceAddress,
        ) -> Result<(), komrade_workspaces::WorkspaceStoreError> {
            self.kept.workspaces().withdraw(address).await
        }

        async fn forget(
            &self,
            address: &komrade_kernel::WorkspaceAddress,
            clone: &komrade_workspaces::ForgottenClone,
        ) -> Result<(), komrade_workspaces::WorkspaceStoreError> {
            self.kept.workspaces().forget(address, clone).await
        }
    }

    /// The workspaces of a machine, in memory.
    #[derive(Default)]
    struct InMemory {
        stores: Stores,
        checkouts: komrade_workspaces::MemoryCheckouts,
    }

    impl WorkspacesContext for InMemory {
        type Stores = Stores;
        type Checkouts = komrade_workspaces::MemoryCheckouts;

        fn stores(&self) -> &Stores {
            &self.stores
        }

        fn checkouts(&self) -> &komrade_workspaces::MemoryCheckouts {
            &self.checkouts
        }

        fn branch_naming(&self) -> komrade_workspaces::BranchNaming {
            komrade_workspaces::BranchNaming::default()
        }
    }

    #[test]
    fn the_rows_are_told_of_the_workspaces_also_where_no_sessions_are_served() {
        let (rows, told, _) = WorkspaceRows::told();
        let mounted = Mounted::with_rows(rows);
        let tree = komrade_workspaces::Tree {
            outside: vec![komrade_workspaces::OutsideWorktree {
                worktree: komrade_workspaces::FoundWorktree {
                    path: "/work/widgets/one".into(),
                    origin: None,
                    branch: None,
                    kind: komrade_workspaces::WorktreeKind::Linked,
                },
                configured_project: None,
            }],
            ..komrade_workspaces::Tree::default()
        };

        let stated = WorkspacesEvent::TreeStated {
            tree: tree.clone(),
            as_of: nine(),
        };
        route(FeatureEvent::Workspaces(Box::new(stated)), &mounted);

        assert_eq!(**told.borrow(), tree);
    }

    #[tokio::test]
    async fn the_workspaces_hear_of_each_project_that_the_fleet_gets_and_loses() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let bus = MemoryBus::default();
        let memory = Memory::with_the_worktree([], MemoryStores::new());
        let control = Control::default()
            .with_review(memory, bus.clone())
            .await
            .unwrap()
            .with_fleet(Fleet::default(), bus.clone())
            .await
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
        let widgets = komrade_kernel::ProjectName::new("widgets").unwrap();

        assert_eq!(tree.projects, []);
        declare_acme(&fleet).await;
        fleet
            .declare_project(komrade_fleet_client::DeclareProject {
                name: widgets.clone(),
                factory: None,
                aliases: vec![],
                repositories: vec![],
                default_repositories: vec![],
                codes: BTreeMap::new(),
                directory: None,
            })
            .await
            .unwrap()
            .unwrap();
        let is_ready = |it: &komrade_workspaces_client::ProjectTree| {
            it.name == widgets && it.status == komrade_workspaces_client::ProjectStatus::Ready
        };
        while !tree.projects.iter().any(is_ready) {
            let StreamMessage::Change(change) = followed.next().await.unwrap() else {
                panic!("only changes follow the snapshot");
            };
            tree.apply(change.change);
        }
        fleet
            .remove_project(komrade_fleet_client::RemoveProject {
                project: widgets.clone(),
            })
            .await
            .unwrap()
            .unwrap();
        while !tree.projects.is_empty() {
            let StreamMessage::Change(change) = followed.next().await.unwrap() else {
                panic!("only changes follow the snapshot");
            };
            tree.apply(change.change);
        }
    }

    #[tokio::test]
    async fn the_fleet_hears_of_a_clone_that_came_since_it_searched() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let bus = MemoryBus::default();
        let memory = Memory::with_the_worktree([], MemoryStores::new());
        let control = Control::default()
            .with_review(memory, bus.clone())
            .await
            .unwrap()
            .with_fleet(Fleet::default(), bus.clone())
            .await
            .unwrap();
        let (client, _streams) = serve_to_me(control, &socket);
        let fleet = komrade_fleet_client::FleetClient::new(client);
        let widgets = komrade_kernel::ProjectName::new("widgets").unwrap();
        declare_acme(&fleet).await;
        let declared = fleet
            .declare_project(komrade_fleet_client::DeclareProject {
                name: widgets.clone(),
                factory: None,
                aliases: vec![],
                repositories: vec![],
                default_repositories: vec![],
                codes: BTreeMap::new(),
                directory: None,
            })
            .await
            .unwrap()
            .unwrap();
        assert_eq!(declared.repositories, []);

        let by_hand = komrade_workspaces::Discovered {
            worktree: komrade_workspaces::FoundWorktree {
                path: declared.directory.unwrap().join("by-hand"),
                origin: Some(format!("https://{WIDGETS}.git").parse().unwrap()),
                branch: None,
                kind: komrade_workspaces::WorktreeKind::Clone,
            },
            project: widgets.clone(),
            proposed: None,
        };
        let project = komrade_workspaces::ProjectTree {
            name: widgets,
            status: komrade_workspaces::ProjectStatus::Ready,
            contents: komrade_workspaces::Contents {
                discovered: vec![by_hand],
                ..Default::default()
            },
        };
        let stated = WorkspacesEvent::TreeStated {
            tree: komrade_workspaces::Tree {
                projects: vec![project],
                ..Default::default()
            },
            as_of: nine(),
        };
        bus.publish(FeatureEvent::Workspaces(Box::new(stated)))
            .await
            .unwrap();

        let is_known = async {
            while fleet.directory().await.unwrap().projects[0].repositories
                != [WIDGETS.parse().unwrap()]
            {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        };
        let known = tokio::time::timeout(std::time::Duration::from_secs(10), is_known).await;
        assert!(known.is_ok(), "the project does not have its repository");
    }

    /// The codes of the pull requests in `inbox`.
    fn codes(inbox: &wire::Inbox) -> Vec<Option<String>> {
        let rows = inbox.groups.iter().flat_map(|group| &group.rows);
        rows.flat_map(|row| &row.attachments)
            .filter_map(|attachment| match attachment {
                wire::Attachment::PullRequest(it) => {
                    Some(it.code.as_ref().map(ToString::to_string))
                }
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn a_pull_request_has_the_code_that_a_project_gives_its_repository_also_after_a_restart()
    {
        let dir = tempfile::tempdir().unwrap();
        let archive = SqliteArchive::open(dir.path().join("archive.db"))
            .await
            .unwrap();
        let serve = async |socket: &str| {
            let socket = dir.path().join(socket);
            let bus = MemoryBus::default();
            let memory = Memory::with_the_worktree(
                [MemoryFeed::new(forge(), [pull_request()])],
                MemoryStores::new(),
            );
            let control = Control::default()
                .with_review(memory, bus.clone())
                .await
                .unwrap()
                .with_fleet(KeptFleet(archive.clone(), Fleet::default()), bus)
                .await
                .unwrap();
            serve_to_me(control, &socket)
        };
        let coded = |code: Option<&str>| vec![code.map(str::to_owned)];
        let (first, _first_streams) = serve("first.sock").await;
        let review = ReviewClient::new(first.clone());
        let fleet = komrade_fleet_client::FleetClient::new(first);

        inbox_once(&review, |inbox| codes(inbox) == coded(None)).await;
        declare_acme(&fleet).await;
        fleet
            .declare_project(komrade_fleet_client::DeclareProject {
                name: komrade_kernel::ProjectName::new("acme").unwrap(),
                factory: None,
                aliases: vec![],
                repositories: vec![],
                default_repositories: vec![],
                codes: BTreeMap::from([(WIDGETS.parse().unwrap(), "w".parse().unwrap())]),
                directory: None,
            })
            .await
            .unwrap()
            .unwrap();
        inbox_once(&review, |inbox| codes(inbox) == coded(Some("w"))).await;

        let (next, _next_streams) = serve("next.sock").await;
        let review = ReviewClient::new(next);
        inbox_once(&review, |inbox| codes(inbox) == coded(Some("w"))).await;
    }

    #[tokio::test]
    async fn the_file_of_the_codes_has_those_of_the_projects_as_the_daemon_starts_and_once_they_change()
     {
        let dir = tempfile::tempdir().unwrap();
        let archive = SqliteArchive::open(dir.path().join("archive.db"))
            .await
            .unwrap();
        let serve = async |run: &str| {
            let socket = dir.path().join(format!("{run}.sock"));
            let bus = MemoryBus::default();
            let memory = Memory::with_the_worktree([], MemoryStores::new());
            let file = RepoCodesFile::start(dir.path().join(run), vec![]);
            let control = Control::default()
                .with_review(memory, bus.clone())
                .await
                .unwrap()
                .with_repo_codes(file)
                .with_fleet(KeptFleet(archive.clone(), Fleet::default()), bus)
                .await
                .unwrap();
            let (router, streams) = control.into_router();
            let listener = UnixListener::bind(&socket).unwrap();
            tokio::spawn(async move { axum::serve(listener, router).await });
            let client = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();
            (komrade_fleet_client::FleetClient::new(client), streams)
        };
        let is_written = async |run: &str| {
            let coded = format!("w\thttps://{WIDGETS}\n");
            tokio::time::timeout(LONG_ENOUGH, async {
                while !std::fs::read_to_string(dir.path().join(run))
                    .is_ok_and(|contents| contents.ends_with(&coded))
                {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
        };

        let (fleet, _first_streams) = serve("first").await;
        declare_acme(&fleet).await;
        fleet
            .declare_project(komrade_fleet_client::DeclareProject {
                name: komrade_kernel::ProjectName::new("acme").unwrap(),
                factory: None,
                aliases: vec![],
                repositories: vec![],
                default_repositories: vec![],
                codes: BTreeMap::from([(WIDGETS.parse().unwrap(), "w".parse().unwrap())]),
                directory: None,
            })
            .await
            .unwrap()
            .unwrap();
        is_written("first").await;

        let (_fleet, _next_streams) = serve("next").await;
        is_written("next").await;
    }

    #[tokio::test]
    async fn with_a_fleet_that_cannot_be_read_the_file_of_the_codes_has_those_of_the_configured_projects()
     {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repo-codes");
        let configured = komrade_machine::workspace::RepoCode {
            code: "g".to_owned(),
            repo: komrade_git::GitRepoUrl::try_from("https://example.com/acme/gadgets".to_owned())
                .unwrap(),
        };
        let stores = komrade_fleet::MemoryFleetStores::over(
            komrade_fleet::MemoryDirectoryStore::unavailable(),
        );
        let fleet = Fleet {
            stores,
            ..Fleet::default()
        };

        let control = Control::default()
            .with_repo_codes(RepoCodesFile::start(path.clone(), vec![configured]))
            .with_fleet(fleet, MemoryBus::default())
            .await
            .unwrap();

        assert!(control.fleet.as_ref().unwrap().directory().await.is_none());
        tokio::time::timeout(LONG_ENOUGH, async {
            while !std::fs::read_to_string(&path)
                .is_ok_and(|contents| contents.ends_with("g\thttps://example.com/acme/gadgets\n"))
            {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    /// The fleet over the stores of an archive on disk, with its directories in memory.
    struct KeptFleet(SqliteArchive, Fleet);

    impl FleetContext for KeptFleet {
        type Stores = SqliteArchive;
        type Dirs = komrade_fleet::MemoryProjectDirs;

        fn stores(&self) -> &SqliteArchive {
            &self.0
        }

        fn dirs(&self) -> &komrade_fleet::MemoryProjectDirs {
            self.1.dirs()
        }

        type Pairing = komrade_fleet::MemoryPairing;

        fn pairing(&self) -> &komrade_fleet::MemoryPairing {
            self.1.pairing()
        }

        type Health = komrade_fleet::MemoryDaemonHealth;

        fn health(&self) -> &komrade_fleet::MemoryDaemonHealth {
            self.1.health()
        }

        fn workspaces_root(&self) -> komrade_fleet::ProjectDir {
            self.1.workspaces_root()
        }

        fn this_machine(&self) -> komrade_kernel::MachineName {
            self.1.this_machine()
        }

        fn me(&self) -> komrade_kernel::KomradeName {
            self.1.me()
        }
    }

    #[derive(Default)]
    struct MailInMemory(komrade_walkie_talkie::MemoryMailStore);

    impl komrade_walkie_talkie::MailStores for MailInMemory {
        type MailStore = komrade_walkie_talkie::MemoryMailStore;

        fn mail(&self) -> &Self::MailStore {
            &self.0
        }
    }

    impl WalkieTalkieContext for MailInMemory {
        type Stores = Self;

        fn stores(&self) -> &Self {
            self
        }

        fn config(&self) -> komrade_walkie_talkie::MailConfig {
            // No test waits to see that nobody asks for an agent.
            let delivery = komrade_walkie_talkie::DeliveryLimits {
                asks_within: chrono::TimeDelta::zero(),
                ..komrade_walkie_talkie::DeliveryLimits::default()
            };
            komrade_walkie_talkie::MailConfig {
                delivery,
                ..komrade_walkie_talkie::MailConfig::default()
            }
        }
    }

    /// The project `widgets` in `dir`, with a clone and a worktree that a session was started for before, which is
    /// alive in the terminal `by-hand`. I started the terminal `Mine` in that worktree myself.
    struct WithSessions {
        socket: PathBuf,
        root: PathBuf,
        machine: Arc<komrade_machine::Client<crate::sessions::tests::Sessions>>,
        fleet: komrade_fleet_client::FleetClient,
        sessions: komrade_sessions_client::SessionsClient,
        workspaces: komrade_workspaces_client::WorkspacesClient,
        stores: Stores,
        mounted: Arc<Mounted>,
        _streams: ControlStreams,
    }

    const LONG_ENOUGH: std::time::Duration = std::time::Duration::from_secs(10);

    impl WithSessions {
        async fn served(dir: &tempfile::TempDir) -> Self {
            Self::with_commits(dir, [], None).await
        }

        /// The same, with these forges, and with the commits up to `head` in the worktree, which were not pushed.
        async fn with_commits(
            dir: &tempfile::TempDir,
            forges: impl IntoIterator<Item = MemoryFeed>,
            head: Option<komrade_workspaces::HeadAt>,
        ) -> Self {
            use komrade_machine::{Session, SessionStore};
            use komrade_workspaces::{FoundWorktree, WorktreeKind};

            let root = dir.path().canonicalize().unwrap().join("widgets");
            let by_hand = root.join("by-hand");
            // The worktrees are in memory, and a session starts in a directory that is there.
            for name in ["main", "by-hand", "fix-inbox"] {
                std::fs::create_dir_all(root.join(name)).unwrap();
            }
            let registry =
                komrade_session_files::SessionFiles::open(dir.path().join("sessions")).unwrap();
            let before = Session::builder()
                .id("a1b2c3d4")
                .path(&by_hand)
                .branch("by-hand")
                .created_at(nine())
                .terminal("by-hand")
                .build();
            registry.save(&before).await.unwrap();
            let pty = komrade_pty::MockPtyBackend::new()
                .with_alive_at(&by_hand, "by-hand")
                .with_alive_at(by_hand.join("docs"), "Mine");
            let (told, events) = mpsc::unbounded_channel();
            let machine = Arc::new(komrade_machine::Client::new(
                crate::sessions::tests::Sessions {
                    told: Some(told),
                    config: komrade_machine::Config::default(),
                    registry,
                    pty,
                    seat: komrade_session::MemorySeat::outside(),
                    git: None,
                },
            ));
            let worktree = |name: &str, kind| FoundWorktree {
                path: root.join(name),
                origin: Some(komrade_kernel::RemoteUrl::ssh(&WIDGETS.parse().unwrap())),
                branch: Some(name.parse().unwrap()),
                kind,
            };
            let stores = Stores::default();
            let in_memory = InMemory {
                stores: stores.clone(),
                checkouts: komrade_workspaces::MemoryCheckouts::holding([
                    worktree("main", WorktreeKind::Clone),
                    worktree("by-hand", WorktreeKind::Linked),
                ]),
            };
            let made = komrade_workspaces::MemoryCheckouts::holding([worktree(
                "by-hand",
                WorktreeKind::Linked,
            )]);
            if let Some(head) = head {
                in_memory.checkouts.commit_on(&by_hand, head.clone());
                made.commit_on(&by_hand, head);
            }
            let sessions = MachineSessions::new(
                Arc::clone(&machine),
                crate::sessions::tests::in_no_repository(),
                made,
            )
            .with_token_key(Some(komrade_session::TokenKey::from_bytes([7; 32])));
            let bus = MemoryBus::default();
            let review = Memory::with_the_worktree(forges, MemoryStores::new());
            let control = Control::default()
                .with_journal(MemoryJournalStore::new(), JournalConfig::default())
                .await
                .unwrap()
                .with_review(review, bus.clone())
                .await
                .unwrap()
                .with_fleet(Fleet::default(), bus.clone())
                .await
                .unwrap()
                .with_machine_sessions(sessions)
                .unwrap()
                .with_session_events(events, bus.clone())
                .with_workspaces(in_memory, bus.clone())
                .await
                .unwrap()
                .with_walkie_talkie(MailInMemory::default(), bus)
                .unwrap();
            let mounted = Arc::clone(&control.mounted);
            let (router, streams) = control.into_router();
            let socket = dir.path().join("daemon.sock");
            let listener = UnixListener::bind(&socket).unwrap();
            tokio::spawn(async move { axum::serve(listener, router).await });
            let client =
                ControlClient::new(ControlClientConfiguration::new(socket.clone())).unwrap();
            let fleet = komrade_fleet_client::FleetClient::new(client.clone());
            declare_acme(&fleet).await;
            fleet
                .declare_project(komrade_fleet_client::DeclareProject {
                    name: "widgets".parse().unwrap(),
                    factory: None,
                    aliases: vec![],
                    repositories: vec![],
                    default_repositories: vec![],
                    codes: BTreeMap::new(),
                    directory: Some(root.clone()),
                })
                .await
                .unwrap()
                .unwrap();
            let served = Self {
                socket,
                root,
                machine,
                fleet,
                sessions: komrade_sessions_client::SessionsClient::new(client.clone()),
                workspaces: komrade_workspaces_client::WorkspacesClient::new(client),
                stores,
                mounted,
                _streams: streams,
            };
            served.until_ready().await;
            served
        }

        async fn until_ready(&self) {
            let is_ready = async {
                loop {
                    let tree = self.workspaces.tree().await.unwrap();
                    let mut projects = tree.projects.iter();
                    if projects
                        .any(|it| it.status == komrade_workspaces_client::ProjectStatus::Ready)
                    {
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            };
            let in_time = tokio::time::timeout(LONG_ENOUGH, is_ready).await;
            in_time.expect("the project is searched");
        }

        /// The sessions as they are kept, by their terminals, once they are what `is_it` looks for.
        async fn kept_once(
            &self,
            is_it: impl Fn(&[komrade_machine::Session]) -> bool,
        ) -> Vec<komrade_machine::Session> {
            use komrade_machine::{Context, SessionStore};
            let becomes_it = async {
                loop {
                    let mut kept = self.machine.context().sessions().load().await.unwrap();
                    kept.sort_by_key(|session| session.terminal().to_string());
                    if is_it(&kept) {
                        return kept;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            };
            let in_time = tokio::time::timeout(LONG_ENOUGH, becomes_it).await;
            in_time.expect("the sessions become it")
        }

        async fn adopt_by_hand(&self) -> komrade_kernel::WorkspaceAddress {
            self.workspaces
                .adopt_worktree(komrade_workspaces_client::AdoptWorktree {
                    path: self.root.join("by-hand"),
                    name: None,
                })
                .await
                .unwrap()
                .unwrap()
                .address
        }

        async fn remove(&self, workspace: komrade_kernel::WorkspaceAddress) {
            self.workspaces
                .remove_workspace(komrade_workspaces_client::RemoveWorkspace {
                    workspace,
                    consent: komrade_workspaces_client::Consent::default(),
                    caller: None,
                })
                .await
                .unwrap()
                .unwrap();
        }

        fn alive(&self) -> Vec<String> {
            use komrade_pty::PtyBackend;
            let alive = self.machine.pty().unwrap().alive().unwrap();
            let mut names: Vec<_> = alive.into_iter().map(|pty| pty.name.to_string()).collect();
            names.sort();
            names
        }
    }

    #[tokio::test]
    async fn a_session_is_in_the_workspace_that_its_worktree_becomes_and_ends_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;

        let adopted = served.adopt_by_hand().await;
        let place = komrade_session::Place::Workspace {
            workspace: adopted.clone(),
        };
        let kept = served
            .kept_once(|kept| kept.iter().any(|session| session.place == place))
            .await;
        served.remove(adopted).await;

        assert_eq!(
            kept[0].terminal().as_str(),
            "by-hand",
            "it runs, so it keeps its name"
        );
        assert_eq!(served.alive(), ["Mine"]);
        assert!(served.kept_once(|_| true).await.is_empty());
    }

    /// Those who ask on this daemon, each look at them told with how many could not be woken.
    struct Looks(AskersHere, mpsc::UnboundedSender<usize>);

    impl komrade_questions::Askers for Looks {
        async fn still_asks(
            &self,
            asker: &komrade_questions::Asker,
        ) -> komrade_questions::StillAsks {
            self.0.still_asks(asker).await
        }

        async fn refs(
            &self,
            address: Option<&komrade_kernel::SessionAddress>,
        ) -> Vec<komrade_questions::QuestionRef> {
            self.0.refs(address).await
        }

        async fn in_terminals(
            &self,
        ) -> Result<komrade_questions::SeenInTerminals, komrade_questions::AskersError> {
            let seen = self.0.in_terminals().await?;
            let not_woken = seen.all.iter();
            let not_woken = not_woken.filter(|it| it.on == komrade_questions::StandsStillOn::Mail);
            self.1.send(not_woken.count()).unwrap();
            Ok(seen)
        }
    }

    #[tokio::test]
    async fn an_agent_that_could_not_be_woken_is_on_the_list_until_it_goes_on_and_no_longer() {
        use komrade_control_server::FeatureServer as _;
        use komrade_sessions_client::{AgentCli, AgentEvent, AgentState, ReportAgent, Speaker};
        use komrade_walkie_talkie::{
            AgentProcess, Kind, Moment, SendMessage, TakeDelivery, Takes, Turn,
        };

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        served.adopt_by_hand().await;
        let id = komrade_session::SessionId::from("a1b2c3d4");
        let report = |order, event| ReportAgent {
            session: id.clone(),
            cli: AgentCli::Claude,
            run: "run-1".to_owned(),
            process: Some(100),
            at: nine(),
            order,
            conversation: Some("7c41e0b2".to_owned()),
            event,
            wants: None,
        };
        let became = |status| AgentEvent::Became {
            status,
            who: Speaker::Agent,
        };
        // This daemon hears of no one who waits for the agent, as after a restart.
        for report in [
            report(1, AgentEvent::Started),
            report(2, became(AgentState::Working)),
            report(3, became(AgentState::Done)),
        ] {
            served.sessions.report_agent(report).await.unwrap().unwrap();
        }
        let token = served.sessions.take_session_token(id.clone()).await;
        let address = token.unwrap().unwrap().address;
        let mail = served.mounted.mail.get().unwrap();
        let message = SendMessage {
            request: komrade_walkie_talkie::RequestId::new("request-1").unwrap(),
            to: address.clone().unwrap().to_string(),
            near: None,
            kind: Kind::Note,
            subject: komrade_walkie_talkie::Subject::new("The build is green").unwrap(),
            body: komrade_walkie_talkie::Body::default(),
            within: None,
        };
        mail.send(message).await.unwrap().unwrap();

        let (looks, mut looked) = mpsc::unbounded_channel();
        let askers = AskersHere {
            mounted: Arc::clone(&served.mounted),
        };
        let config = komrade_questions::QuestionsConfig {
            look_every: std::time::Duration::from_secs(3_600),
            ..komrade_questions::QuestionsConfig::default()
        };
        let started = QuestionsServer::start(
            Looks(askers, looks),
            komrade_questions_server::NoMail,
            komrade_questions::MemoryQuestionStore::new(),
            config,
            RunId::from_random_bits(7),
        );
        let (questions, _events) = started.await.unwrap();
        served.mounted.questions.get_or_init(|| questions.clone());
        questions.followers_changed(1);
        let mut looks_until = async |expected| {
            let looks = async { while looked.recv().await.unwrap() != expected {} };
            let in_time = tokio::time::timeout(LONG_ENOUGH, looks).await;
            in_time.expect("the list looks again at once");
        };
        looks_until(1).await;

        let take = TakeDelivery {
            agent: AgentProcess {
                run: "run-1".to_owned(),
                process: 100,
            },
            turn: Turn {
                conversation: "7c41e0b2".to_owned(),
                prompt: "mine".to_owned(),
            },
            moment: Moment::Prompt,
            takes: Takes::Mail,
            order: 4,
            characters: 9_000,
        };
        let asks = komrade_walkie_talkie_server::SessionAsks {
            id: id.clone(),
            address,
        };
        served
            .sessions
            .report_agent(report(4, became(AgentState::Working)))
            .await
            .unwrap()
            .unwrap();
        mail.take_delivery(asks, take).await.unwrap().unwrap();

        looks_until(0).await;
    }

    /// No command of the agent waits, so each answer goes as mail, and nothing else tells the agent that it is there.
    #[tokio::test]
    async fn an_answer_that_goes_as_mail_wakes_its_agent_and_so_does_one_that_i_changed() {
        use komrade_control_api::Actor;
        use komrade_control_server::FeatureServer as _;
        use komrade_questions_api::{
            Answer, AnsweredWhere, Ask, Asked, Choice, Facts, Part, PartGiven, Pick, QuestionText,
            QuestionsOperation, Standing,
        };
        use komrade_sessions_client::{AgentCli, AgentEvent, AgentState, ReportAgent, Speaker};
        use komrade_walkie_talkie_client::{
            AgentProcess, Delivery, DeliveryPrinted, Moment, TakeDelivery, Takes, Turn, WaitToWake,
            Wake, WalkieTalkieClient,
        };

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        served.adopt_by_hand().await;
        let id = komrade_session::SessionId::from("a1b2c3d4");
        let conversation = || "7c41e0b2".to_owned();
        let report = async |order, event| {
            let report = ReportAgent {
                session: id.clone(),
                cli: AgentCli::Claude,
                run: "run-1".to_owned(),
                process: Some(100),
                at: nine(),
                order,
                conversation: Some(conversation()),
                event,
                wants: None,
            };
            served.sessions.report_agent(report).await.unwrap().unwrap();
        };
        let became = |status| AgentEvent::Became {
            status,
            who: Speaker::Agent,
        };
        report(1, AgentEvent::Started).await;
        let taken = served.sessions.take_session_token(id.clone()).await;
        let taken = taken.unwrap().unwrap();
        let configuration = ControlClientConfiguration {
            token: Some(taken.token),
            ..ControlClientConfiguration::new(served.socket.clone())
        };
        let mail = WalkieTalkieClient::new(ControlClient::new(configuration).unwrap());
        let agent = || AgentProcess {
            run: "run-1".to_owned(),
            process: 100,
        };

        let config = QuestionsConfig {
            mailed_after: std::time::Duration::from_millis(1),
            ..QuestionsConfig::default()
        };
        let started = QuestionsServer::start(
            AskersHere {
                mounted: Arc::clone(&served.mounted),
            },
            CouriersHere {
                mounted: Arc::clone(&served.mounted),
            },
            komrade_questions::MemoryQuestionStore::new(),
            config,
            RunId::from_random_bits(7),
        );
        let (questions, _events) = started.await.unwrap();
        let question: komrade_kernel::QuestionId =
            "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8".parse().unwrap();
        let choice = |answer: &str| Choice {
            answer: QuestionText::new(answer),
            leads_to: None,
        };
        let ask = Ask {
            id: question.clone(),
            speaker: komrade_questions_api::Speaker {
                run: "run-1".to_owned(),
                process: Some(100),
                helper: None,
                prompt: None,
                order: 2,
            },
            standing: Standing::WorksOn,
            asked: Asked::Choice {
                parts: vec![Part {
                    text: QuestionText::new("Which colour?"),
                    title: None,
                    background: None,
                    choices: vec![choice("Red"), choice("Blue")],
                    advice: None,
                    pick: Pick::One,
                    is_cut: false,
                }],
            },
            facts: Facts::default(),
            asked_at: nine(),
            answered: AnsweredWhere::Here,
            ticket: None,
        };
        let its = Actor::Session {
            id: id.clone(),
            address: taken.address,
        };
        questions.carry_out(its, QuestionsOperation::Ask(ask)).await;

        let mut told = Vec::new();
        let mut instead_of = None;
        for (turn, number) in [(1, 2), (2, 1)] {
            report(turn * 10, became(AgentState::Working)).await;
            report(turn * 10 + 1, became(AgentState::Done)).await;
            let wait = WaitToWake {
                agent: agent(),
                conversation: conversation(),
                since: turn * 10 + 1,
            };
            let answer = Answer {
                id: question.clone(),
                given: vec![PartGiven {
                    answers: [number].into(),
                    words: None,
                }],
                instead_of,
            };
            let answers = questions.carry_out(Actor::Me, QuestionsOperation::Answer(answer));
            let (woken, _) = tokio::join!(mail.wait_to_wake(&wait), answers);
            assert!(matches!(woken, Ok(Ok(Wake::Now { .. }))), "{woken:?}");

            report(turn * 10 + 2, became(AgentState::Working)).await;
            let take = |moment, order| TakeDelivery {
                agent: agent(),
                turn: Turn {
                    conversation: conversation(),
                    prompt: format!("prompt-{turn}"),
                },
                moment,
                takes: Takes::Mail,
                order,
                characters: 9_000,
            };
            let first_hook = take(Moment::Prompt, turn * 10 + 3);
            let handed = mail.take_delivery(&first_hook).await;
            let Delivery::Mail(handed) = handed.unwrap().unwrap() else {
                panic!("only the end of a turn is answered so")
            };
            told.extend(handed.messages.into_iter().map(|it| it.body));
            let printed = DeliveryPrinted {
                agent: agent(),
                taken: turn * 10 + 3,
                order: turn * 10 + 4,
            };
            mail.delivery_printed(&printed).await.unwrap().unwrap();
            // It goes on, so it read that one, which wakes it no more.
            let next = take(Moment::ToolBoundary, turn * 10 + 5);
            mail.take_delivery(&next).await.unwrap().unwrap();

            let list = questions.snapshot().await.unwrap().state;
            let over = list.over(&question).expect("it went as mail");
            instead_of = over.last_answer().map(|it| it.at);
        }

        let [first, changed] = told.as_slice() else {
            panic!("each is handed over once: {}", told.len())
        };
        assert!(first.as_str().ends_with("2. Blue"));
        assert!(changed.as_str().contains("does not count any more"));
    }

    /// While it is remembered that nothing is unread, it is not even looked who asks.
    #[tokio::test]
    async fn the_mail_looks_again_when_a_session_may_read_that_of_another_workspace() {
        use komrade_machine::Context;
        use komrade_session::SessionsEvent;
        use komrade_sessions_client::{AgentCli, AgentEvent, AgentState, ReportAgent, Speaker};
        use komrade_walkie_talkie::{
            AgentProcess, DeliveryError, Moment, TakeDelivery, Takes, Turn,
        };

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        served.adopt_by_hand().await;
        let id = komrade_session::SessionId::from("a1b2c3d4");
        let (agent, another) = (100, 200);
        let report = |order, event| ReportAgent {
            session: id.clone(),
            cli: AgentCli::Claude,
            run: "run-1".to_owned(),
            process: Some(agent),
            at: nine(),
            order,
            conversation: None,
            wants: None,
            event,
        };
        let works = AgentEvent::Became {
            status: AgentState::Working,
            who: Speaker::Agent,
        };
        for report in [report(1, AgentEvent::Started), report(2, works)] {
            served.sessions.report_agent(report).await.unwrap().unwrap();
        }
        let token = served.sessions.take_session_token(id.clone()).await;
        let address = token.unwrap().unwrap().address;
        let mail = served.mounted.mail.get().unwrap();
        let order = std::cell::Cell::new(0);
        let take = async |process| {
            order.set(order.get() + 1);
            let asks = komrade_walkie_talkie_server::SessionAsks {
                id: id.clone(),
                address: address.clone(),
            };
            let take = TakeDelivery {
                agent: AgentProcess {
                    run: "run-1".to_owned(),
                    process,
                },
                turn: Turn {
                    conversation: "conversation-1".to_owned(),
                    prompt: "prompt-1".to_owned(),
                },
                moment: Moment::ToolBoundary,
                takes: Takes::Mail,
                order: order.get(),
                characters: 9_000,
            };
            mail.take_delivery(asks, take).await.unwrap()
        };
        let in_time = async |becomes_it: std::pin::Pin<Box<dyn Future<Output = ()> + '_>>| {
            let in_time = tokio::time::timeout(LONG_ENOUGH, becomes_it).await;
            in_time.expect("the mail hears of it");
        };

        enum Told {
            Event(Box<SessionsEvent>),
            /// More than one listener keeps up with, and nothing of what the mail hears.
            TooMany,
        }
        for told in [
            Told::Event(Box::new(SessionsEvent::ConversationKept { id: id.clone() })),
            Told::Event(Box::new(SessionsEvent::RecordsReadable)),
            Told::Event(Box::new(SessionsEvent::SessionsPlaced {
                ids: vec![id.clone()],
            })),
            Told::TooMany,
        ] {
            // The adoption may be told of still.
            in_time(Box::pin(async {
                loop {
                    take(agent).await.unwrap();
                    if take(another).await.is_ok() {
                        return;
                    }
                }
            }))
            .await;

            match told {
                Told::Event(event) => served.machine.context().tell(*event),
                Told::TooMany => {
                    let bus = MemoryBus::new(std::num::NonZeroUsize::MIN);
                    let subscription = bus.subscribe().await.unwrap();
                    for _ in 0..3 {
                        let left = ReviewEvent::ChangeLeft { change: change() };
                        bus.publish(FeatureEvent::Review(left)).await.unwrap();
                    }
                    tokio::spawn(follow_bus(subscription, Arc::clone(&served.mounted)));
                }
            }

            in_time(Box::pin(async {
                while take(another).await != Err(DeliveryError::NotItsAgent) {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            }))
            .await;
        }
    }

    #[tokio::test]
    async fn what_a_hook_reports_of_an_agent_is_an_entry_of_its_session_when_i_would_look_for_it() {
        use journal_wire::{AgentStatus, WaitsFor};
        use komrade_sessions_client::{AgentCli, AgentEvent, AgentState, BlockedOn, Speaker};

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let became = |status| AgentEvent::Became {
            status,
            who: Speaker::Agent,
        };
        let on_permission = AgentState::Blocked {
            on: Some(BlockedOn::Permission),
        };
        let turn = [
            AgentEvent::Started,
            became(AgentState::Working),
            // A hook grants this one at once, and I am asked for the next.
            became(on_permission),
            became(AgentState::Working),
            became(on_permission),
            AgentEvent::Waits {
                on: BlockedOn::Permission,
            },
            became(AgentState::Working),
            became(AgentState::Done),
        ];
        for (order, event) in (1..).zip(turn) {
            let report = komrade_sessions_client::ReportAgent {
                session: "a1b2c3d4".into(),
                cli: AgentCli::Claude,
                run: "one".to_owned(),
                process: None,
                at: nine(),
                order,
                conversation: None,
                wants: None,
                event,
            };
            served.sessions.report_agent(report).await.unwrap().unwrap();
        }

        let journal = journal_at(&served.socket);
        let statuses = async {
            loop {
                let entries = journal.tail().await.unwrap().entries;
                let of_agents = entries.into_iter().filter_map(|entry| match entry.kind {
                    journal_wire::Kind::SessionStatusChanged {
                        from,
                        to,
                        became_at,
                    } => {
                        assert_eq!(became_at, nine());
                        assert!(matches!(
                            entry.subject,
                            Some(journal_wire::Subject::Session { ref id, .. })
                                if id.as_str() == "a1b2c3d4"
                        ));
                        Some((from, to))
                    }
                    _ => None,
                });
                let statuses: Vec<_> = of_agents.collect();
                if statuses.iter().any(|(_, to)| *to == AgentStatus::Done) {
                    return statuses;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        let statuses = tokio::time::timeout(LONG_ENOUGH, statuses).await;
        let statuses = statuses.expect("each report has its entry");

        let blocked = AgentStatus::Blocked {
            on: Some(WaitsFor::Permission),
        };
        let working = AgentStatus::Working;
        assert_eq!(statuses, [(working, blocked), (working, AgentStatus::Done)]);
    }

    #[tokio::test]
    async fn a_session_shows_its_token_on_the_socket_and_a_changed_one_reaches_no_feature() {
        use komrade_control_client::{SendError, StreamError, SubjectStreamError};
        use komrade_sessions_client::{Actor, SessionsClient, Token};

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let adopted = served.adopt_by_hand().await;
        let showing = |token: Token| {
            let configuration = ControlClientConfiguration {
                token: Some(token),
                ..ControlClientConfiguration::new(served.socket.clone())
            };
            ControlClient::new(configuration).unwrap()
        };

        let id = komrade_session::SessionId::from("a1b2c3d4");
        let taken = served.sessions.take_session_token(id.clone()).await;
        let taken = taken.unwrap().unwrap();
        let mine = served.sessions.who_am_i().await.unwrap().unwrap();
        let client = SessionsClient::new(showing(taken.token.clone()));
        let its = client.who_am_i().await.unwrap().unwrap();

        assert_eq!(mine, Actor::Me);
        let Actor::Session { id: of, address } = its else {
            panic!("the token proves a session, and not {its:?}")
        };
        assert_eq!(of, id);
        assert_eq!(address, taken.address);
        let expected = komrade_kernel::SessionAddress {
            session: "by-hand".parse().unwrap(),
            workspace: adopted,
        };
        assert_eq!(address, Some(expected));

        let changed = Token::new(format!("{}0", taken.token.reveal())).unwrap();
        let client = showing(changed);
        let sessions = SessionsClient::new(client.clone());
        let workspaces = komrade_workspaces_client::WorkspacesClient::new(client);
        let asked = sessions.who_am_i().await.unwrap_err();
        assert!(matches!(&*asked, SendError::NotProven { .. }), "{asked:?}");
        let followed = workspaces.follow().await.map(|_| ()).unwrap_err();
        assert_eq!(followed, StreamError::NotProven);
        let view = komrade_sessions_client::TerminalView {
            size: komrade_sessions_client::TerminalSize::new(80, 24).unwrap(),
            sizing: komrade_sessions_client::Sizing::GivesWay,
        };
        let attached = sessions.follow_terminal(id, view).await.map(|_| ());
        assert_eq!(*attached.unwrap_err(), SubjectStreamError::NotProven);
    }

    #[tokio::test]
    async fn the_tab_of_a_session_goes_when_it_ends_and_the_layout_with_its_workspace() {
        use komrade_workspaces_client::{
            LayoutChange, PaneId, PaneTab, PlaceTab, StreamMessage, TabPlace, Way,
        };

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let workspace = served.adopt_by_hand().await;
        let mut followed = served.workspaces.follow_layouts().await.unwrap();
        let mut next = async || {
            let message = tokio::time::timeout(LONG_ENOUGH, followed.next()).await;
            message.expect("it is told in time").unwrap()
        };
        let StreamMessage::Snapshot(before) = next().await else {
            panic!("the snapshot comes first");
        };

        let session = PaneTab::Session {
            id: "a1b2c3d4".into(),
        };
        let place = |tab: PaneTab| PlaceTab {
            workspace: workspace.clone(),
            sessions: vec!["a1b2c3d4".into()],
            tab,
            at: TabPlace::Beside {
                pane: PaneId(1),
                way: Way::Right,
            },
        };
        let placed = served.workspaces.place_tab(place(PaneTab::Changes)).await;
        let placed = placed.unwrap().unwrap();
        let told = next().await;
        let ended = komrade_sessions_client::EndSession {
            id: "a1b2c3d4".into(),
            caller: None,
        };
        served.sessions.end_session(ended).await.unwrap().unwrap();
        let without = next().await;
        served.remove(workspace.clone()).await;
        let removed = next().await;

        assert!(before.state.layouts.is_empty());
        let tabs = |layout: &komrade_workspaces_client::WorkspaceLayout| -> Vec<Vec<PaneTab>> {
            let panes = layout.root.panes();
            panes.iter().map(|pane| pane.tabs.clone()).collect()
        };
        assert_eq!(
            tabs(&placed.layout),
            [vec![session], vec![PaneTab::Changes]]
        );
        let layout_in = |message: StreamMessage<_, LayoutChange>| match message {
            StreamMessage::Change(change) => change.change,
            other => panic!("no other message: {other:?}"),
        };
        assert_eq!(
            layout_in(told),
            LayoutChange::LayoutChanged {
                layout: placed.layout
            }
        );
        let LayoutChange::LayoutChanged { layout } = layout_in(without) else {
            panic!("it is another layout");
        };
        assert_eq!(tabs(&layout), [[PaneTab::Changes]]);
        assert_eq!(
            layout_in(removed),
            LayoutChange::LayoutRemoved { workspace }
        );
    }

    /// Ending the session `by-hand` with its worktree, agreeing to `lose` that.
    fn with_its_worktree(
        lose: Option<komrade_sessions_client::WorkToLose>,
    ) -> komrade_sessions_client::EndSessionWithWorktree {
        komrade_sessions_client::EndSessionWithWorktree {
            id: "a1b2c3d4".into(),
            caller: None,
            lose,
        }
    }

    #[tokio::test]
    async fn the_terminal_of_a_session_is_followed_on_the_socket_until_its_follower_leaves() {
        use komrade_sessions_client::{Received, Sizing, TerminalSize, TerminalView};

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let name = komrade_pty::PtyName::from("by-hand");
        let pty = served.machine.pty().unwrap();
        let attached = async |count: usize| {
            let so_many = async {
                while pty.open_streams(&name) != count {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            };
            let in_time = tokio::time::timeout(LONG_ENOUGH, so_many).await;
            in_time.expect("so many followers are attached");
        };
        let front = TerminalView {
            size: TerminalSize::new(120, 40).unwrap(),
            sizing: Sizing::Fits,
        };

        let following = served.sessions.follow_terminal("a1b2c3d4".into(), front);
        let (mut reader, writer) = following.await.unwrap();
        attached(1).await;
        pty.print(&name, b"$ ");
        let drawn = tokio::time::timeout(LONG_ENOUGH, reader.next()).await;
        drop((reader, writer));
        attached(0).await;

        assert_eq!(drawn.unwrap().unwrap(), Received::Bytes(b"$ ".to_vec()));
    }

    #[tokio::test]
    async fn a_made_worktree_goes_with_its_session_once_i_agreed_to_what_it_holds_now() {
        use komrade_sessions_client::{EndSessionError, WorkToLose};

        let dir = tempfile::tempdir().unwrap();
        let head = komrade_workspaces::HeadAt {
            commit: HEAD.to_owned(),
            unpushed: 2,
        };
        let served = WithSessions::with_commits(&dir, [], Some(head)).await;
        let end = async |lose| {
            let ended = served
                .sessions
                .end_session_with_worktree(with_its_worktree(lose))
                .await;
            ended.unwrap()
        };

        let refused = end(None).await;
        let holds = WorkToLose {
            unpushed: 2,
            head: Some(HEAD.to_owned()),
            ..WorkToLose::default()
        };
        let one_since = end(Some(WorkToLose {
            unpushed: 1,
            ..holds.clone()
        }))
        .await;
        let after_refusing = served.alive();
        let ended = end(Some(holds.clone())).await;

        let would_be_lost = Err(EndSessionError::WorkWouldBeLost {
            directory: served.root.join("by-hand"),
            lose: Box::new(holds),
        });
        assert_eq!(refused, would_be_lost);
        assert_eq!(one_since, would_be_lost);
        assert_eq!(after_refusing, ["Mine", "by-hand"]);
        assert!(ended.is_ok(), "{ended:?}");
        assert_eq!(served.alive(), ["Mine"]);
    }

    #[tokio::test]
    async fn the_worktree_of_a_workspace_never_goes_with_a_session() {
        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let workspace = served.adopt_by_hand().await;

        let refused = served
            .sessions
            .end_session_with_worktree(with_its_worktree(None))
            .await;

        assert_eq!(
            refused.unwrap(),
            Err(komrade_sessions_client::EndSessionError::InWorkspace { workspace })
        );
        assert_eq!(served.alive(), ["Mine", "by-hand"]);
    }

    #[tokio::test]
    async fn a_tmux_session_of_my_own_is_no_workspace_and_holds_up_the_end_of_none() {
        use komrade_pty::PtyBackend;
        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let adopted = served.adopt_by_hand().await;
        let before = served.workspaces.tree().await.unwrap();

        let pty = served.machine.pty().unwrap();
        for (name, directory) in [
            ("notes", dir.path().to_path_buf()),
            ("in-the-clone", served.root.join("main")),
        ] {
            pty.spawn_shell(&komrade_pty::PtyName::new(name), &directory)
                .unwrap();
        }
        let listed = served
            .sessions
            .follow()
            .await
            .unwrap()
            .next()
            .await
            .unwrap();
        let tree = served.workspaces.tree().await.unwrap();
        served.remove(adopted).await;

        let komrade_control_api::StreamMessage::Snapshot(listed) = listed else {
            panic!("a stream starts with the whole state");
        };
        let names: Vec<_> = listed.state.terminals.iter().map(|it| &it.name).collect();
        assert_eq!(names, ["Mine", "in-the-clone", "notes"]);
        assert_eq!(tree.projects, before.projects);
        assert_eq!(tree.outside, before.outside);
        assert_eq!(served.alive(), ["Mine", "in-the-clone", "notes"]);
    }

    #[tokio::test]
    async fn a_project_goes_once_its_workspaces_are_archived_or_removed() {
        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let remove = || {
            served
                .fleet
                .remove_project(komrade_fleet_client::RemoveProject {
                    project: "widgets".parse().unwrap(),
                })
        };
        let adopted = served.adopt_by_hand().await;

        let refused = remove().await.unwrap();
        served
            .workspaces
            .archive_workspace(komrade_workspaces_client::ArchiveWorkspace {
                workspace: adopted.clone(),
                consent: komrade_workspaces_client::Consent::default(),
                caller: None,
            })
            .await
            .unwrap()
            .unwrap();
        let removed = remove().await.unwrap();

        assert_eq!(
            refused,
            Err(komrade_fleet_client::RemoveProjectError::HasWorkspaces {
                project: "widgets".parse().unwrap(),
                workspaces: vec![adopted],
            })
        );
        assert_eq!(removed.unwrap().name, "widgets");
    }

    #[tokio::test]
    async fn an_adopted_clone_does_not_keep_its_project_and_is_no_workspace_of_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let adopted = served
            .workspaces
            .adopt_worktree(komrade_workspaces_client::AdoptWorktree {
                path: served.root.join("main"),
                name: None,
            })
            .await
            .unwrap()
            .unwrap();

        let removed = served
            .fleet
            .remove_project(komrade_fleet_client::RemoveProject {
                project: "widgets".parse().unwrap(),
            })
            .await
            .unwrap();
        let dropped = async {
            use komrade_workspaces::WorkspaceStore;
            loop {
                let kept = served.stores.load(&"widgets".parse().unwrap()).await;
                if kept.unwrap().retired.contains(&adopted.address) {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };

        assert_eq!(removed.unwrap().name, "widgets");
        let in_time = tokio::time::timeout(LONG_ENOUGH, dropped).await;
        in_time.expect("its record is dropped");
    }

    #[tokio::test]
    async fn a_workspace_stays_while_an_agent_in_it_works_until_its_session_is_named() {
        use komrade_workspaces_client::{
            Consent, EndWorkspaceError, RemoveWorkspace, SessionThere, ToGiveUp,
        };

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let adopted = served.adopt_by_hand().await;
        let report = |order, event| komrade_sessions_client::ReportAgent {
            session: "a1b2c3d4".into(),
            cli: komrade_sessions_client::AgentCli::Claude,
            run: "one".to_owned(),
            process: None,
            at: nine(),
            order,
            conversation: None,
            wants: None,
            event,
        };
        let works = komrade_sessions_client::AgentEvent::Became {
            status: komrade_sessions_client::AgentState::Working,
            who: komrade_sessions_client::Speaker::Agent,
        };
        for report in [
            report(1, komrade_sessions_client::AgentEvent::Started),
            report(2, works),
        ] {
            served.sessions.report_agent(report).await.unwrap().unwrap();
        }
        let remove = |end_sessions| {
            served.workspaces.remove_workspace(RemoveWorkspace {
                workspace: adopted.clone(),
                consent: Consent {
                    end_sessions,
                    ..Consent::default()
                },
                caller: None,
            })
        };

        let refused = remove([].into()).await.unwrap();
        let alive = served.alive();
        let removed = remove(["a1b2c3d4".into()].into()).await.unwrap();

        assert_eq!(
            refused,
            Err(EndWorkspaceError::ConsentNeeded {
                workspace: adopted.clone(),
                unfinished: None,
                to_give_up: Box::new(ToGiveUp {
                    working: vec![SessionThere {
                        id: "a1b2c3d4".into(),
                        terminal: "by-hand".into(),
                    }],
                    ..ToGiveUp::default()
                }),
            })
        );
        assert_eq!(alive, ["Mine", "by-hand"]);
        assert!(removed.is_ok(), "{removed:?}");
        assert_eq!(served.alive(), ["Mine"]);
    }

    #[tokio::test]
    async fn a_worktree_that_nobody_adopted_goes_with_its_session_when_that_is_named() {
        use komrade_workspaces_client::{RemoveWorktree, RemoveWorktreeError, SessionThere};

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let path = served.root.join("by-hand");

        let remove = |end_sessions| {
            served.workspaces.remove_worktree(RemoveWorktree {
                path: path.clone(),
                lose_work: [path.clone()].into(),
                end_sessions,
            })
        };

        let refused = remove([].into()).await.unwrap();
        let alive = served.alive();
        let removed = remove(["a1b2c3d4".into()].into()).await.unwrap();

        assert_eq!(
            refused,
            Err(RemoveWorktreeError::HoldsSessions {
                path: path.clone(),
                sessions: vec![SessionThere {
                    id: "a1b2c3d4".into(),
                    terminal: "by-hand".into(),
                }],
            })
        );
        assert_eq!(alive, ["Mine", "by-hand"]);
        assert_eq!(removed.unwrap().path, path);
        assert_eq!(served.alive(), ["Mine"], "I started it by hand");
        assert!(served.kept_once(|_| true).await.is_empty());
    }

    #[tokio::test]
    async fn no_project_is_removed_while_the_workspaces_do_not_run() {
        use komrade_fleet::ProjectWorkspaces;

        let left = WorkspacesInProjects(Arc::default())
            .left_in(&"widgets".parse().unwrap())
            .await;

        assert_eq!(
            left.unwrap_err().reason,
            "the workspaces do not run in this daemon"
        );
    }

    #[tokio::test]
    async fn a_worktree_that_was_adopted_a_moment_ago_takes_its_session_along() {
        use komrade_machine::{Context, SessionStore};

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;

        let adopted = served.adopt_by_hand().await;
        // The adoption was answered, so the record says it already, to a `komrade session rm` too.
        let kept = served.machine.context().sessions().load().await.unwrap();
        let place = komrade_session::Place::Workspace {
            workspace: adopted.clone(),
        };
        served.remove(adopted).await;

        assert_eq!(kept[0].place, place);
        assert_eq!(served.alive(), ["Mine"]);
    }

    #[tokio::test]
    async fn a_session_that_starts_while_its_workspace_goes_ends_once_that_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let adopted = served.adopt_by_hand().await;
        let held = served.stores.removal.lock().await;

        // What ran in the workspace has ended, and its record is not removed yet.
        let starts_meanwhile = async {
            served.stores.removes.notified().await;
            let ended = served.alive();
            let opts = komrade_machine::StartInDirectoryOpts {
                directory: served.root.join("by-hand"),
                place: komrade_session::Place::Workspace {
                    workspace: adopted.clone(),
                },
                name: None,
                prompt: None,
                asked_by: komrade_kernel::AskedBy::Me,
            };
            let started = served.machine.start_in_directory(opts).await;
            started.unwrap();
            let alive = served.alive();
            drop(held);
            (ended, alive)
        };
        let ((ended, alive), ()) = tokio::join!(starts_meanwhile, served.remove(adopted.clone()));

        assert_eq!(ended, ["Mine"]);
        assert_eq!(alive, ["Mine", "widgets/by-hand/terminal"]);
        served.kept_once(<[_]>::is_empty).await;
        assert_eq!(served.alive(), ["Mine"]);
    }

    #[tokio::test]
    async fn the_first_session_of_a_workspace_starts_in_it_once_it_is_made() {
        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;

        let started = served
            .workspaces
            .start_workspace(komrade_workspaces_client::StartWorkspace {
                project: "widgets".parse().unwrap(),
                folders: vec![],
                prompt: "fix the inbox".into(),
                name: Some("fix-inbox".parse().unwrap()),
                branch: None,
                repositories: vec![WIDGETS.parse().unwrap()],
                base: None,
                parent: None,
                placement: komrade_workspaces_client::Placement::Anywhere,
                first_session: Some(komrade_workspaces_client::FirstSession::Shell),
            })
            .await
            .unwrap()
            .unwrap();
        let kept = served.kept_once(|kept| kept.len() == 2).await;
        let first = kept.last().unwrap();
        // The record is kept before the terminal is started, and the end waits for both.
        served.remove(started.address.clone()).await;

        assert_eq!(first.terminal().as_str(), "widgets/fix-inbox/terminal");
        assert_eq!(first.path, served.root.join("fix-inbox"));
        assert_eq!(
            first.place,
            komrade_session::Place::Workspace {
                workspace: started.address
            }
        );
        assert_eq!(served.alive(), ["Mine", "by-hand"]);
    }

    /// Starting `widgets/fix-inbox` with a session that runs `runs`.
    fn fix_inbox_with(
        runs: komrade_start_api::Runs,
    ) -> komrade_start_api::StartWorkspaceWithSession {
        komrade_start_api::StartWorkspaceWithSession {
            workspace: komrade_workspaces_client::StartWorkspace {
                project: "widgets".parse().unwrap(),
                folders: vec![],
                prompt: "fix the inbox".into(),
                name: Some("fix-inbox".parse().unwrap()),
                branch: None,
                repositories: vec![WIDGETS.parse().unwrap()],
                base: None,
                parent: None,
                placement: komrade_workspaces_client::Placement::Anywhere,
                first_session: Some(komrade_workspaces_client::FirstSession::Shell),
            },
            runs,
        }
    }

    #[tokio::test]
    async fn a_workspace_starts_with_one_session_for_whoever_asked_and_the_second_time_is_refused()
    {
        use journal_wire::{Actor, Kind};
        use komrade_start_api::{Runs, StartWithSessionError};

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        served.adopt_by_hand().await;
        let taken = served.sessions.take_session_token("a1b2c3d4".into()).await;
        let configuration = ControlClientConfiguration {
            token: Some(taken.unwrap().unwrap().token),
            ..ControlClientConfiguration::new(served.socket.clone())
        };
        let its = ControlClient::new(configuration).unwrap();

        let started = its
            .send(fix_inbox_with(Runs::Shell))
            .await
            .unwrap()
            .unwrap();
        let refused = its.send(fix_inbox_with(Runs::Shell)).await.unwrap();

        let address = started.workspace.address.clone();
        assert_eq!(address.to_string(), "widgets/fix-inbox");
        assert_eq!(
            started.workspace.first_session, None,
            "it would be a second one"
        );
        assert_eq!(
            started.session.place,
            komrade_sessions_client::Place::Workspace { workspace: address }
        );
        assert_eq!(started.session.directory, served.root.join("fix-inbox"));
        assert!(
            matches!(refused, Err(StartWithSessionError::NotMade { .. })),
            "{refused:?}"
        );
        let terminals = ["Mine", "by-hand", "widgets/fix-inbox/terminal"];
        assert_eq!(served.alive(), terminals);

        let journal = journal_at(&served.socket);
        let started = async {
            loop {
                let entries = journal.tail().await.unwrap().entries;
                if let Some(entry) = entries.iter().find(|it| it.kind == Kind::SessionStarted) {
                    return entry.actor.clone();
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        let actor = tokio::time::timeout(LONG_ENOUGH, started).await.unwrap();
        let address = "by-hand@widgets/by-hand".parse().unwrap();
        assert_eq!(actor, Some(Actor::Session { address }));
    }

    #[tokio::test]
    async fn a_workspace_whose_agent_does_not_start_stays_and_the_answer_says_why() {
        use komrade_sessions_client::{AgentCli, AgentToStart, StartSessionError};
        use komrade_start_api::{Runs, StartWithSessionError};

        let dir = tempfile::tempdir().unwrap();
        // It knows no command that becomes an agent.
        let served = WithSessions::served(&dir).await;
        let control =
            ControlClient::new(ControlClientConfiguration::new(served.socket.clone())).unwrap();
        let agent = AgentToStart {
            cli: AgentCli::Claude,
            model: None,
            message: None,
        };

        let refused = control.send(fix_inbox_with(Runs::Agent { agent })).await;

        let Err(StartWithSessionError::SessionNotStarted { workspace, error }) = refused.unwrap()
        else {
            panic!("its agent cannot start");
        };
        assert!(
            matches!(error, StartSessionError::NotStarted { .. }),
            "{error}"
        );
        let tree = served.workspaces.tree().await.unwrap();
        assert_eq!(tree.projects[0].contents.workspaces, [*workspace]);
    }

    #[tokio::test]
    async fn the_session_starts_also_when_the_client_left_before_the_workspace_was_made() {
        use komrade_control_server::FeatureServer as _;
        use komrade_start_api::{Runs, StartOperation};

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        let held = served.stores.saving.lock().await;
        let start = StartServer::over(Arc::clone(&served.mounted));
        let operation = StartOperation::StartWorkspaceWithSession(fix_inbox_with(Runs::Shell));

        tokio::select! {
            reply = start.carry_out(komrade_control_api::Actor::Me, operation) => panic!("{reply:?}"),
            () = served.stores.saves.notified() => {}
        }
        drop(held);

        let kept = served.kept_once(|kept| kept.len() == 2).await;
        assert_eq!(kept[1].terminal().as_str(), "widgets/fix-inbox/terminal");
    }

    #[tokio::test]
    async fn nothing_is_said_of_a_start_while_the_workspaces_do_not_run() {
        use komrade_control_server::{FeatureServer as _, Reply};
        use komrade_start_api::{Runs, StartOperation};

        let start = StartServer::over(Arc::default());
        let operation = StartOperation::StartWorkspaceWithSession(fix_inbox_with(Runs::Shell));

        let reply = start.carry_out(komrade_control_api::Actor::Me, operation);
        assert_eq!(reply.await, Reply::unavailable());
    }

    #[tokio::test]
    async fn what_a_session_asks_for_is_in_the_journal_as_its_own_and_what_i_ask_for_as_mine() {
        use journal_wire::{Actor, Kind};

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        served.adopt_by_hand().await;
        let taken = served.sessions.take_session_token("a1b2c3d4".into()).await;
        let configuration = ControlClientConfiguration {
            token: Some(taken.unwrap().unwrap().token),
            ..ControlClientConfiguration::new(served.socket.clone())
        };
        let its = ControlClient::new(configuration).unwrap();

        let started = komrade_workspaces_client::WorkspacesClient::new(its)
            .start_workspace(komrade_workspaces_client::StartWorkspace {
                project: "widgets".parse().unwrap(),
                folders: vec![],
                prompt: "fix the inbox".into(),
                name: Some("fix-inbox".parse().unwrap()),
                branch: None,
                repositories: vec![WIDGETS.parse().unwrap()],
                base: None,
                parent: None,
                placement: komrade_workspaces_client::Placement::Anywhere,
                first_session: Some(komrade_workspaces_client::FirstSession::Shell),
            })
            .await
            .unwrap()
            .unwrap();
        served.kept_once(|kept| kept.len() == 2).await;
        served.remove(started.address).await;

        let journal = journal_at(&served.socket);
        let entries = async {
            loop {
                let entries = journal.tail().await.unwrap().entries;
                if entries.iter().any(|it| it.kind == Kind::WorkspaceRemoved) {
                    return entries;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        let entries = tokio::time::timeout(LONG_ENOUGH, entries).await.unwrap();
        let its = Actor::Session {
            address: "by-hand@widgets/by-hand".parse().unwrap(),
        };
        for (kind, actor) in [
            (Kind::WorkspaceAdopted, Actor::Me),
            (Kind::WorkspacePlaced, its.clone()),
            // The first session of the workspace that it asked for.
            (Kind::SessionStarted, its),
            (Kind::SessionEnded, Actor::Me),
            (Kind::WorkspaceRemoved, Actor::Me),
        ] {
            let entry = entries.iter().find(|entry| entry.kind == kind);
            let entry = entry.unwrap_or_else(|| panic!("no {kind:?} in {entries:?}"));
            assert_eq!(entry.actor, Some(actor), "{kind:?}");
        }
    }

    #[tokio::test]
    async fn a_workspace_stays_with_a_live_session_nested_in_it_also_when_its_work_may_be_lost() {
        use komrade_machine::{Context, Session, SessionStore};
        use komrade_pty::PtyBackend;

        let dir = tempfile::tempdir().unwrap();
        let served = WithSessions::served(&dir).await;
        // `spike` runs in a worktree that was made for it, inside the one that is adopted.
        let worktree = served.root.join("by-hand");
        let nested = worktree.join(".claude/worktrees/spike");
        std::fs::create_dir_all(&nested).unwrap();
        let spike = Session::builder()
            .id("e5f6a7b8")
            .path(&nested)
            .branch("spike")
            .created_at(nine())
            .terminal("spike")
            .build();
        let context = served.machine.context();
        context.sessions().save(&spike).await.unwrap();
        let spike = komrade_pty::PtyName::new("spike");
        let pty = served.machine.pty().unwrap();
        pty.spawn_shell(&spike, &nested).unwrap();
        let adopted = served.adopt_by_hand().await;

        let refused = served
            .workspaces
            .remove_workspace(komrade_workspaces_client::RemoveWorkspace {
                workspace: adopted,
                consent: komrade_workspaces_client::Consent {
                    lose_work: [worktree.clone()].into_iter().collect(),
                    ..Default::default()
                },
                caller: None,
            })
            .await
            .unwrap()
            .unwrap_err();

        let nested = nested.display().to_string();
        assert!(refused.to_string().contains(&nested), "{refused}");
        // Nothing ended, neither the session of the workspace nor the one that is nested in it.
        assert_eq!(served.alive(), ["Mine", "by-hand", "spike"]);
        // The workspace is listed with its worktree, as before.
        let tree = served.workspaces.tree().await.unwrap();
        let widgets = &tree.projects[0].contents;
        assert_eq!(widgets.workspaces[0].worktrees.len(), 1);
    }

    #[tokio::test]
    async fn a_workspace_ends_when_the_forge_of_review_says_that_it_was_merged_where_it_is() {
        let merged = komrade_review::MergedPullRequest {
            number: PullRequestNumber::new(NUMBER).unwrap(),
            head: CommitId::new(HEAD).unwrap(),
            at: nine(),
            details: None,
        };
        let by_hand = ChangeId {
            repository: WIDGETS.parse().unwrap(),
            branch: BranchName::new("by-hand").unwrap(),
        };
        let one_later = "e".repeat(40);
        for (commit, is_merged) in [(HEAD, true), (one_later.as_str(), false)] {
            let dir = tempfile::tempdir().unwrap();
            let feed = MemoryFeed::new(forge(), []);
            feed.merge(by_hand.clone(), merged.clone());
            let head = komrade_workspaces::HeadAt {
                commit: commit.to_owned(),
                unpushed: 1,
            };
            let served = WithSessions::with_commits(&dir, [feed], Some(head)).await;
            let workspace = served.adopt_by_hand().await;

            let answer = served
                .workspaces
                .remove_workspace(komrade_workspaces_client::RemoveWorkspace {
                    workspace,
                    consent: komrade_workspaces_client::Consent::default(),
                    caller: None,
                })
                .await
                .unwrap();

            if is_merged {
                assert_eq!(answer.unwrap().merged[0].pull_request, NUMBER);
                assert_eq!(served.alive(), ["Mine"]);
            } else {
                let refused = answer.unwrap_err().to_string();
                let why = "no pull request of the branch `by-hand` in `example.com/acme/widgets` was merged at the commit";
                assert!(refused.contains(why), "{refused}");
                assert_eq!(served.alive(), ["Mine", "by-hand"]);
            }
        }
    }

    #[tokio::test]
    async fn no_forge_is_known_while_review_is_not_mounted() {
        use komrade_workspaces::{BranchAt, MergedAt, Merges};

        let branch = BranchAt {
            repository: WIDGETS.parse().unwrap(),
            branch: BranchName::new(BRANCH).unwrap(),
            commit: HEAD.to_owned(),
        };

        let merged = ForgesInReview(None).merged_at(&branch).await;

        assert_eq!(merged, MergedAt::NoForge);
    }

    #[tokio::test]
    async fn no_workspace_ends_while_the_sessions_do_not_run() {
        use komrade_workspaces::{Occupants, Premises};

        let in_nobody = SessionsInWorkspaces(Arc::default());

        let vacated = in_nobody
            .vacate(
                &komrade_kernel::AskedBy::Me,
                &"widgets/by-hand".parse().unwrap(),
                &Premises::default(),
                &BTreeSet::new(),
                None,
            )
            .await;

        assert_eq!(
            vacated.unwrap_err().to_string(),
            "the sessions do not run in this daemon, so nothing can say whether one runs in the workspace, or end it"
        );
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
        let control = Control::default()
            .with_review(memory, bus.clone())
            .await
            .unwrap()
            .with_fleet(Fleet::default(), bus)
            .await
            .unwrap();
        let (router, _streams) = control.into_router();
        let listener = UnixListener::bind(&socket).unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let fleet = komrade_fleet_client::FleetClient::new(
            ControlClient::new(ControlClientConfiguration::new(socket)).unwrap(),
        );

        declare_acme(&fleet).await;
        let declared = fleet
            .declare_project(komrade_fleet_client::DeclareProject {
                name: komrade_kernel::ProjectName::new("widgets").unwrap(),
                factory: None,
                aliases: vec![],
                repositories: vec![WIDGETS.parse().unwrap()],
                default_repositories: vec![],
                codes: BTreeMap::new(),
                directory: None,
            })
            .await
            .unwrap()
            .unwrap();

        assert_eq!(declared.factory, "acme");
        loop {
            match heard.next().await.unwrap() {
                FeatureEvent::Fleet(FleetEvent::ProjectDeclared { project }) => {
                    assert_eq!(project.name(), "widgets");
                    break;
                }
                FeatureEvent::Review(_)
                | FeatureEvent::Fleet(
                    FleetEvent::FactoryDeclared { .. } | FleetEvent::DirectoryStated { .. },
                ) => {}
                other => panic!("no other event: {other:?}"),
            }
        }
    }
}
