//! The executor: applies each issue's next [`Step`] until it has none, one
//! pass over every issue per [`Controller::reconcile_all`].

use exn::ResultExt;
use kibernetika_apimachinery::Finalizer;
use kibernetika_controller_runtime::Controller;
use komrade_factory::{
    AddFinalizerCommand, Dispatcher, EventSink, HasIssues, HasWorkflow, MoveIssueCommand,
    RemoveFinalizerCommand, SetIssueEnabledCommand,
};
use komrade_issue::{Issue, IssueNumber, IssueRepository, finalizers};

use crate::{AgentCatalog, Agents, HasAgents, HasMachines, Machines, Removal, Step, Transition};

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

const OWNER_PREFIX: &str = "issue/";

/// The owner of `issue`'s session.
pub fn owner(issue: &Issue) -> String {
    format!("{OWNER_PREFIX}{}", issue.number)
}

/// The issue a session owner names, if it is an issue's.
pub fn issue_of(owner: &str) -> Option<IssueNumber> {
    let number = owner.strip_prefix(OWNER_PREFIX)?.parse::<u64>().ok()?;
    Some(IssueNumber::from(number))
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

    /// Reconcile every issue once, then orphan the sessions of issues that
    /// no longer exist; logging failures and moving on.
    async fn sweep(&self) {
        let issues = match self.board.context().issues().list().await {
            Ok(issues) => issues,
            Err(err) => {
                tracing::warn!(error = %err, "orchestrator could not list issues");
                return;
            }
        };
        let agents = self.board.context().agents().agents().await;
        for issue in &issues {
            if let Err(err) = self.reconcile(issue.number, &agents).await {
                tracing::warn!(issue = %issue.number, error = ?err, "reconcile failed");
            }
        }
        self.orphan_leftovers(&issues).await;
    }

    /// Orphan every issue session whose issue is gone (e.g. deleted before
    /// issues had finalizers), so it lives on as a plain session.
    async fn orphan_leftovers(&self, issues: &[Issue]) {
        let machines = self.board.context().machines();
        let owners = match machines.owners().await {
            Ok(owners) => owners,
            Err(err) => {
                tracing::warn!(error = ?err, "orchestrator could not list sessions");
                return;
            }
        };
        for owner in owners {
            let Some(number) = issue_of(&owner) else {
                continue;
            };
            if issues.iter().any(|issue| issue.number == number) {
                continue;
            }
            tracing::info!(%owner, "orphaning the session of a missing issue");
            if let Err(err) = machines.orphan(&owner).await {
                tracing::warn!(%owner, error = ?err, "orphaning failed");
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
            Step::AddFinalizer => self.add_finalizer(number, finalizers::session()).await,
            Step::RemoveWorktree => {
                let removal = machines
                    .remove(&owner)
                    .await
                    .or_raise(|| ReconcileError::Machine(number))?;
                if removal == Removal::Kept {
                    tracing::warn!(
                        issue = %number,
                        "kept the worktree of deleted issue: it holds uncommitted or unpushed work, or another repository"
                    );
                }
                self.remove_finalizer(number, finalizers::worktree()).await
            }
            Step::Orphan => {
                machines
                    .orphan(&owner)
                    .await
                    .or_raise(|| ReconcileError::Machine(number))?;
                self.remove_finalizer(number, finalizers::session()).await
            }
        }
    }

    async fn add_finalizer(
        &self,
        number: IssueNumber,
        finalizer: Finalizer,
    ) -> exn::Result<(), ReconcileError> {
        self.board
            .dispatch(AddFinalizerCommand { number, finalizer })
            .await
            .map(drop)
            .or_raise(|| ReconcileError::Transition(number))
    }

    async fn remove_finalizer(
        &self,
        number: IssueNumber,
        finalizer: Finalizer,
    ) -> exn::Result<(), ReconcileError> {
        self.board
            .dispatch(RemoveFinalizerCommand { number, finalizer })
            .await
            .map(drop)
            .or_raise(|| ReconcileError::Transition(number))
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

impl<C, K> Controller for Orchestrator<C, K>
where
    C: HasIssues + HasWorkflow + HasMachines + HasAgents,
    K: EventSink + Send + Sync,
{
    async fn reconcile_all(&self) {
        self.sweep().await
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::sync::{Arc, Mutex};

    use chrono::DateTime;
    use komrade_agent::Agent;
    use komrade_factory::UseCaseEvent;
    use komrade_issue::{DeleteOptions, IssueRepositoryError, IssueTitle};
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
    /// `exit` stands in for its command ending. Removed and orphaned sessions
    /// leave the map and are recorded.
    #[derive(Clone, Default)]
    struct FakeMachines {
        sessions: Arc<Mutex<HashMap<String, Vec<Window>>>>,
        dirty: Arc<Mutex<HashSet<String>>>,
        removed: Arc<Mutex<Vec<String>>>,
        orphaned: Arc<Mutex<Vec<String>>>,
    }

    impl FakeMachines {
        fn windows_of(&self, owner: &str) -> Vec<Window> {
            self.sessions
                .lock()
                .unwrap()
                .get(owner)
                .cloned()
                .unwrap_or_default()
        }

        fn exit(&self, owner: &str, window: &str, code: i32) {
            let mut sessions = self.sessions.lock().unwrap();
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
            self.sessions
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
            if let Some(ws) = self.sessions.lock().unwrap().get_mut(owner) {
                ws.retain(|w| w.name != window);
            }
            Ok(())
        }

        async fn owners(&self) -> exn::Result<Vec<String>, MachineError> {
            Ok(self.sessions.lock().unwrap().keys().cloned().collect())
        }

        async fn remove(&self, owner: &str) -> exn::Result<Removal, MachineError> {
            if self.dirty.lock().unwrap().contains(owner) {
                return Ok(Removal::Kept);
            }
            if self.sessions.lock().unwrap().remove(owner).is_some() {
                self.removed.lock().unwrap().push(owner.into());
            }
            Ok(Removal::Removed)
        }

        async fn orphan(&self, owner: &str) -> exn::Result<(), MachineError> {
            if self.sessions.lock().unwrap().remove(owner).is_some() {
                self.orphaned.lock().unwrap().push(owner.into());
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
                .sessions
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
        cx.issues.0.lock().unwrap().push(
            Issue::new(
                IssueNumber::from(1),
                PhaseId::new(phase),
                IssueTitle::new("fix it").unwrap(),
            )
            .enabled(true),
        );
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

        orchestrator.reconcile_all().await;
        assert_eq!(names(cx.machines.windows_of(OWNER)), ["testing"]);

        cx.machines.exit(OWNER, "testing", 0);
        orchestrator.reconcile_all().await;

        let issue = stored(&cx);
        assert_eq!(issue.phase, PhaseId::new("done"));
        assert!(!issue.enabled);
        assert_eq!(names(cx.machines.windows_of(OWNER)), ["testing-1"]);
        assert!(matches!(
            events.0.lock().unwrap().last(),
            Some(UseCaseEvent::IssueMoved(_))
        ));
    }

    #[tokio::test]
    async fn an_exited_agent_disables_and_rerunning_opens_a_fresh_window() {
        let (orchestrator, cx, _) = setup("coding");

        orchestrator.reconcile_all().await;
        cx.machines.exit(OWNER, "coding", 0);
        orchestrator.reconcile_all().await;
        assert!(!stored(&cx).enabled);
        assert_eq!(names(cx.machines.windows_of(OWNER)), ["coding-1"]);

        cx.issues.0.lock().unwrap()[0].enable();
        orchestrator.reconcile_all().await;
        assert_eq!(names(cx.machines.windows_of(OWNER)), ["coding-1", "coding"]);
    }

    #[tokio::test]
    async fn disabling_kills_the_running_window() {
        let (orchestrator, cx, _) = setup("coding");
        orchestrator.reconcile_all().await;

        cx.issues.0.lock().unwrap()[0].disable();
        orchestrator.reconcile_all().await;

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

        orchestrator.reconcile_all().await;

        assert!(cx.machines.windows_of(OWNER).is_empty());
        assert!(stored(&cx).enabled);
    }

    fn delete_stored(cx: &Cx, remove_worktree: bool) {
        cx.issues.0.lock().unwrap()[0].delete(
            DateTime::from_timestamp(1, 0).unwrap(),
            DeleteOptions { remove_worktree },
        );
    }

    fn is_gone(cx: &Cx) -> bool {
        cx.issues.0.lock().unwrap().is_empty()
    }

    #[tokio::test]
    async fn the_session_finalizer_comes_before_the_session() {
        let (orchestrator, cx, _) = setup("coding");

        orchestrator.reconcile_all().await;

        assert!(stored(&cx).metadata.has_finalizer(&finalizers::session()));
        assert_eq!(names(cx.machines.windows_of(OWNER)), ["coding"]);
    }

    #[tokio::test]
    async fn deleting_and_keeping_the_worktree_orphans_the_session() {
        let (orchestrator, cx, _) = setup("coding");
        orchestrator.reconcile_all().await;

        delete_stored(&cx, false);
        orchestrator.reconcile_all().await;

        assert!(is_gone(&cx));
        assert_eq!(*cx.machines.orphaned.lock().unwrap(), [OWNER]);
        assert!(cx.machines.removed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn deleting_and_removing_the_worktree_removes_the_session() {
        let (orchestrator, cx, _) = setup("coding");
        orchestrator.reconcile_all().await;

        delete_stored(&cx, true);
        orchestrator.reconcile_all().await;

        assert!(is_gone(&cx));
        assert_eq!(*cx.machines.removed.lock().unwrap(), [OWNER]);
    }

    #[tokio::test]
    async fn a_dirty_worktree_is_kept_and_its_session_orphaned() {
        let (orchestrator, cx, _) = setup("coding");
        orchestrator.reconcile_all().await;
        cx.machines.dirty.lock().unwrap().insert(OWNER.into());

        delete_stored(&cx, true);
        orchestrator.reconcile_all().await;

        assert!(is_gone(&cx));
        assert!(cx.machines.removed.lock().unwrap().is_empty());
        assert_eq!(*cx.machines.orphaned.lock().unwrap(), [OWNER]);
    }

    #[tokio::test]
    async fn the_session_of_a_missing_issue_is_orphaned() {
        let (orchestrator, cx, _) = setup("backlog");
        cx.machines
            .sessions
            .lock()
            .unwrap()
            .insert("issue/9".into(), Vec::new());

        orchestrator.reconcile_all().await;

        assert_eq!(*cx.machines.orphaned.lock().unwrap(), ["issue/9"]);
    }

    #[test]
    fn owners_name_their_issue() {
        assert_eq!(issue_of("issue/42"), Some(IssueNumber::from(42)));
        assert_eq!(issue_of("seat/coder"), None);
    }
}
