use std::future::Future;
use std::sync::Mutex;

use komrade_api_server::{
    IssuesOps, MachinesOps, OverviewOps, ServerError, ServerOps, SessionsOps,
};
use komrade_api_spec::{
    CreateIssueRequest, DaemonActivity, Event, Overview, OverviewSession, OverviewWorktree,
    PhaseId, PollingRequest, SessionId, SessionSummary,
};
use tokio::sync::broadcast;

use komrade_daemon::{CoreIssues, CoreWorkflow, EventBus};

/// The dev facade: binds [`ServerOps`]' associated types to
/// seeded sessions plus the real issue/workflow adapters. Like [`CoreServer`]
/// (`komrade_daemon::CoreServer`) it only holds parts — building them (which
/// store, seeding) is the binary's job.
pub struct DevServer {
    sessions: DevSessions,
    issues: CoreIssues,
    workflow: CoreWorkflow,
    overview: DevOverview,
    events: EventBus,
}

impl DevServer {
    /// Build a dev server over `issues`, emitting on `events`.
    pub fn new(events: EventBus, issues: CoreIssues) -> Self {
        Self {
            sessions: DevSessions {
                sessions: Mutex::new(seed()),
                events: events.clone(),
            },
            issues,
            workflow: CoreWorkflow,
            overview: DevOverview,
            events,
        }
    }
}

impl ServerOps for DevServer {
    type Sessions = DevSessions;
    type Issues = CoreIssues;
    type Workflow = CoreWorkflow;
    type Overview = DevOverview;
    type Machines = DevMachines;

    fn machines(&self) -> &DevMachines {
        &DevMachines
    }

    fn sessions(&self) -> &DevSessions {
        &self.sessions
    }

    fn overview(&self) -> &DevOverview {
        &self.overview
    }

    fn issues(&self) -> &CoreIssues {
        &self.issues
    }

    fn workflow(&self) -> &CoreWorkflow {
        &self.workflow
    }

    /// Dev serves seeded data and never goes idle.
    fn activity(&self) -> DaemonActivity {
        DaemonActivity::Active
    }

    fn github_polling(&self) -> bool {
        true
    }

    /// Dev polls nothing.
    fn set_polling(&self, _request: PollingRequest) {}

    fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
}

/// Dev is on its own: it trusts no machine and pairs with none.
pub struct DevMachines;

impl DevMachines {
    fn alone<T>() -> Result<T, ServerError> {
        Err(ServerError::conflict(
            "the dev daemon is not part of a mesh",
        ))
    }
}

impl MachinesOps for DevMachines {
    #[allow(clippy::manual_async_fn)]
    fn list(
        &self,
    ) -> impl Future<Output = Result<Vec<komrade_api_spec::MachineSummary>, ServerError>> + Send
    {
        async { Ok(Vec::new()) }
    }

    #[allow(clippy::manual_async_fn)]
    fn pair(
        &self,
    ) -> impl Future<Output = Result<komrade_api_spec::PairResponse, ServerError>> + Send {
        async { Self::alone() }
    }

    #[allow(clippy::manual_async_fn)]
    fn add(
        &self,
        _request: komrade_api_spec::AddMachineRequest,
    ) -> impl Future<Output = Result<komrade_api_spec::MachineSummary, ServerError>> + Send {
        async { Self::alone() }
    }

    #[allow(clippy::manual_async_fn)]
    fn remove(&self, _name: String) -> impl Future<Output = Result<(), ServerError>> + Send {
        async { Self::alone() }
    }
}

/// The seeded sessions as an overview, each in its own ungrouped worktree.
/// Dev has no real worktrees.
pub struct DevOverview;

