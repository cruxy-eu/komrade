//! The executor: applies each issue's next [`Step`] until it has none, on a
//! periodic sweep and whenever nudged.

use std::time::Duration;

use exn::ResultExt;
use komrade_factory::{
    Dispatcher, EventSink, HasIssues, HasWorkflow, MoveIssueCommand, SetIssueEnabledCommand,
};
use komrade_issue::{Issue, IssueNumber, IssueRepository};

use crate::{AgentCatalog, Agents, HasAgents, HasMachines, Machines, Nudge, Step, Transition};

/// How long the loop waits between sweeps when nothing nudges it.
const SWEEP_INTERVAL: Duration = Duration::from_secs(2);

/// How many steps one pass takes for one issue before leaving the rest to the
/// next sweep, so an issue that keeps changing cannot stall the others.
const MAX_STEPS: usize = 8;

/// Why reconciling an issue failed.
#[derive(Debug, thiserror::Error)]
pub enum ReconcileError {
    #[error("failed to read the board")]
    Board,
    #[error("failed to update issue #{0}")]
    Transition(IssueNumber),
    #[error("machine operation failed for issue #{0}")]
    Machine(IssueNumber),
}

/// The owner of `issue`'s session.
pub fn owner(issue: &Issue) -> String {
    format!("issue/{}", issue.number)
}

/// Drives machines so every issue's phase runs as the board wants.
pub struct Orchestrator<C, K> {
    board: Dispatcher<C, K>,
}

