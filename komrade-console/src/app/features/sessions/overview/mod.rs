use dioxus::prelude::*;
use komrade_api_client::SessionSummary;

use crate::app::core::client::use_api_client;
use crate::app::shared::components::card::Card;
use crate::app::shared::components::page_header::PageHeader;
use crate::app::shared::time::RelativeTime;

/// Fetches and renders the grid of sessions.
#[component]
pub fn SessionsOverview() -> Element {
    let client = use_api_client();
    let sessions = use_resource(move || {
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
                        SessionCard { key: "{session.id}", session: session.clone() }
                    }
                }
            },
        }}
    }
}

/// A single session card (golden-ratio aspect).
#[component]
fn SessionCard(session: SessionSummary) -> Element {
    let when = session.created_at.relative_time();
    rsx! {
        li {
            Card { class: "flex aspect-golden flex-col overflow-hidden",
                div { class: "flex items-center gap-2",
                    span { class: "font-mono text-xs text-muted", "{session.id}" }
                    if session.is_stale {
                        span { class: "rounded border border-warning px-1.5 py-0.5 text-xs text-warning", "stale" }
                    }
                }
                div { class: "mt-2 truncate text-lg font-semibold text-fg", "{session.branch}" }
                p { class: "mt-1 flex-1 overflow-hidden text-sm text-muted", "{session.prompt}" }
                div { class: "mt-2 text-xs text-muted", "{when}" }
            }
        }
    }
}
