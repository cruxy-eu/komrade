pub mod core;
pub mod features;
pub mod shared;

use dioxus::prelude::*;

use core::client::use_api_client_provider;
use core::components::sidebar::Sidebar;
use features::sessions::overview::SessionsOverview;

/// Tailwind output compiled by `dx` from the crate-root `tailwind.css`.
/// `with_static_head` emits the `<link>` into the static HTML head at build
/// time (no runtime injection / flash of unstyled content). Collected by
/// manganis at link time, so it is not referenced from Rust.
#[allow(dead_code)]
const TAILWIND_CSS: Asset = asset!(
    "/assets/tailwind.css",
    AssetOptions::css().with_static_head(true)
);

/// Root component: provides the API client, then renders the sidebar + content.
#[component]
pub fn App() -> Element {
    use_api_client_provider();

    rsx! {
        div { class: "flex min-h-screen bg-bg text-fg",
            Sidebar {}
            main { class: "flex-1 p-8",
                SessionsOverview {}
            }
        }
    }
}
