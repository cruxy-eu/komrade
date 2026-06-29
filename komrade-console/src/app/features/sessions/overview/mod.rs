use dioxus::prelude::*;
use komrade_api_client::{ConsoleEvent, SessionSummary};

use crate::app::core::client::use_api_client;
use crate::app::core::events::use_console_events;
use crate::app::shared::components::button::{Button, ButtonVariant};
use crate::app::shared::components::card::Card;
use crate::app::shared::components::copyable::Copyable;
use crate::app::shared::components::icons::{Icon, IconName};
use crate::app::shared::components::modal::Modal;
use crate::app::shared::components::page_header::PageHeader;
use crate::app::shared::time::RelativeTime;

/// Fetches and renders the grid of sessions, kept live via SSE.
#[component]
pub fn SessionsOverview() -> Element {
    let client = use_api_client();
    let mut sessions = use_resource(move || {
        let client = client.clone();
        async move { client.sessions().list().await }
    });

    // Patch the list in place as server events arrive.
    use_console_events(move |event| match event {
        ConsoleEvent::SessionRemoved { id } => {
            if let Ok(mut guard) = sessions.try_write()
                && let Some(Ok(list)) = guard.as_mut()
            {
                list.retain(|session| session.id != id);
            }
        }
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
    let client = use_api_client();
    let when = session.created_at.relative_time();
    let id = session.id.clone();
    let branch = session.branch.clone();
    let mut confirming = use_signal(|| false);
    let mut force = use_signal(|| false);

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

    let remove = {
        let client = client.clone();
        let id = id.clone();
        move |_| {
            let client = client.clone();
            let id = id.clone();
            let force = force();
            spawn(async move {
                // On success the SSE `SessionRemoved` event drops the card.
                if client.sessions().delete(&id, force).await.is_ok() {
                    confirming.set(false);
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
                    Button { variant: ButtonVariant::Ghost, onclick: move |_| confirming.set(true),
                        Icon { name: IconName::Trash }
                    }
                }
                p { class: "mt-1 flex-1 overflow-hidden text-sm text-muted", "{session.prompt}" }
                div { class: "mt-3",
                    Button { onclick: open,
                        "Open"
                        Icon { name: IconName::External }
                    }
                }
                div { class: "mt-3 flex items-center justify-between text-xs text-muted",
                    Copyable { value: id.clone() }
                    span { "{when}" }
                }
            }

            if confirming() {
                Modal { on_close: move |_| confirming.set(false),
                    p { class: "text-fg",
                        "Are you sure you want to remove "
                        strong { class: "font-mono", "{branch}" }
                        "?"
                    }
                    div { class: "mt-5 flex items-center justify-end gap-4",
                        button {
                            class: "cursor-pointer text-sm text-muted hover:text-fg",
                            onclick: move |_| confirming.set(false),
                            "Keep"
                        }
                        label { class: "flex cursor-pointer items-center gap-2 text-sm text-muted",
                            input {
                                r#type: "checkbox",
                                checked: force(),
                                onchange: move |event| force.set(event.checked()),
                            }
                            "force"
                        }
                        Button { variant: ButtonVariant::Danger, onclick: remove,
                            "Remove"
                        }
                    }
                }
            }
        }
    }
}
