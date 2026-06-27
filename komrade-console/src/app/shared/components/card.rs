use dioxus::prelude::*;

/// A simple surface container used to group related content.
#[component]
pub fn Card(children: Element) -> Element {
    rsx! {
        div { class: "rounded border border-border bg-surface p-4",
            {children}
        }
    }
}
