use dioxus::prelude::*;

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
                    CheckIcon {}
                } else {
                    CopyIcon {}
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

#[component]
fn CopyIcon() -> Element {
    rsx! {
        svg {
            class: "h-3.5 w-3.5",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "2",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            rect { x: "9", y: "9", width: "13", height: "13", rx: "2", ry: "2" }
            path { d: "M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" }
        }
    }
}

#[component]
fn CheckIcon() -> Element {
    rsx! {
        svg {
            class: "h-3.5 w-3.5 text-accent",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "2",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            path { d: "M20 6 9 17l-5-5" }
        }
    }
}
