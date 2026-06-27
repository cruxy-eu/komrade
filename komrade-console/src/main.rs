use dioxus::prelude::*;
use komrade_api_client::ApiClient;

fn main() {
    dioxus::launch(app);
}

fn app() -> Element {
    // Same-origin `/api`: works both when served by the daemon and when
    // `dx serve` proxies `/api` to it.
    let sessions =
        use_resource(move || async move { ApiClient::new("/api").sessions().list().await });

    rsx! {
        div { class: "min-h-screen bg-gray-950 text-gray-100 p-8",
            h1 { class: "text-3xl font-bold mb-6", "Komrade Sessions" }
            {match &*sessions.read_unchecked() {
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
                            li {
                                key: "{session.id}",
                                class: "rounded border border-gray-800 bg-gray-900 p-4",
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
                },
            }}
        }
    }
}
