//! The decision: what one pass does for one issue, from state alone.

use komrade_issue::Issue;
use komrade_workflow::{PhaseAction, PhaseId, Workflow};

use crate::command::phase_command;
use crate::{Agents, Window, WindowState};

/// One step towards the issue's desired state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Run the issue's phase in a new window called after the phase.
    Run { window: String, command: String },
    /// Kill a window that should not run.
    Kill { window: String },
    /// A phase window exited: apply `then` to the issue (if anything), then
    /// rename the window to `archive_as` so it keeps its output.
    Settle {
        window: String,
        archive_as: String,
        then: Option<Transition>,
    },
}

/// How a finished phase changes its issue, through the board's commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transition {
    /// Move into the next phase.
    Advance(PhaseId),
    /// Stay in the phase, disabled, until the user decides what's next.
    Disable,
}

/// The next step for `issue`, given its session's `windows`, or `None` if it
/// is where the board wants it.
///
/// Windows named after a phase are the orchestrator's; any other window (the
/// session's shell, finished phases) is left alone. In order:
///
/// 1. a phase window runs while it should not (another phase, or the issue is
///    disabled): kill it;
/// 2. a phase window exited: settle it. Only the current phase's window of an
///    enabled issue changes the issue: a command advances on exit 0 and
///    disables otherwise, an agent disables;
/// 3. the issue is enabled and its phase runs something that has no window:
///    run it.
pub fn decide(
    issue: &Issue,
    workflow: &Workflow,
    agents: &Agents,
    windows: &[Window],
) -> Option<Step> {
    let is_phase = |w: &&Window| workflow.phase(&PhaseId::from(w.name.as_str())).is_some();
    let is_current = |w: &Window| w.name == issue.phase.as_str();

    for window in windows.iter().filter(is_phase) {
        if window.state == WindowState::Running && !(is_current(window) && issue.enabled) {
            return Some(Step::Kill {
                window: window.name.clone(),
            });
        }
    }

    for window in windows.iter().filter(is_phase) {
        if let WindowState::Exited(code) = window.state {
            let then = if is_current(window) && issue.enabled {
                outcome(issue, workflow, code)
            } else {
                None
            };
            return Some(Step::Settle {
                window: window.name.clone(),
                archive_as: archive_name(&window.name, windows),
                then,
            });
        }
    }

    if !issue.enabled || windows.iter().any(is_current) {
        return None;
    }
    let phase = workflow.phase(&issue.phase)?;
    match phase_command(&phase.action, agents, issue) {
        Ok(Some(command)) => Some(Step::Run {
            window: phase.id.to_string(),
            command,
        }),
        Ok(None) | Err(_) => None,
    }
}

/// What the current phase's exit with `code` does to `issue`.
fn outcome(issue: &Issue, workflow: &Workflow, code: i32) -> Option<Transition> {
    let phase = workflow.phase(&issue.phase)?;
    match &phase.action {
        PhaseAction::None => None,
        PhaseAction::StartAgent { .. } => Some(Transition::Disable),
        PhaseAction::RunCmd { .. } if code == 0 => Some(
            workflow
                .next_phase(&phase.id)
                .map(|next| Transition::Advance(next.id.clone()))
                .unwrap_or(Transition::Disable),
        ),
        PhaseAction::RunCmd { .. } => Some(Transition::Disable),
    }
}

