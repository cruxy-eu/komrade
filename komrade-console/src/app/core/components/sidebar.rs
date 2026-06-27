use dioxus::prelude::*;

use super::theme::ThemeSwitcher;

/// App sidebar with primary navigation and the theme switcher.
#[component]
pub fn Sidebar() -> Element {
    rsx! {
        aside { class: "flex w-56 shrink-0 flex-col border-r border-border bg-surface p-4",
            div { class: "mb-6 text-lg font-bold text-fg", "Komrade" }
            nav { class: "space-y-1",
                NavItem { label: "Sessions", active: true }
            }
            div { class: "mt-auto",
                ThemeSwitcher {}
            }
        }
    }
}

/// A single sidebar navigation entry.
#[component]
fn NavItem(label: String, active: bool) -> Element {
    let class = if active {
        "block rounded bg-surface-hover px-3 py-2 text-sm font-medium text-fg"
    } else {
        "block rounded px-3 py-2 text-sm text-muted hover:bg-surface-hover hover:text-fg"
    };
    rsx! {
        a { class: "{class}", href: "#", "{label}" }
    }
}
