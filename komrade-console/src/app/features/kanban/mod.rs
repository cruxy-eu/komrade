//! The kanban board: a view over tickets, grouped into lanes by workflow phase.
//!
//! The board itself owns no domain data. It reads the [`WorkflowStore`] for its
//! columns and the [`TicketsStore`] for their cards, and renders one
//! [`LaneColumn`](lane::LaneColumn) per phase.

pub mod card;
pub mod lane;

use dioxus::prelude::*;
use wasm_bindgen::JsValue;

use crate::app::features::tickets::states::store::TicketsStore;
use crate::app::features::tickets::{TicketId, TicketState};
use crate::app::features::workflow::PhaseAction;
use crate::app::features::workflow::states::store::use_workflow_store;
use crate::app::shared::components::page_header::PageHeader;

use lane::LaneColumn;

/// The board view.
#[component]
pub fn KanbanBoard() -> Element {
    let workflow = use_workflow_store();

    // The ticket currently being dragged, shared with every lane/card on the board.
    let dragged = use_signal(|| None::<TicketId>);
    use_context_provider(|| dragged);

    let phases = workflow.phases();

    rsx! {
        PageHeader { title: "Board" }
        div { class: "flex gap-4 overflow-x-auto pb-4",
            for phase in phases {
                LaneColumn { key: "{phase.id}", phase }
            }
        }
    }
}

/// The signal holding the id of the ticket being dragged (if any).
pub fn use_dragged_ticket() -> Signal<Option<TicketId>> {
    use_context::<Signal<Option<TicketId>>>()
}

/// Mock "play": resolve a lane's action and record intent, then mark the ticket
/// running. This is the single seam that later becomes a real call to the daemon
/// (start a session / run a command) instead of a console log.
pub fn play_ticket(store: &TicketsStore, action: &PhaseAction, id: &TicketId) {
    let Some(ticket) = store.get(id) else { return };
    match action {
        PhaseAction::None => {}
        PhaseAction::StartAgent { agent_ids } => log(&format!(
            "[mock] would start agent(s) {agent_ids:?} for ticket {id} — prompt: {:?}",
            ticket.issue.description
        )),
        PhaseAction::RunCmd { command } => {
            log(&format!("[mock] would run `{command}` for ticket {id}"))
        }
    }
    store.set_state(id, TicketState::Running);
}

fn log(message: &str) {
    web_sys::console::log_1(&JsValue::from_str(message));
}
