use dioxus::prelude::*;

use super::theme::ThemeSwitcher;
use crate::app::Route;

/// App sidebar with primary navigation and the theme switcher.
#[component]
pub fn Sidebar() -> Element {
    rsx! {
        aside { class: "flex w-56 shrink-0 flex-col border-r border-border bg-surface p-4",
            div { class: "mb-6 text-lg font-bold text-fg", "Komrade" }
            nav { class: "space-y-1",
                NavLink { to: Route::Sessions {}, label: "Sessions" }
                NavLink { to: Route::Board {}, label: "Board" }
            }
            div { class: "mt-auto",
                ThemeSwitcher {}
            }
        }
    }
}

/// A single sidebar navigation entry. Highlights when its route is active.
#[component]
fn NavLink(to: Route, label: String) -> Element {
    rsx! {
        Link {
            to,
            class: "block rounded px-3 py-2 text-sm text-muted hover:bg-surface-hover hover:text-fg",
            active_class: "bg-surface-hover font-medium text-fg",
            "{label}"
        }
    }
}
