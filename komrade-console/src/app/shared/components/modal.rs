use dioxus::prelude::*;

/// A centered modal over a backdrop. Clicking the backdrop calls `on_close`;
/// clicks inside the panel are ignored.
#[component]
pub fn Modal(on_close: EventHandler<()>, children: Element) -> Element {
    rsx! {
        div {
            class: "fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4",
            onclick: move |_| on_close.call(()),
            div {
                class: "w-full max-w-sm rounded-lg border border-border bg-surface p-5 shadow-xl",
                onclick: move |event| event.stop_propagation(),
                {children}
            }
        }
    }
}
