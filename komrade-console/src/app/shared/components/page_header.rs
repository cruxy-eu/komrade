use dioxus::prelude::*;

/// A page-level heading with consistent spacing across features.
#[component]
pub fn PageHeader(title: String) -> Element {
    rsx! {
        h1 { class: "mb-8 text-3xl font-bold leading-none text-fg", "{title}" }
    }
}
