use dioxus::prelude::*;

use crate::app::core::client::use_api_client;

/// Opens a session in the user's terminal (tmux) via the API.
#[component]
pub fn OpenSessionButton(id: String) -> Element {
    let client = use_api_client();

    rsx! {
        button {
            class: "shrink-0 cursor-pointer text-muted hover:text-fg",
            title: "Open in terminal",
            onclick: move |_| {
                let client = client.clone();
                let id = id.clone();
                spawn(async move {
                    let _ = client.sessions().open(&id).await;
                });
            },
            ExternalIcon {}
        }
    }
}

#[component]
fn ExternalIcon() -> Element {
    rsx! {
        svg {
            class: "h-4 w-4",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "2",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            path { d: "M15 3h6v6" }
            path { d: "M10 14 21 3" }
            path { d: "M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" }
        }
    }
}
