use dioxus::prelude::*;

/// A simple surface container used to group related content.
///
/// Extra utility classes can be passed via `class` (e.g. layout or aspect).
#[component]
pub fn Card(#[props(default)] class: String, children: Element) -> Element {
    rsx! {
        div { class: "rounded border border-border bg-surface p-4 {class}",
            {children}
        }
    }
}
