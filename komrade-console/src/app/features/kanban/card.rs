//! A single ticket card: draggable, with a play/pause button.

use dioxus::prelude::*;

use crate::app::features::tickets::states::store::use_tickets_store;
use crate::app::features::tickets::{TicketId, TicketState};
use crate::app::features::workflow::states::store::use_workflow_store;
use crate::app::shared::components::button::{Button, ButtonVariant};
use crate::app::shared::components::icons::{Icon, IconName};

use super::{play_ticket, use_dragged_ticket};

/// A card for one ticket. Reads its own ticket from the store by id, so it
/// re-renders only when that ticket changes.
#[component]
pub fn TicketCard(id: TicketId) -> Element {
    let store = use_tickets_store();
    let workflow = use_workflow_store();
    let mut dragged = use_dragged_ticket();

    let Some(ticket) = store.get(&id) else {
        return rsx! {};
    };
    let running = ticket.state.is_running();
    let phase_id = ticket.phase.clone();

    let toggle = {
        let id = id.clone();
        move |_| {
            if running {
                store.set_state(&id, TicketState::Paused);
            } else if let Some(phase) = workflow.phase(&phase_id) {
                // Playing resolves the ticket's current phase action (mock).
                play_ticket(&store, &phase.action, &id);
            }
        }
    };

    let on_dragstart = {
        let id = id.clone();
        move |_| dragged.set(Some(id.clone()))
    };

    let remove = {
        let id = id.clone();
        move |_| store.remove(&id)
    };

    rsx! {
        li {
            class: "cursor-grab rounded border border-border bg-surface p-3 active:cursor-grabbing",
            draggable: true,
            ondragstart: on_dragstart,
            ondragend: move |_| dragged.set(None),

            div { class: "flex items-start justify-between gap-2",
                span { class: "text-sm font-medium text-fg", "{ticket.title}" }
                RunStateBadge { state: ticket.state }
            }
            if !ticket.description.is_empty() {
                p { class: "mt-1 text-xs text-muted", "{ticket.description}" }
            }
            div { class: "mt-2 flex items-center justify-between",
                Button { variant: ButtonVariant::Ghost, onclick: toggle,
                    Icon { name: if running { IconName::Pause } else { IconName::Play } }
                    if running {
                        "Pause"
                    } else {
                        "Play"
                    }
                }
                Button { variant: ButtonVariant::Ghost, onclick: remove,
                    Icon { name: IconName::Trash }
                }
            }
        }
    }
}

/// Small textual badge for a ticket's mock run-state.
#[component]
fn RunStateBadge(state: TicketState) -> Element {
    let (label, class) = match state {
        TicketState::Idle => ("idle", "text-muted"),
        TicketState::Running => ("running", "text-accent"),
        TicketState::Paused => ("paused", "text-warning"),
    };
    rsx! {
        span { class: "shrink-0 text-xs {class}", "{label}" }
    }
}
