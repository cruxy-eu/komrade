use std::future::Future;
use std::sync::Mutex;

use komrade_api_server::{IssuesOps, ServerError, ServerOps, SessionsOps, WorkflowOps};
use komrade_api_spec::{
    CreateIssueRequest, Event, IssueNumber, IssueSummary, IssueTitle, Phase, PhaseAction, PhaseId,
    SessionId, SessionSummary, Workflow,
};
use tokio::sync::broadcast;

use super::events::EventBus;

/// Dev `ServerOps` stub for `dimitri`, backed by seed data instead of core.
pub struct DevServer {
    sessions: DevSessions,
    issues: DevIssues,
    workflow: DevWorkflow,
    events: EventBus,
}

impl Default for DevServer {
    fn default() -> Self {
        Self::new()
    }
}

impl DevServer {
    pub fn new() -> Self {
        let events = EventBus::new();
        Self {
            sessions: DevSessions {
                sessions: Mutex::new(seed()),
                events: events.clone(),
            },
            issues: DevIssues {
                issues: Mutex::new(seed_issues()),
                events: events.clone(),
            },
            workflow: DevWorkflow,
            events,
        }
    }
}

impl ServerOps for DevServer {
    type Sessions = DevSessions;
    type Issues = DevIssues;
    type Workflow = DevWorkflow;

    fn sessions(&self) -> &DevSessions {
        &self.sessions
    }

    fn issues(&self) -> &DevIssues {
        &self.issues
    }

    fn workflow(&self) -> &DevWorkflow {
        &self.workflow
    }

    fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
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

/// Seeded issue operations for local UI development.
pub struct DevIssues {
    issues: Mutex<Vec<IssueSummary>>,
    events: EventBus,
}

impl IssuesOps for DevIssues {
    #[allow(clippy::manual_async_fn)]
    fn list(&self) -> impl Future<Output = Result<Vec<IssueSummary>, ServerError>> + Send {
        let issues = self.issues.lock().unwrap().clone();
        async move { Ok(issues) }
    }

    #[allow(clippy::manual_async_fn)]
    fn create(
        &self,
        request: CreateIssueRequest,
    ) -> impl Future<Output = Result<IssueSummary, ServerError>> + Send {
        let result: Result<IssueSummary, ServerError> = (|| {
            let title = IssueTitle::new(request.title).map_err(|_| {
                ServerError::new(
                    axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                    "title cannot be empty",
                )
            })?;
            let phase = request.phase.unwrap_or_else(|| PhaseId::from("backlog"));
            let summary = {
                let mut issues = self.issues.lock().unwrap();
                let number = IssueNumber::from(
                    issues.iter().map(|i| i.number.value()).max().unwrap_or(0) + 1,
                );
                let summary = IssueSummary {
                    number,
                    phase: phase.clone(),
                    title: title.clone(),
                    description: request.description.clone(),
                };
                issues.push(summary.clone());
                summary
            };
            self.events.emit(Event::IssueCreated {
                number: summary.number,
                phase,
                title,
                description: request.description,
            });
            Ok(summary)
        })();
        async move { result }
    }
}

/// Workflow operations — the hardcoded default projected to the wire.
pub struct DevWorkflow;

impl WorkflowOps for DevWorkflow {
    #[allow(clippy::manual_async_fn)]
    fn get(&self) -> impl Future<Output = Result<Workflow, ServerError>> + Send {
        async { Ok(seed_workflow()) }
    }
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

fn seed_issues() -> Vec<IssueSummary> {
    let issue = |number: u64, phase: &str, title: &str, description: &str| IssueSummary {
        number: IssueNumber::from(number),
        phase: PhaseId::from(phase),
        title: IssueTitle::new(title).unwrap(),
        description: description.into(),
    };
    vec![
        issue(
            1,
            "backlog",
            "Add dark mode toggle",
            "Persist the choice and respect the system preference.",
        ),
        issue(
            2,
            "ready",
            "Rename branch helper",
            "Derive a short branch name from the issue description.",
        ),
        issue(
            3,
            "coding",
            "Wire session start endpoint",
            "Expose POST /sessions over the daemon so the console can start work.",
        ),
        issue(
            4,
            "testing",
            "Cover the worktree prune path",
            "Add an integration test for pruning stale worktrees.",
        ),
    ]
}

fn seed_workflow() -> Workflow {
    let phase = |id: &str, name: &str, action: PhaseAction, auto_play: bool| Phase {
        id: PhaseId::from(id),
        name: name.into(),
        action,
        auto_play,
    };
    Workflow {
        phases: vec![
            phase("backlog", "Backlog", PhaseAction::None, false),
            phase("ready", "Ready", PhaseAction::None, false),
            phase(
                "coding",
                "Coding",
                PhaseAction::StartAgent {
                    agent_ids: vec!["architect".into()],
                },
                true,
            ),
            phase(
                "testing",
                "Testing",
                PhaseAction::RunCmd {
                    command: "cargo test".into(),
                },
                true,
            ),
            phase("done", "Done", PhaseAction::None, false),
        ],
    }
}
