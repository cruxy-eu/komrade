use dioxus::prelude::*;

use super::theme::ThemeSwitcher;
use crate::app::{View, use_current_view};

/// App sidebar with primary navigation and the theme switcher.
#[component]
pub fn Sidebar() -> Element {
    rsx! {
        aside { class: "flex w-56 shrink-0 flex-col border-r border-border bg-surface p-4",
            div { class: "mb-6 text-lg font-bold text-fg", "Komrade" }
            nav { class: "space-y-1",
                NavItem { view: View::Sessions, label: "Sessions" }
                NavItem { view: View::Board, label: "Board" }
            }
            div { class: "mt-auto",
                ThemeSwitcher {}
            }
        }
    }
}

/// A single sidebar navigation entry. Selecting it switches the active [`View`].
#[component]
fn NavItem(view: View, label: String) -> Element {
    let mut current = use_current_view();
    let active = current() == view;
    let class = if active {
        "block w-full rounded bg-surface-hover px-3 py-2 text-left text-sm font-medium text-fg"
    } else {
        "block w-full cursor-pointer rounded px-3 py-2 text-left text-sm text-muted hover:bg-surface-hover hover:text-fg"
    };
    rsx! {
        button { class: "{class}", onclick: move |_| current.set(view), "{label}" }
    }
}
