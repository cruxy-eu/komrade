//! Domain → wire projections for the API composition root.

use komrade_api_spec::{self as wire, TicketSummary};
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

fn ticket_state(state: TicketState) -> wire::TicketState {
    match state {
        TicketState::Idle => wire::TicketState::Idle,
        TicketState::Running => wire::TicketState::Running,
        TicketState::Paused => wire::TicketState::Paused,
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
