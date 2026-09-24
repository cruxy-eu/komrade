//! A single ticket card: draggable, with a run button showing desired state and status.

use dioxus::prelude::*;
use komrade_api_client::DeleteIssueOptions;

use crate::app::features::tickets::TicketId;
use crate::app::features::tickets::states::store::use_tickets_store;
use crate::app::shared::components::icons::{Icon, IconName};

use super::use_dragged_ticket;

/// A card for one ticket. Reads its own ticket from the store by id, so it
/// re-renders only when that ticket changes.
#[component]
pub fn TicketCard(id: TicketId) -> Element {
    let store = use_tickets_store();
    let mut dragged = use_dragged_ticket();
    let mut menu_open = use_signal(|| false);
    let mut confirming = use_signal(|| false);
    let mut remove_worktree = use_signal(|| false);

    let Some(ticket) = store.get(&id) else {
        return rsx! {};
    };
    let enabled = ticket.issue.enabled;
    let running = ticket.running;

    let toggle = {
        let id = id.clone();
        let store = store.clone();
        move |_| store.set_enabled(&id, !enabled)
    };

    let on_dragstart = {
        let id = id.clone();
        move |_| dragged.set(Some(id.clone()))
    };

    let remove = {
        let id = id.clone();
        let store = store.clone();
        move |_| {
            let options = DeleteIssueOptions {
                remove_worktree: remove_worktree(),
            };
            store.remove(&id, options);
            confirming.set(false);
        }
    };

    if ticket.issue.deleted {
        return rsx! {
            li { class: "rounded border border-border bg-surface p-3 opacity-50",
                span { class: "mr-1 text-xs text-muted", "#{ticket.issue.number}" }
                span { class: "text-sm font-medium text-fg", "{ticket.issue.title}" }
                p { class: "mt-1 text-xs text-muted", "Deleting…" }
            }
        };
    }

    rsx! {
        li {
            class: "cursor-grab rounded border border-border bg-surface p-3 active:cursor-grabbing",
            draggable: true,
            ondragstart: on_dragstart,
            ondragend: move |_| dragged.set(None),

            div { class: "flex items-start justify-between gap-2",
                div { class: "min-w-0",
                    span { class: "mr-1 text-xs text-muted", "#{ticket.issue.number}" }
                    span { class: "text-sm font-medium text-fg", "{ticket.issue.title}" }
                }
                div { class: "flex shrink-0 items-center gap-1",
                    div { class: "relative",
                        button {
                            class: "cursor-pointer text-muted hover:text-fg",
                            title: "More",
                            onclick: move |_| {
                                let open = menu_open();
                                menu_open.set(!open);
                            },
                            Icon { name: IconName::Kebab }
                        }
                        if menu_open() {
                            div {
                                class: "fixed inset-0 z-10",
                                onclick: move |_| menu_open.set(false),
                            }
                            div { class: "absolute right-0 top-full z-20 mt-1 min-w-24 rounded border border-border bg-surface py-1 shadow-lg",
                                button {
                                    class: "flex w-full cursor-pointer items-center gap-2 px-3 py-1.5 text-left text-xs text-danger hover:bg-surface-hover",
                                    onclick: move |_| {
                                        menu_open.set(false);
                                        confirming.set(true);
                                    },
                                    Icon { name: IconName::Trash }
                                    "Delete"
                                }
                            }
                        }
                    }
                }
            }
            if !ticket.issue.description.is_empty() {
                p { class: "mt-1 text-xs text-muted", "{ticket.issue.description}" }
            }
            div { class: "mt-3",
                RunButton { enabled, running, onclick: toggle }
            }
            if confirming() {
                div {
                    class: "fixed inset-0 z-30 flex items-center justify-center bg-bg/60",
                    onclick: move |_| confirming.set(false),
                    div {
                        class: "w-80 cursor-default rounded border border-border bg-surface p-4 shadow-lg",
                        onclick: move |evt| evt.stop_propagation(),
                        p { class: "text-sm font-medium text-fg", "Delete #{ticket.issue.number}?" }
                        label { class: "mt-3 flex items-center gap-2 text-xs text-fg",
                            input {
                                r#type: "checkbox",
                                checked: remove_worktree(),
                                onchange: move |evt| remove_worktree.set(evt.checked()),
                            }
                            "Also remove the worktree and branch"
                        }
                        div { class: "mt-4 flex justify-end gap-2",
                            button {
                                class: "cursor-pointer text-xs text-muted hover:text-fg",
                                onclick: move |_| confirming.set(false),
                                "Cancel"
                            }
                            button {
                                class: "cursor-pointer rounded bg-danger px-2 py-1 text-xs text-danger-fg",
                                onclick: remove,
                                "Delete"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The card's run button. Clicking flips `enabled`; the look combines it with
/// the run status:
///
/// | enabled | running | shows |
/// |---|---|---|
/// | yes | no | blinking play: waiting to start |
/// | yes | yes | green play: running |
/// | no | yes | blinking pause: stopping |
/// | no | no | grey play: idle |
#[component]
fn RunButton(enabled: bool, running: bool, onclick: EventHandler<MouseEvent>) -> Element {
    let (icon, class, title) = match (enabled, running) {
        (true, false) => (
            IconName::Play,
            "animate-blink",
            "Starting — click to disable",
        ),
        (true, true) => (IconName::Play, "text-success", "Running — click to disable"),
        (false, true) => (
            IconName::Pause,
            "animate-blink",
            "Stopping — click to enable",
        ),
        (false, false) => (IconName::Play, "text-muted hover:text-fg", "Enable"),
    };
    rsx! {
        button {
            class: "cursor-pointer {class}",
            title,
            onclick: move |evt| onclick.call(evt),
            Icon { name: icon }
        }
    }
}
