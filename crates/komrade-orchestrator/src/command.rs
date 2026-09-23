//! What a phase runs for an issue.

use komrade_agent::shell;
use komrade_issue::Issue;
use komrade_workflow::PhaseAction;

use crate::Agents;

/// Why a phase cannot run anything right now.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Unavailable {
    /// The phase names an agent that is not defined.
    #[error("agent `{0}` is not defined")]
    UnknownAgent(String),
}

/// The command `action` runs for `issue`, or `None` if the action runs nothing.
pub(crate) fn phase_command(
    action: &PhaseAction,
    agents: &Agents,
    issue: &Issue,
) -> Result<Option<String>, Unavailable> {
    let prompt = issue_prompt(issue);
    match action {
        PhaseAction::None => Ok(None),
        PhaseAction::RunCmd { command } => {
            Ok(Some(command.replace("{prompt}", &shell::quote(&prompt))))
        }
        PhaseAction::StartAgent { agent } => {
            let agent = agents
                .get(agent)
                .ok_or_else(|| Unavailable::UnknownAgent(agent.clone()))?;
            Ok(Some(agent.command(&prompt).to_string()))
        }
    }
}

/// The issue as a prompt: its title, then its description.
fn issue_prompt(issue: &Issue) -> String {
    let title = issue.title.as_str();
    let description = issue.description.trim();
    if description.is_empty() {
        title.to_string()
    } else {
        format!("{title}\n\n{description}")
    }
}

#[cfg(test)]
mod tests {
    use komrade_agent::Agent;
    use komrade_issue::{IssueNumber, IssueTitle};
    use komrade_workflow::PhaseId;

    use super::*;

    fn issue(title: &str, description: &str) -> Issue {
        Issue {
            number: IssueNumber::from(1),
            phase: PhaseId::new("coding"),
            title: IssueTitle::new(title).unwrap(),
            description: description.into(),
            enabled: true,
        }
    }

    #[test]
    fn a_command_gets_the_quoted_prompt() {
        let action = PhaseAction::RunCmd {
            command: "echo {prompt}".into(),
        };
        let command = phase_command(&action, &Agents::default(), &issue("fix it", "now"));
        assert_eq!(command.unwrap().unwrap(), "echo 'fix it\n\nnow'");
    }

    #[test]
    fn an_agent_runs_through_its_harness() {
        let agents: Agents = [Agent::new("coder").model("opus")].into_iter().collect();
        let action = PhaseAction::StartAgent {
            agent: "coder".into(),
        };
        let command = phase_command(&action, &agents, &issue("fix it", ""));
        assert_eq!(command.unwrap().unwrap(), "claude --model opus 'fix it'");
    }

    #[test]
    fn an_unknown_agent_is_unavailable() {
        let action = PhaseAction::StartAgent {
            agent: "coder".into(),
        };
        let err = phase_command(&action, &Agents::default(), &issue("fix it", "")).unwrap_err();
        assert_eq!(err, Unavailable::UnknownAgent("coder".into()));
    }

    #[test]
    fn a_phase_without_action_runs_nothing() {
        let command = phase_command(&PhaseAction::None, &Agents::default(), &issue("x", ""));
        assert_eq!(command, Ok(None));
    }
}
