use dioxus::prelude::*;

fn main() {
    dioxus::launch(app);
}

fn app() -> Element {
    rsx! {
        div { class: "min-h-screen bg-gray-950 text-gray-100 flex items-center justify-center",
            div { class: "text-center",
                h1 { class: "text-4xl font-bold mb-4", "Komrade Console" }
                p { class: "text-gray-400", "Coming soon, comrade." }
            }
        }
    }
}
