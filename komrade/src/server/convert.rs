//! Domain → wire projections for the API composition root.

use komrade_api_spec::{self as wire, IssueSummary};
use komrade_issue::Issue;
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

/// Project a usecase [`IssueCreatedEvent`](komrade_usecase::IssueCreatedEvent) onto the wire event.
pub fn issue_created(created: &komrade_usecase::IssueCreatedEvent) -> wire::Event {
    wire::Event::IssueCreated {
        number: created.number,
        phase: created.phase.clone(),
        title: created.title.clone(),
        description: created.description.clone(),
    }
}
