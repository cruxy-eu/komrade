//! Lanes: the board's columns.
//!
//! [`Lane`] is the extension seam — it defines how a column selects its tickets,
//! what dropping a ticket onto it does, and what playing a ticket in it runs.
//! [`PhaseLane`] is the one implementation today (a column backed by a workflow
//! phase). New column kinds — group-by-agent, group-by-assignee — become new
//! `Lane` impls without touching the tickets or workflow domains.

use dioxus::prelude::*;
use komrade_api_client::CreateIssueRequest;

use crate::app::core::client::use_api_client;
use crate::app::features::tickets::states::store::{TicketsStore, use_tickets_store};
use crate::app::features::tickets::{Ticket, TicketId};
use crate::app::features::workflow::states::store::use_workflow_store;
use crate::app::features::workflow::{Phase, PhaseAction};
use crate::app::shared::components::icons::{Icon, IconName};

use super::card::TicketCard;
use super::{play_ticket, use_dragged_ticket};

/// A board column. Implementations decide grouping, drop behavior, and action.
pub trait Lane {
    /// Column heading.
    fn title(&self) -> String;
    /// Tickets to show, already ordered for display.
    fn tickets(&self, store: &TicketsStore) -> Vec<Ticket>;
    /// Make `id` belong to this lane (drag-drop target).
    fn accept(&self, store: &TicketsStore, id: &TicketId);
    /// Whether dropping a ticket here starts it playing immediately.
    fn auto_play(&self) -> bool;
    /// The action a ticket in this lane runs when played.
    fn action(&self) -> PhaseAction;
}

/// A lane backed by a single workflow [`Phase`].
pub struct PhaseLane {
    pub phase: Phase,
}

impl Lane for PhaseLane {
    fn title(&self) -> String {
        self.phase.name.clone()
    }

    fn tickets(&self, store: &TicketsStore) -> Vec<Ticket> {
        let mut tickets = store.in_phase(&self.phase.id);
        // Ordering is the lane's job, not the store's. There is no real ordering
        // field on an issue yet (priority / position / created_at), so sort by
        // number to keep a stable, non-jumpy order until one exists.
        tickets.sort_by_key(|ticket| ticket.issue.number);
        tickets
    }

    fn accept(&self, store: &TicketsStore, id: &TicketId) {
        store.move_to(id, self.phase.id.clone());
    }

    fn auto_play(&self) -> bool {
        self.phase.auto_play
    }

    fn action(&self) -> PhaseAction {
        self.phase.action.clone()
    }
}

/// One column on the board.
#[component]
pub fn LaneColumn(phase: Phase) -> Element {
    let store = use_tickets_store();
    let client = use_api_client();
    let workflow = use_workflow_store();
    let mut dragged = use_dragged_ticket();
    let mut adding = use_signal(|| false);
    let mut new_title = use_signal(String::new);
    let mut new_description = use_signal(String::new);

    let lane = PhaseLane {
        phase: phase.clone(),
    };
    let tickets = lane.tickets(&store);

    let on_drop = {
        let phase = phase.clone();
        move |_| {
            if let Some(id) = dragged() {
                let lane = PhaseLane {
                    phase: phase.clone(),
                };
                lane.accept(&store, &id);
                if lane.auto_play() {
                    play_ticket(&store, &lane.action(), &id);
                }
            }
            dragged.set(None);
        }
    };

    let save = {
        let phase_id = phase.id.clone();
        move |_| {
            let title = new_title().trim().to_string();
            if !title.is_empty() {
                let request = CreateIssueRequest {
                    title,
                    description: new_description().trim().to_string(),
                    phase: Some(phase_id.clone()),
                };
                let client = client.clone();
                spawn(async move {
                    let _ = client.issues().create(&request).await;
                });
                new_title.set(String::new());
                new_description.set(String::new());
                adding.set(false);
            }
        }
    };

    rsx! {
        section {
            class: "flex w-72 shrink-0 flex-col rounded border border-border bg-surface/40",
            ondragover: move |evt| evt.prevent_default(),
            ondrop: on_drop,

            div { class: "flex items-center justify-between border-b border-border px-3 py-2",
                div { class: "flex items-center gap-2",
                    span { class: "font-medium text-fg", "{lane.title()}" }
                    button {
                        class: if phase.auto_play {
                            "cursor-pointer text-accent animate-blink"
                        } else {
                            "cursor-pointer text-muted hover:text-fg"
                        },
                        title: "Auto-play",
                        onclick: {
                            let phase_id = phase.id.clone();
                            move |_| workflow.toggle_auto_play(&phase_id)
                        },
                        Icon { name: IconName::Play }
                    }
                }
                span { class: "text-xs text-muted", "{tickets.len()}" }
            }

            ul { class: "flex min-h-24 flex-1 flex-col gap-2 p-2",
                for ticket in tickets.iter() {
                    TicketCard { key: "{ticket.id}", id: ticket.id.clone() }
                }
            }

            div { class: "border-t border-border p-2",
                if adding() {
                    input {
                        class: "w-full rounded border border-border bg-bg px-2 py-1 text-sm text-fg",
                        placeholder: "Title",
                        value: "{new_title}",
                        autofocus: true,
                        oninput: move |evt| new_title.set(evt.value()),
                    }
                    textarea {
                        class: "mt-1 w-full rounded border border-border bg-bg px-2 py-1 text-xs text-fg",
                        placeholder: "Description",
                        rows: "2",
                        value: "{new_description}",
                        oninput: move |evt| new_description.set(evt.value()),
                    }
                    div { class: "mt-1 flex items-center justify-end gap-2",
                        button {
                            class: "cursor-pointer text-xs text-muted hover:text-fg",
                            onclick: move |_| adding.set(false),
                            "Cancel"
                        }
                        button {
                            class: "cursor-pointer rounded bg-accent px-2 py-1 text-xs text-bg hover:bg-accent-hover",
                            onclick: save,
                            "Add"
                        }
                    }
                } else {
                    button {
                        class: "flex w-full cursor-pointer items-center gap-1 rounded px-2 py-1 text-left text-sm text-muted hover:bg-surface-hover hover:text-fg",
                        onclick: move |_| adding.set(true),
                        Icon { name: IconName::Plus }
                        "Add card"
                    }
                }
            }
        }
    }
}
