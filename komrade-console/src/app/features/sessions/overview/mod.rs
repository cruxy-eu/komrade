use dioxus::prelude::*;
use komrade_api_client::SessionSummary;

use crate::app::core::client::use_api_client;
use crate::app::shared::components::card::Card;

/// Fetches and renders the list of sessions.
#[component]
pub fn SessionsOverview() -> Element {
    let client = use_api_client();
    let sessions = use_resource(move || {
        let client = client.clone();
        async move { client.sessions().list().await }
    });

    rsx! {
        h1 { class: "mb-6 text-3xl font-bold", "Sessions" }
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
                ul { class: "space-y-3",
                    for session in list.iter() {
                        SessionRow { key: "{session.id}", session: session.clone() }
                    }
                }
            },
        }}
    }
}

/// A single session row.
#[component]
fn SessionRow(session: SessionSummary) -> Element {
    rsx! {
        li {
            Card {
                div { class: "flex items-center gap-3",
                    span { class: "font-mono text-sm text-muted", "{session.id}" }
                    span { class: "font-semibold text-fg", "{session.branch}" }
                    if session.is_stale {
                        span { class: "rounded border border-warning px-2 py-0.5 text-xs text-warning", "stale" }
                    }
                }
                p { class: "mt-1 text-fg", "{session.prompt}" }
                p { class: "mt-1 text-xs text-muted", "{session.created_at}" }
            }
        }
    }
}