impl<C, K> Orchestrator<C, K>
where
    C: HasIssues + HasWorkflow + HasMachines + HasAgents,
    K: EventSink + Send + Sync,
{
    /// An orchestrator over `context`, publishing its board changes to `events`.
    pub fn new(context: C, events: K) -> Self {
        Self {
            board: Dispatcher::new(context, events),
        }
    }

    /// Sweep forever: every [`SWEEP_INTERVAL`], or sooner when `nudge`d.
    pub async fn run(self, nudge: Nudge) {
        loop {
            self.sweep().await;
            nudge.wait(SWEEP_INTERVAL).await;
        }
    }

    /// Reconcile every issue once, logging failures and moving on.
    pub async fn sweep(&self) {
        let issues = match self.board.context().issues().list().await {
            Ok(issues) => issues,
            Err(err) => {
                tracing::warn!(error = %err, "orchestrator could not list issues");
                return;
            }
        };
        let agents = self.board.context().agents().agents().await;
        for issue in issues {
            if let Err(err) = self.reconcile(issue.number, &agents).await {
                tracing::warn!(issue = %issue.number, error = ?err, "reconcile failed");
            }
        }
    }

    /// Step issue `number` towards its desired state until nothing is left
    /// to do (or [`MAX_STEPS`]).
    pub async fn reconcile(
        &self,
        number: IssueNumber,
        agents: &Agents,
    ) -> exn::Result<(), ReconcileError> {
        let cx = self.board.context();
        let workflow = cx.workflow();
        for _ in 0..MAX_STEPS {
            let Some(issue) = cx
                .issues()
                .get(&number)
                .await
                .or_raise(|| ReconcileError::Board)?
            else {
                return Ok(());
            };
            let windows = cx
                .machines()
                .windows(&owner(&issue))
                .await
                .or_raise(|| ReconcileError::Machine(number))?;
            let Some(step) = crate::decide(&issue, &workflow, agents, &windows) else {
                return Ok(());
            };
            tracing::info!(issue = %number, ?step, "reconciling");
            self.apply(&issue, step).await?;
        }
        Ok(())
    }

    async fn apply(&self, issue: &Issue, step: Step) -> exn::Result<(), ReconcileError> {
        let machines = self.board.context().machines();
        let owner = owner(issue);
        let number = issue.number;
        match step {
            Step::Run { window, command } => machines
                .run(&owner, issue.title.as_str(), &window, &command)
                .await
                .or_raise(|| ReconcileError::Machine(number)),
            Step::Kill { window } => machines
                .kill(&owner, &window)
                .await
                .or_raise(|| ReconcileError::Machine(number)),
            Step::Settle {
                window,
                archive_as,
                then,
            } => {
                // The board first: if the rename is lost, the next pass sees
                // the issue already moved on and only renames.
                if let Some(transition) = then {
                    self.transition(number, transition).await?;
                }
                machines
                    .rename(&owner, &window, &archive_as)
                    .await
                    .or_raise(|| ReconcileError::Machine(number))
            }
        }
    }

    async fn transition(
        &self,
        number: IssueNumber,
        transition: Transition,
    ) -> exn::Result<(), ReconcileError> {
        let err = || ReconcileError::Transition(number);
        match transition {
            Transition::Advance(phase) => self
                .board
                .dispatch(MoveIssueCommand { number, phase })
                .await
                .map(drop)
                .or_raise(err),
            Transition::Disable => self
                .board
                .dispatch(SetIssueEnabledCommand {
                    number,
                    enabled: false,
                })
                .await
                .map(drop)
                .or_raise(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use komrade_agent::Agent;
    use komrade_factory::UseCaseEvent;
    use komrade_issue::{IssueRepositoryError, IssueTitle};
    use komrade_workflow::{PhaseId, Workflow};

    use super::*;
    use crate::{MachineError, Window, WindowState};

    #[derive(Clone, Default)]
    struct Repo(Arc<Mutex<Vec<Issue>>>);

    impl IssueRepository for Repo {
        async fn list(&self) -> Result<Vec<Issue>, IssueRepositoryError> {
            Ok(self.0.lock().unwrap().clone())
        }

        async fn get(&self, number: &IssueNumber) -> Result<Option<Issue>, IssueRepositoryError> {
            Ok(self.list().await?.into_iter().find(|i| &i.number == number))
        }

        async fn save(&self, issue: Issue) -> Result<(), IssueRepositoryError> {
            let mut all = self.0.lock().unwrap();
            all.retain(|i| i.number != issue.number);
            all.push(issue);
            Ok(())
        }

        async fn remove(&self, number: &IssueNumber) -> Result<(), IssueRepositoryError> {
            self.0.lock().unwrap().retain(|i| &i.number != number);
            Ok(())
        }
    }

    /// Sessions by owner, as window lists. `run` adds a running window and
    /// `exit` stands in for its command ending.
    #[derive(Clone, Default)]
    struct FakeMachines(Arc<Mutex<HashMap<String, Vec<Window>>>>);

    impl FakeMachines {
        fn windows_of(&self, owner: &str) -> Vec<Window> {
            self.0
                .lock()
                .unwrap()
                .get(owner)
                .cloned()
                .unwrap_or_default()
        }

        fn exit(&self, owner: &str, window: &str, code: i32) {
            let mut sessions = self.0.lock().unwrap();
            let w = sessions
                .get_mut(owner)
                .and_then(|ws| ws.iter_mut().find(|w| w.name == window))
                .unwrap();
            w.state = WindowState::Exited(code);
        }
    }

    impl Machines for FakeMachines {
        async fn windows(&self, owner: &str) -> exn::Result<Vec<Window>, MachineError> {
            Ok(self.windows_of(owner))
        }

        async fn run(
            &self,
            owner: &str,
            _title: &str,
            window: &str,
            _command: &str,
        ) -> exn::Result<(), MachineError> {
            self.0
                .lock()
                .unwrap()
                .entry(owner.into())
                .or_default()
                .push(Window {
                    name: window.into(),
                    state: WindowState::Running,
                });
            Ok(())
        }

        async fn kill(&self, owner: &str, window: &str) -> exn::Result<(), MachineError> {
            if let Some(ws) = self.0.lock().unwrap().get_mut(owner) {
                ws.retain(|w| w.name != window);
            }
            Ok(())
        }

        async fn rename(
            &self,
            owner: &str,
            window: &str,
            to: &str,
        ) -> exn::Result<(), MachineError> {
            if let Some(w) = self
                .0
                .lock()
                .unwrap()
                .get_mut(owner)
                .and_then(|ws| ws.iter_mut().find(|w| w.name == window))
            {
                w.name = to.into();
            }
            Ok(())
        }
    }

    #[derive(Clone)]
    struct FixedAgents(Agents);

    impl AgentCatalog for FixedAgents {
        async fn agents(&self) -> Agents {
            self.0.clone()
        }
    }

    #[derive(Clone)]
    struct Cx {
        issues: Repo,
        machines: FakeMachines,
        agents: FixedAgents,
    }

    impl HasIssues for Cx {
        type Issues = Repo;
        fn issues(&self) -> Repo {
            self.issues.clone()
        }
    }

    impl HasWorkflow for Cx {
        fn workflow(&self) -> Workflow {
            Workflow::default_workflow()
        }
    }

    impl HasMachines for Cx {
        type Machines = FakeMachines;
        fn machines(&self) -> FakeMachines {
            self.machines.clone()
        }
    }

    impl HasAgents for Cx {
        type Agents = FixedAgents;
        fn agents(&self) -> FixedAgents {
            self.agents.clone()
        }
    }

    #[derive(Clone, Default)]
    struct Events(Arc<Mutex<Vec<UseCaseEvent>>>);

    impl EventSink for Events {
        fn publish(&self, event: UseCaseEvent) {
            self.0.lock().unwrap().push(event);
        }
    }

    const OWNER: &str = "issue/1";

    fn setup(phase: &str) -> (Orchestrator<Cx, Events>, Cx, Events) {
        let cx = Cx {
            issues: Repo::default(),
            machines: FakeMachines::default(),
            agents: FixedAgents([Agent::new("coder")].into_iter().collect()),
        };
        cx.issues.0.lock().unwrap().push(Issue {
            number: IssueNumber::from(1),
            phase: PhaseId::new(phase),
            title: IssueTitle::new("fix it").unwrap(),
            description: String::new(),
            enabled: true,
        });
        let events = Events::default();
        (Orchestrator::new(cx.clone(), events.clone()), cx, events)
    }

    fn stored(cx: &Cx) -> Issue {
        cx.issues.0.lock().unwrap()[0].clone()
    }

    fn names(windows: Vec<Window>) -> Vec<String> {
        windows.into_iter().map(|w| w.name).collect()
    }

    #[tokio::test]
    async fn a_passing_command_moves_the_issue_on() {
        let (orchestrator, cx, events) = setup("testing");

        orchestrator.sweep().await;
        assert_eq!(names(cx.machines.windows_of(OWNER)), ["testing"]);

        cx.machines.exit(OWNER, "testing", 0);
        orchestrator.sweep().await;

        let issue = stored(&cx);
        assert_eq!(issue.phase, PhaseId::new("done"));
        assert!(!issue.enabled);
        assert_eq!(names(cx.machines.windows_of(OWNER)), ["testing-1"]);
        assert!(matches!(
            events.0.lock().unwrap().as_slice(),
            [UseCaseEvent::IssueMoved(_)]
        ));
    }

    #[tokio::test]
    async fn an_exited_agent_disables_and_rerunning_opens_a_fresh_window() {
        let (orchestrator, cx, _) = setup("coding");

        orchestrator.sweep().await;
        cx.machines.exit(OWNER, "coding", 0);
        orchestrator.sweep().await;
        assert!(!stored(&cx).enabled);
        assert_eq!(names(cx.machines.windows_of(OWNER)), ["coding-1"]);

        cx.issues.0.lock().unwrap()[0].enable();
        orchestrator.sweep().await;
        assert_eq!(names(cx.machines.windows_of(OWNER)), ["coding-1", "coding"]);
    }

    #[tokio::test]
    async fn disabling_kills_the_running_window() {
        let (orchestrator, cx, _) = setup("coding");
        orchestrator.sweep().await;

        cx.issues.0.lock().unwrap()[0].disable();
        orchestrator.sweep().await;

        assert!(cx.machines.windows_of(OWNER).is_empty());
    }

    #[tokio::test]
    async fn an_undefined_agent_waits() {
        let (_, cx, _) = setup("coding");
        let orchestrator = Orchestrator::new(
            Cx {
                agents: FixedAgents(Agents::default()),
                ..cx.clone()
            },
            Events::default(),
        );

        orchestrator.sweep().await;

        assert!(cx.machines.windows_of(OWNER).is_empty());
        assert!(stored(&cx).enabled);
    }
}
