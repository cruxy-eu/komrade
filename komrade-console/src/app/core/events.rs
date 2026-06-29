use dioxus::prelude::*;
use komrade_api_client::ConsoleEvent;

/// Subscribe to the server's SSE stream (`/api/events`); `on_event` runs for
/// each decoded [`ConsoleEvent`]. Opens once on mount; no-op outside the browser.
pub fn use_console_events(on_event: impl FnMut(ConsoleEvent) + 'static) {
    use_hook(move || open_stream(on_event));
}

#[cfg(target_arch = "wasm32")]
fn open_stream(mut on_event: impl FnMut(ConsoleEvent) + 'static) {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    use web_sys::{EventSource, MessageEvent};

    let Ok(source) = EventSource::new(&format!("{}/api/events", origin())) else {
        return;
    };
    let callback = Closure::<dyn FnMut(_)>::new(move |message: MessageEvent| {
        if let Some(data) = message.data().as_string()
            && let Ok(event) = serde_json::from_str::<ConsoleEvent>(&data)
        {
            on_event(event);
        }
    });
    source.set_onmessage(Some(callback.as_ref().unchecked_ref()));
    // Keep the closure alive for the lifetime of the stream.
    callback.forget();
}

#[cfg(target_arch = "wasm32")]
fn origin() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn open_stream(_on_event: impl FnMut(ConsoleEvent) + 'static) {}
