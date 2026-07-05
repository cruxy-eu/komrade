pub mod core;
pub mod features;
pub mod shared;

use dioxus::prelude::*;

use core::client::use_api_client_provider;
use core::components::sidebar::Sidebar;
use features::kanban::KanbanBoard;
use features::sessions::overview::SessionsOverview;
use features::tickets::states::store::use_tickets_store_provider;
use features::workflow::states::store::use_workflow_store_provider;

/// URL-driven routes. The sidebar links here; the browser address bar reflects
/// the active page (`/`, `/board`). Every route renders inside the [`Shell`].
#[derive(Routable, Clone, PartialEq)]
#[rustfmt::skip]
pub enum Route {
    #[layout(Shell)]
        #[route("/")]
        Sessions {},
        #[route("/board")]
        Board {},
}

/// Tailwind output compiled by `dx` from the crate-root `tailwind.css`.
/// `with_static_head` emits the `<link>` into the static HTML head at build
/// time (no runtime injection / flash of unstyled content). Collected by
/// manganis at link time, so it is not referenced from Rust.
#[allow(dead_code)]
const TAILWIND_CSS: Asset = asset!(
    "/assets/tailwind.css",
    AssetOptions::css().with_static_head(true)
);

/// Root component: provides shared services and stores, then renders the router.
#[component]
pub fn App() -> Element {
    use_api_client_provider();
    use_tickets_store_provider();
    use_workflow_store_provider();

    rsx! {
        Router::<Route> {}
    }
}

/// The chrome shared by every route: sidebar + the active page.
#[component]
fn Shell() -> Element {
    rsx! {
        div { class: "flex min-h-screen bg-bg text-fg",
            Sidebar {}
            main { class: "flex-1 p-8",
                Outlet::<Route> {}
            }
        }
    }
}

/// The sessions page (route `/`).
#[component]
fn Sessions() -> Element {
    rsx! {
        SessionsOverview {}
    }
}

/// The kanban board page (route `/board`).
#[component]
fn Board() -> Element {
    rsx! {
        KanbanBoard {}
    }
}
