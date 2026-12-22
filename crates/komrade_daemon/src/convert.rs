//! Domain → wire projections for the API composition root.

use komrade_api_spec::{self as wire, IssueSummary};
use komrade_factory::IssueCreatedEvent;
use komrade_issue::{Issue, IssueNumber, IssueTitle};
use komrade_workflow::{Phase, PhaseAction, PhaseId, Workflow};

/// Project a domain [`Issue`] onto the wire [`IssueSummary`].
pub fn issue_summary(issue: Issue) -> IssueSummary {
    IssueSummary {
        number: issue_number(issue.number),
        phase: phase_id(issue.phase),
        title: issue_title(issue.title),
        description: issue.description,
        enabled: issue.enabled,
        deleted: issue.metadata.is_deleted(),
    }
}

/// Project an [`IssueCreatedEvent`] onto the wire [`IssueSummary`].
pub fn created_issue_summary(created: IssueCreatedEvent) -> IssueSummary {
    IssueSummary {
        number: issue_number(created.number),
        phase: phase_id(created.phase),
        title: issue_title(created.title),
        description: created.description,
        enabled: created.enabled,
        deleted: false,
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
        id: phase_id(phase.id),
        name: phase.name,
        action: phase_action(phase.action),
        auto_play: phase.auto_play,
    }
}

fn phase_action(action: PhaseAction) -> wire::PhaseAction {
    match action {
        PhaseAction::None => wire::PhaseAction::None,
        PhaseAction::StartAgent { agent } => wire::PhaseAction::StartAgent { agent },
        PhaseAction::RunCmd { command } => wire::PhaseAction::RunCmd { command },
    }
}

pub fn issue_number(number: IssueNumber) -> wire::IssueNumber {
    wire::IssueNumber::new(number.value())
}

pub fn issue_title(title: IssueTitle) -> wire::IssueTitle {
    wire::IssueTitle::new(String::from(title)).expect("a domain title is already non-empty")
}

pub fn phase_id(id: PhaseId) -> wire::PhaseId {
    wire::PhaseId::new(id.as_str())
}

/// Parse a wire issue number into the domain one.
pub fn domain_issue_number(number: wire::IssueNumber) -> IssueNumber {
    IssueNumber::new(number.value())
}

/// Parse a wire phase id into the domain one.
pub fn domain_phase_id(id: wire::PhaseId) -> PhaseId {
    PhaseId::new(id.as_str())
}