/// `<phase>-<n>`, numbered after the phase's earlier runs.
fn archive_name(phase: &str, windows: &[Window]) -> String {
    let prefix = format!("{phase}-");
    let last = windows
        .iter()
        .filter_map(|w| w.name.strip_prefix(&prefix)?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("{phase}-{}", last + 1)
}

#[cfg(test)]
mod tests {
    use komrade_agent::Agent;
    use komrade_issue::{IssueNumber, IssueTitle};

    use super::*;

    fn issue(phase: &str, enabled: bool) -> Issue {
        Issue {
            number: IssueNumber::from(42),
            phase: PhaseId::new(phase),
            title: IssueTitle::new("fix it").unwrap(),
            description: String::new(),
            enabled,
        }
    }

    fn window(name: &str, state: WindowState) -> Window {
        Window {
            name: name.into(),
            state,
        }
    }

    fn agents() -> Agents {
        [Agent::new("coder")].into_iter().collect()
    }

    fn decide_for(issue: &Issue, windows: &[Window]) -> Option<Step> {
        decide(issue, &Workflow::default_workflow(), &agents(), windows)
    }

    #[test]
    fn an_enabled_issue_runs_its_phase() {
        let step = decide_for(
            &issue("testing", true),
            &[window("zsh", WindowState::Running)],
        );
        assert_eq!(
            step,
            Some(Step::Run {
                window: "testing".into(),
                command: "cargo test".into(),
            })
        );
    }

    #[test]
    fn an_agent_phase_runs_the_agent() {
        let step = decide_for(&issue("coding", true), &[]);
        assert_eq!(
            step,
            Some(Step::Run {
                window: "coding".into(),
                command: "claude 'fix it'".into(),
            })
        );
    }

    #[test]
    fn an_agent_phase_waits_for_its_agent() {
        let step = decide(
            &issue("coding", true),
            &Workflow::default_workflow(),
            &Agents::default(),
            &[],
        );
        assert_eq!(step, None);
    }

    #[test]
    fn a_running_phase_is_left_alone() {
        let step = decide_for(
            &issue("coding", true),
            &[window("coding", WindowState::Running)],
        );
        assert_eq!(step, None);
    }

    #[test]
    fn a_disabled_issue_runs_nothing() {
        assert_eq!(decide_for(&issue("coding", false), &[]), None);
    }

    #[test]
    fn a_phase_without_action_runs_nothing() {
        assert_eq!(decide_for(&issue("backlog", true), &[]), None);
    }

    #[test]
    fn disabling_kills_the_running_phase() {
        let step = decide_for(
            &issue("coding", false),
            &[window("coding", WindowState::Running)],
        );
        assert_eq!(
            step,
            Some(Step::Kill {
                window: "coding".into()
            })
        );
    }

    #[test]
    fn leaving_a_phase_kills_its_window() {
        let step = decide_for(
            &issue("testing", true),
            &[window("coding", WindowState::Running)],
        );
        assert_eq!(
            step,
            Some(Step::Kill {
                window: "coding".into()
            })
        );
    }

    #[test]
    fn a_passing_command_advances() {
        let step = decide_for(
            &issue("testing", true),
            &[
                window("testing-1", WindowState::Exited(1)),
                window("testing", WindowState::Exited(0)),
            ],
        );
        assert_eq!(
            step,
            Some(Step::Settle {
                window: "testing".into(),
                archive_as: "testing-2".into(),
                then: Some(Transition::Advance(PhaseId::new("done"))),
            })
        );
    }

    #[test]
    fn a_failing_command_disables() {
        let step = decide_for(
            &issue("testing", true),
            &[window("testing", WindowState::Exited(101))],
        );
        assert_eq!(
            step,
            Some(Step::Settle {
                window: "testing".into(),
                archive_as: "testing-1".into(),
                then: Some(Transition::Disable),
            })
        );
    }

    #[test]
    fn an_exited_agent_disables_whatever_its_status() {
        let step = decide_for(
            &issue("coding", true),
            &[window("coding", WindowState::Exited(0))],
        );
        assert_eq!(
            step,
            Some(Step::Settle {
                window: "coding".into(),
                archive_as: "coding-1".into(),
                then: Some(Transition::Disable),
            })
        );
    }

    #[test]
    fn a_window_of_a_left_phase_is_only_archived() {
        let step = decide_for(
            &issue("testing", true),
            &[window("coding", WindowState::Exited(0))],
        );
        assert_eq!(
            step,
            Some(Step::Settle {
                window: "coding".into(),
                archive_as: "coding-1".into(),
                then: None,
            })
        );
    }

    #[test]
    fn a_disabled_issue_only_archives_its_exited_window() {
        let step = decide_for(
            &issue("testing", false),
            &[window("testing", WindowState::Exited(0))],
        );
        assert_eq!(
            step,
            Some(Step::Settle {
                window: "testing".into(),
                archive_as: "testing-1".into(),
                then: None,
            })
        );
    }

    #[test]
    fn archived_windows_do_not_block_a_new_run() {
        let step = decide_for(
            &issue("testing", true),
            &[window("testing-1", WindowState::Exited(1))],
        );
        assert!(matches!(step, Some(Step::Run { .. })));
    }
}