impl OverviewOps for DevOverview {
    #[allow(clippy::manual_async_fn)]
    fn get(&self) -> impl Future<Output = Result<Overview, ServerError>> + Send {
        async move {
            let ungrouped = seed()
                .into_iter()
                .map(|summary| OverviewWorktree {
                    path: format!("/dev/{}", summary.id),
                    branch: Some(summary.branch.clone()),
                    shell_live: false,
                    build_dirs: None,
                    pull_request: None,
                    sessions: vec![OverviewSession {
                        live: !summary.is_stale,
                        id: summary.id,
                        branch: summary.branch,
                        prompt: summary.prompt,
                        created_at: summary.created_at,
                        is_stale: summary.is_stale,
                    }],
                })
                .collect();
            Ok(Overview {
                projects: Vec::new(),
                ungrouped,
                tmux_sessions: Vec::new(),
            })
        }
    }

    fn refresh(
        &self,
        _request: komrade_api_spec::RefreshOverviewRequest,
    ) -> impl Future<Output = Result<Overview, ServerError>> + Send {
        self.get()
    }
}

/// Seeded session operations for local UI development, backed by mutable
/// in-memory state so removes actually take effect.
pub struct DevSessions {
    sessions: Mutex<Vec<SessionSummary>>,
    events: EventBus,
}

impl SessionsOps for DevSessions {
    // `async fn` can't express the `+ Send` bound the generic handler needs.
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<SessionSummary>, ServerError>> + Send {
        let sessions = self.sessions.lock().unwrap().clone();
        async move { Ok(sessions) }
    }

    // No real worktrees in dev — opening is a no-op.
    #[allow(clippy::manual_async_fn)]
    fn open(&self, _id: String) -> impl Future<Output = Result<(), ServerError>> + Send {
        async move { Ok(()) }
    }

    #[allow(clippy::manual_async_fn)]
    fn remove(
        &self,
        id: String,
        _force: bool,
    ) -> impl Future<Output = Result<(), ServerError>> + Send {
        let id = SessionId::from(id);
        self.sessions.lock().unwrap().retain(|s| s.id != id);
        self.events.emit(Event::SessionRemoved { id });
        async move { Ok(()) }
    }
}

/// The IDs of the seeded sessions.
pub fn seeded_sessions() -> Vec<SessionId> {
    seed().into_iter().map(|session| session.id).collect()
}

fn seed() -> Vec<SessionSummary> {
    vec![
        SessionSummary {
            id: SessionId::from("a1b2c3d4"),
            branch: "feat/login".to_string(),
            prompt: "add login form".to_string(),
            created_at: "2026-06-25T14:32:00Z".to_string(),
            is_stale: false,
        },
        SessionSummary {
            id: SessionId::from("e5f6a7b8"),
            branch: "fix/api-timeout".to_string(),
            prompt: "fix the api timeout".to_string(),
            created_at: "2026-06-26T09:10:00Z".to_string(),
            is_stale: false,
        },
        SessionSummary {
            id: SessionId::from("0099aabb"),
            branch: "chore/cleanup".to_string(),
            prompt: "remove dead code".to_string(),
            created_at: "2026-06-20T11:00:00Z".to_string(),
            is_stale: true,
        },
    ]
}

/// Seed the demo board by creating issues through the real usecase path, so
/// the counter and rows stay consistent (user-created issues continue the
/// sequence).
pub async fn seed_issues(issues: &CoreIssues) {
    let seeds = [
        (
            "Add dark mode toggle",
            "Persist the choice and respect the system preference.",
            "backlog",
        ),
        (
            "Rename branch helper",
            "Derive a short branch name from the issue description.",
            "ready",
        ),
        (
            "Wire session start endpoint",
            "Expose POST /sessions over the daemon so the console can start work.",
            "coding",
        ),
        (
            "Cover the worktree prune path",
            "Add an integration test for pruning stale worktrees.",
            "testing",
        ),
    ];
    for (title, description, phase) in seeds {
        let _ = issues
            .create(CreateIssueRequest {
                title: title.into(),
                description: description.into(),
                phase: Some(PhaseId::from(phase)),
            })
            .await; // ignore result: seed data is valid; events have no subscribers yet
    }
}
