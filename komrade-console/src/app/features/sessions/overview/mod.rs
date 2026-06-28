use dioxus::prelude::*;
use komrade_api_client::SessionSummary;

use crate::app::core::client::use_api_client;
use crate::app::shared::components::button::{Button, ButtonVariant};
use crate::app::shared::components::card::Card;
use crate::app::shared::components::copyable::Copyable;
use crate::app::shared::components::icons::{Icon, IconName};
use crate::app::shared::components::page_header::PageHeader;
use crate::app::shared::time::RelativeTime;

/// Fetches and renders the grid of sessions.
#[component]
pub fn SessionsOverview() -> Element {
    let client = use_api_client();
    let mut sessions = use_resource(move || {
        let client = client.clone();
        async move { client.sessions().list().await }
    });

    rsx! {
        PageHeader { title: "Sessions" }
        {match &*sessions.read_unchecked() {
            None => rsx! {
                p { class: "text-muted", "Loading…" }
            },
            Some(Err(err)) => rsx! {
                p { class: "text-danger", "Failed to load sessions: {err}" }
            },
            Some(Ok(list)) if list.is_empty() => rsx! {
                p { class: "text-muted", "No sessions yet." }
            },
            Some(Ok(list)) => rsx! {
                ul { class: "grid gap-4 grid-cols-[repeat(auto-fill,minmax(18rem,1fr))]",
                    for session in list.iter() {
                        SessionCard {
                            key: "{session.id}",
                            session: session.clone(),
                            on_deleted: move |_| sessions.restart(),
                        }
                    }
                }
            },
        }}
    }
}

/// A single session card (golden-ratio aspect).
#[component]
fn SessionCard(session: SessionSummary, on_deleted: EventHandler<()>) -> Element {
    let client = use_api_client();
    let when = session.created_at.relative_time();
    let id = session.id.clone();

    let open = {
        let client = client.clone();
        let id = id.clone();
        move |_| {
            let client = client.clone();
            let id = id.clone();
            spawn(async move {
                let _ = client.sessions().open(&id).await;
            });
        }
    };

    let delete = {
        let client = client.clone();
        let id = id.clone();
        move |_| {
            let client = client.clone();
            let id = id.clone();
            spawn(async move {
                if client.sessions().delete(&id).await.is_ok() {
                    on_deleted.call(());
                }
            });
        }
    };

    rsx! {
        li {
            Card { class: "flex aspect-golden flex-col overflow-hidden",
                div { class: "flex items-center gap-2",
                    div { class: "min-w-0 flex-1 truncate font-mono text-lg font-semibold text-fg", "{session.branch}" }
                    if session.is_stale {
                        span { class: "shrink-0 rounded border border-warning px-1.5 py-0.5 text-xs text-warning", "stale" }
                    }
                }
                p { class: "mt-1 flex-1 overflow-hidden text-sm text-muted", "{session.prompt}" }
                div { class: "flex items-center gap-2",
                    Button { onclick: open,
                        "Open"
                        Icon { name: IconName::External }
                    }
                    Button { variant: ButtonVariant::Danger, onclick: delete,
                        Icon { name: IconName::Trash }
                    }
                }
                div { class: "mt-2 flex items-center justify-between text-xs text-muted",
                    Copyable { value: id.clone() }
                    span { "{when}" }
                }
            }
        }
    }
}
