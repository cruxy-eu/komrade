use dioxus::prelude::*;
use komrade_api_client::SessionSummary;

use crate::client::use_api_client;

/// Fetches and renders the list of sessions.
#[component]
pub fn SessionsOverview() -> Element {
    let client = use_api_client();
    let sessions = use_resource(move || {
        let client = client.clone();
        async move { client.sessions().list().await }
    });

    match &*sessions.read_unchecked() {
        None => rsx! {
            p { class: "text-gray-400", "Loading…" }
        },
        Some(Err(err)) => rsx! {
            p { class: "text-red-400", "Failed to load sessions: {err}" }
        },
        Some(Ok(list)) if list.is_empty() => rsx! {
            p { class: "text-gray-400", "No sessions yet." }
        },
        Some(Ok(list)) => rsx! {
            ul { class: "space-y-3",
                for session in list.iter() {
                    SessionRow { key: "{session.id}", session: session.clone() }
                }
            }
        },
    }
}

/// A single session row.
#[component]
fn SessionRow(session: SessionSummary) -> Element {
    rsx! {
        li { class: "rounded border border-gray-800 bg-gray-900 p-4",
            div { class: "flex items-center gap-3",
                span { class: "font-mono text-sm text-gray-500", "{session.id}" }
                span { class: "font-semibold", "{session.branch}" }
                if session.is_stale {
                    span { class: "rounded bg-amber-900 px-2 py-0.5 text-xs text-amber-300", "stale" }
                }
            }
            p { class: "mt-1 text-gray-300", "{session.prompt}" }
            p { class: "mt-1 text-xs text-gray-500", "{session.created_at}" }
        }
    }
}
