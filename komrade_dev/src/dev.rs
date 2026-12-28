use komrade_api_server::{IssuesOps, ServerOps};
use komrade_api_spec::{CreateIssueRequest, DaemonActivity, PhaseId};
use komrade_daemon::{CoreIssues, CoreWorkflow};

/// The dev facade: binds [`ServerOps`]' associated types to
/// the real issue/workflow adapters. Like [`CoreServer`]
/// (`komrade_daemon::CoreServer`) it only holds parts — building them (which
/// store, seeding) is the binary's job.
pub struct DevServer {
    issues: CoreIssues,
    workflow: CoreWorkflow,
}

impl DevServer {
    /// Build a dev server over `issues`.
    pub fn new(issues: CoreIssues) -> Self {
        Self {
            issues,
            workflow: CoreWorkflow,
        }
    }
}

impl ServerOps for DevServer {
    type Issues = CoreIssues;
    type Workflow = CoreWorkflow;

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
            "Expose POST /sessions over the daemon so a client can start work.",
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
            .await; // ignore result: seed data is valid
    }
}
