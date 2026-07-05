//! Domain → wire projections for the API composition root.

use komrade_api_spec::{
    PhaseActionDto, PhaseView, TicketStateDto, TicketSummary, WorkflowView,
};
use komrade_ticket::{Ticket, TicketState};
use komrade_workflow::{Phase, PhaseAction, Workflow};

/// Project a domain [`Ticket`] onto the wire [`TicketSummary`].
pub fn ticket_summary(ticket: Ticket) -> TicketSummary {
    TicketSummary {
        id: ticket.id,
        phase: ticket.phase,
        title: ticket.title,
        description: ticket.description,
        state: ticket_state(ticket.state),
    }
}

fn ticket_state(state: TicketState) -> TicketStateDto {
    match state {
        TicketState::Idle => TicketStateDto::Idle,
        TicketState::Running => TicketStateDto::Running,
        TicketState::Paused => TicketStateDto::Paused,
    }
}

/// Project the domain [`Workflow`] onto the wire [`WorkflowView`].
pub fn workflow_view(workflow: Workflow) -> WorkflowView {
    WorkflowView {
        phases: workflow.phases.into_iter().map(phase_view).collect(),
    }
}

fn phase_view(phase: Phase) -> PhaseView {
    PhaseView {
        id: phase.id,
        name: phase.name,
        action: phase_action(phase.action),
        auto_play: phase.auto_play,
    }
}

fn phase_action(action: PhaseAction) -> PhaseActionDto {
    match action {
        PhaseAction::None => PhaseActionDto::None,
        PhaseAction::StartAgent { agent_ids } => PhaseActionDto::StartAgent { agent_ids },
        PhaseAction::RunCmd { command } => PhaseActionDto::RunCmd { command },
    }
}
