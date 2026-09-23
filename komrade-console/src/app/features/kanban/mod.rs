//! The kanban board: a view over tickets, grouped into lanes by workflow phase.
//!
//! The board itself owns no domain data. It reads the [`WorkflowStore`] for its
//! columns and the [`TicketsStore`] for their cards, and renders one
//! [`LaneColumn`](lane::LaneColumn) per phase.

pub mod card;
pub mod lane;

use dioxus::prelude::*;

use crate::app::features::tickets::TicketId;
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
