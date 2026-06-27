use dioxus::prelude::*;

mod client;
mod sessions;

use client::use_api_client_provider;
use sessions::SessionsOverview;

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    use_api_client_provider();

    rsx! {
        div { class: "min-h-screen bg-gray-950 text-gray-100 p-8",
            h1 { class: "text-3xl font-bold mb-6", "Komrade Sessions" }
            SessionsOverview {}
        }
    }
}
