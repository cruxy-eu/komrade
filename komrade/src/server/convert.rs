//! Domain → wire projections for the API composition root.

use komrade_api_spec::{self as wire, IssueSummary};
use komrade_issue::Issue;
use komrade_factory::IssueCreatedEvent;
use komrade_workflow::{Phase, PhaseAction, Workflow};

/// Project a domain [`Issue`] onto the wire [`IssueSummary`].
pub fn issue_summary(issue: Issue) -> IssueSummary {
    IssueSummary {
        number: issue.number,
        phase: issue.phase,
        title: issue.title,
        description: issue.description,
    }
}

/// Project an [`IssueCreatedEvent`] onto the wire [`IssueSummary`].
pub fn created_issue_summary(created: IssueCreatedEvent) -> IssueSummary {
    IssueSummary {
        number: created.number,
        phase: created.phase,
        title: created.title,
        description: created.description,
    }
}

/// Project the domain [`Workflow`] onto its wire form.
pub fn workflow(workflow: Workflow) -> wire::Workflow {
    wire::Workflow {
        phases: workflow.phases.into_iter().map(phase).collect(),
    }
}

fn phase(phase: Phase) -> wire::Phase {
    wire::Phase {
        id: phase.id,
        name: phase.name,
        action: phase_action(phase.action),
        auto_play: phase.auto_play,
    }
}

fn phase_action(action: PhaseAction) -> wire::PhaseAction {
    match action {
        PhaseAction::None => wire::PhaseAction::None,
        PhaseAction::StartAgent { agent_ids } => wire::PhaseAction::StartAgent { agent_ids },
        PhaseAction::RunCmd { command } => wire::PhaseAction::RunCmd { command },
    }
}
