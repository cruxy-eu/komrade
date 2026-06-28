use dioxus::prelude::*;

use super::icons::{Icon, IconName};

/// Displays `value` with a copy icon; clicking copies it to the clipboard.
#[component]
pub fn Copyable(value: String) -> Element {
    let mut copied = use_signal(|| false);
    let to_copy = value.clone();

    rsx! {
        button {
            class: "group inline-flex cursor-pointer items-center gap-1 text-muted hover:text-fg",
            title: "Copy",
            onclick: move |_| {
                copy_to_clipboard(&to_copy);
                copied.set(true);
            },
            onmouseleave: move |_| copied.set(false),
            span { class: "font-mono", "{value}" }
            span { class: "opacity-0 transition-opacity group-hover:opacity-100",
                if copied() {
                    Icon { name: IconName::Check, class: "text-accent" }
                } else {
                    Icon { name: IconName::Copy }
                }
            }
        }
    }
}

fn copy_to_clipboard(text: &str) {
    if let Some(navigator) = web_sys::window().map(|w| w.navigator()) {
        let _ = navigator.clipboard().write_text(text);
    }
}
