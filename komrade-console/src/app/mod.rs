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

/// Which top-level page the main area shows. Selected from the sidebar.
#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Sessions,
    Board,
}

/// Access the shared current-view signal.
pub fn use_current_view() -> Signal<View> {
    use_context::<Signal<View>>()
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

/// Root component: provides shared services and stores, then renders the
/// sidebar + the selected page.
#[component]
pub fn App() -> Element {
    use_api_client_provider();
    use_tickets_store_provider();
    use_workflow_store_provider();

    let view = use_signal(|| View::Sessions);
    use_context_provider(|| view);

    rsx! {
        div { class: "flex min-h-screen bg-bg text-fg",
            Sidebar {}
            main { class: "flex-1 p-8",
                match view() {
                    View::Sessions => rsx! {
                        SessionsOverview {}
                    },
                    View::Board => rsx! {
                        KanbanBoard {}
                    },
                }
            }
        }
    }
}
