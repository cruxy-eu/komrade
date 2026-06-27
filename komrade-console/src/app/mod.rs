pub mod core;
pub mod features;
pub mod shared;

use dioxus::prelude::*;

use core::client::use_api_client_provider;
use core::components::sidebar::Sidebar;
use features::sessions::overview::SessionsOverview;

/// Tailwind output compiled by `dx` from the crate-root `tailwind.css`.
const TAILWIND_CSS: Asset = asset!("/assets/tailwind.css");

/// Root component: provides the API client, then renders the sidebar + content.
#[component]
pub fn App() -> Element {
    use_api_client_provider();

    rsx! {
        document::Stylesheet { href: TAILWIND_CSS }
        div { class: "flex min-h-screen bg-bg text-fg",
            Sidebar {}
            main { class: "flex-1 p-8",
                SessionsOverview {}
            }
        }
    }
}
